use super::quic;
use super::{Named, PlainRequest, Signal};
use crate::kinds::Wire;
use etherparse::{NetSlice, SlicedPacket, TransportSlice};
use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tls_parser::{parse_tls_extensions, SNIType, TlsExtension, TlsMessage, TlsMessageHandshake};

const MAX_STREAM: usize = 64 * 1024;
const MAX_PLAIN: usize = 256 * 1024;
const MAX_TRACKED: usize = 4096;

#[derive(Default)]
pub struct Session {
    stop: Arc<AtomicBool>,
    streams: Arc<Mutex<Vec<UnixStream>>>,
}

impl Session {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut streams) = self.streams.lock() {
            for s in streams.drain(..) {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

pub fn listen(socket: &Path, sender: flume::Sender<Signal>) -> std::io::Result<Session> {
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
    let session = Session::default();
    let (stop, streams) = (session.stop.clone(), session.streams.clone());
    listener.set_nonblocking(true)?;
    std::thread::Builder::new().name("site-names".into()).spawn(move || {
        let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        while !stop.load(Ordering::SeqCst) {
            let Ok((stream, _)) = listener.accept() else {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            };
            if peer_uid(&stream) != Some(0) {
                continue;
            }
            let _ = stream.set_nonblocking(false);
            if let (Ok(copy), Ok(mut held)) = (stream.try_clone(), streams.lock()) {
                held.push(copy);
            }
            let (sender, live, stop) = (sender.clone(), live.clone(), stop.clone());
            live.fetch_add(1, Ordering::SeqCst);
            let _ = sender.send(Signal::NamesOn);
            std::thread::spawn(move || {
                let result = read_capture(stream, &sender);
                if live.fetch_sub(1, Ordering::SeqCst) == 1 && !stop.load(Ordering::SeqCst) {
                    let why = result.err().unwrap_or_else(|| "The capture ended.".into());
                    let _ = sender.send(Signal::NamesOff(why));
                }
            });
        }
    })?;
    Ok(session)
}

fn peer_uid(stream: &UnixStream) -> Option<u32> {
    let (mut uid, mut gid) = (0, 0);
    let ok = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    (ok == 0).then_some(uid)
}

pub fn read_capture(input: impl Read, sender: &flume::Sender<Signal>) -> Result<(), String> {
    let mut reader = pcap_file::pcap::PcapReader::new(input).map_err(|e| e.to_string())?;
    let link = u32::from(reader.header().datalink);
    let mut decoder = Decoder::default();
    while let Some(packet) = reader.next_packet() {
        let Ok(packet) = packet else { continue };
        for signal in decoder.packet(link, &packet.data) {
            if sender.send(signal).is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

type Pair = (u16, SocketAddr);

struct TcpStream {
    next: u32,
    data: Vec<u8>,
    pending: Vec<(u32, Vec<u8>)>,
    done: bool,
}

#[derive(Default)]
pub struct Decoder {
    tcp: HashMap<Pair, TcpStream>,
    quic: HashMap<Vec<u8>, quic::Stream>,
}

impl Decoder {
    pub fn packet(&mut self, link: u32, data: &[u8]) -> Vec<Signal> {
        let sliced = match link {
            1 => SlicedPacket::from_ethernet(data),
            0 if data.len() > 4 => SlicedPacket::from_ip(&data[4..]),
            12 | 14 | 101 => SlicedPacket::from_ip(data),
            _ => return vec![],
        };
        let Ok(packet) = sliced else { return vec![] };
        let remote: IpAddr = match &packet.net {
            Some(NetSlice::Ipv4(v4)) => v4.header().destination_addr().into(),
            Some(NetSlice::Ipv6(v6)) => v6.header().destination_addr().into(),
            _ => return vec![],
        };
        match packet.transport {
            Some(TransportSlice::Tcp(tcp)) => {
                let pair = (tcp.source_port(), SocketAddr::new(remote, tcp.destination_port()));
                if tcp.syn() {
                    self.trim();
                    let next = tcp.sequence_number().wrapping_add(1);
                    self.tcp.insert(pair, TcpStream { next, data: vec![], pending: vec![], done: false });
                    return vec![];
                }
                if tcp.rst() || tcp.fin() {
                    let out = self.segment(pair, tcp.sequence_number(), tcp.payload());
                    self.tcp.remove(&pair);
                    return out;
                }
                self.segment(pair, tcp.sequence_number(), tcp.payload())
            }
            Some(TransportSlice::Udp(udp)) => {
                let remote = SocketAddr::new(remote, udp.destination_port());
                self.datagram(udp.source_port(), remote, udp.payload()).into_iter().collect()
            }
            _ => vec![],
        }
    }

    fn trim(&mut self) {
        if self.tcp.len() > MAX_TRACKED {
            self.tcp.retain(|_, s| !s.done && !s.data.is_empty());
            if self.tcp.len() > MAX_TRACKED {
                self.tcp.clear();
            }
        }
        if self.quic.len() > MAX_TRACKED {
            self.quic.clear();
        }
    }

    fn segment(&mut self, pair: Pair, seq: u32, payload: &[u8]) -> Vec<Signal> {
        let Some(stream) = self.tcp.get_mut(&pair) else { return vec![] };
        if stream.done || payload.is_empty() {
            return vec![];
        }
        stream.pending.push((seq, payload.to_vec()));
        loop {
            let Some(i) = stream.pending.iter().position(|(s, d)| {
                let behind = stream.next.wrapping_sub(*s);
                behind < 0x8000_0000 && (behind as usize) < d.len() || *s == stream.next
            }) else {
                break;
            };
            let (s, d) = stream.pending.swap_remove(i);
            let skip = stream.next.wrapping_sub(s) as usize;
            stream.data.extend_from_slice(&d[skip..]);
            stream.next = stream.next.wrapping_add((d.len() - skip) as u32);
        }
        if stream.pending.len() > 64 {
            stream.done = true;
        }
        let (local_port, remote) = pair;
        match stream.data.first() {
            None => vec![],
            Some(0x16) => match client_hello(&stream.data) {
                Hello::Read { host, old } => {
                    stream.done = true;
                    stream.data = vec![];
                    let wire = if old { Wire::OldTls } else { Wire::Tls };
                    vec![Signal::Named(Named { local_port, remote, udp: false, host, wire })]
                }
                Hello::More if stream.data.len() < MAX_STREAM => vec![],
                _ => {
                    stream.done = true;
                    stream.data = vec![];
                    vec![Signal::Named(Named { local_port, remote, udp: false, host: None, wire: Wire::Other })]
                }
            },
            Some(b) if b.is_ascii_uppercase() && looks_http(&stream.data) => {
                let mut out = vec![];
                let complete = http_complete(&stream.data);
                if complete || stream.data.len() >= MAX_PLAIN {
                    out.push(Signal::Named(Named { local_port, remote, udp: false, host: http_host(&stream.data), wire: Wire::Plain }));
                    let bytes = std::mem::take(&mut stream.data);
                    stream.done = !complete;
                    out.push(Signal::Plain(PlainRequest { local_port, remote, bytes }));
                }
                out
            }
            Some(_) if stream.data.starts_with(b"SSH-") => {
                stream.done = true;
                stream.data = vec![];
                vec![Signal::Named(Named { local_port, remote, udp: false, host: None, wire: Wire::Ssh })]
            }
            Some(b) if b.is_ascii_uppercase() && stream.data.len() < 16 => vec![],
            _ => {
                let wire = if readable(&stream.data) { Wire::Plain } else { Wire::Other };
                stream.done = true;
                stream.data = vec![];
                vec![Signal::Named(Named { local_port, remote, udp: false, host: None, wire })]
            }
        }
    }

    fn datagram(&mut self, local_port: u16, remote: SocketAddr, payload: &[u8]) -> Option<Signal> {
        if let Some(wire) = datagram_wire(remote.port(), payload) {
            return Some(Signal::Named(Named { local_port, remote, udp: true, host: None, wire }));
        }
        let initial = quic::open_initial(payload)?;
        self.trim();
        let stream = self.quic.entry(initial.destination.clone()).or_default();
        stream.add(initial.crypto);
        match read_handshake(&stream.contiguous()) {
            Hello::Read { host, .. } => {
                self.quic.remove(&initial.destination);
                Some(Signal::Named(Named { local_port, remote, udp: true, host, wire: Wire::Quic }))
            }
            _ => None,
        }
    }
}

fn datagram_wire(port: u16, data: &[u8]) -> Option<Wire> {
    if port != 443 && data.len() >= 20 && data[0] & 0xc0 == 0 && data[4..8] == [0x21, 0x12, 0xa4, 0x42] {
        return Some(Wire::Call);
    }
    if data.starts_with(b"M-SEARCH ") || data.starts_with(b"NOTIFY * HTTP") || port == 5353 && dns(data) {
        return Some(Wire::Finding);
    }
    if port == 53 && dns(data) {
        return Some(Wire::Dns);
    }
    if port == 123 && data.len() == 48 && matches!(data[0] & 7, 3 | 4) && matches!(data[0] >> 3 & 7, 3 | 4) {
        return Some(Wire::Clock);
    }
    (data.len() == 148 && data[..4] == [1, 0, 0, 0]).then_some(Wire::Tunnel)
}

fn dns(data: &[u8]) -> bool {
    if data.len() < 17 {
        return false;
    }
    let questions = u16::from_be_bytes([data[4], data[5]]);
    let answers = u16::from_be_bytes([data[6], data[7]]);
    if questions == 0 && answers == 0 || questions > 64 || answers > 256 {
        return false;
    }
    let mut at = 12;
    while at < data.len() {
        match data[at] {
            0 => return at + 4 < data.len(),
            n if n & 0xc0 == 0xc0 => return at + 5 < data.len(),
            n if n < 64 => at += 1 + n as usize,
            _ => return false,
        }
    }
    false
}

pub enum Hello {
    Read { host: Option<String>, old: bool },
    More,
    None,
}

fn client_hello(data: &[u8]) -> Hello {
    let mut handshake = vec![];
    let mut at = 0;
    while at + 5 <= data.len() {
        if data[at] != 0x16 || data[at + 1] != 3 {
            return Hello::None;
        }
        let len = u16::from_be_bytes([data[at + 3], data[at + 4]]) as usize;
        let end = (at + 5 + len).min(data.len());
        handshake.extend_from_slice(&data[at + 5..end]);
        match read_handshake(&handshake) {
            Hello::More => {}
            found => return found,
        }
        if at + 5 + len > data.len() {
            return Hello::More;
        }
        at += 5 + len;
    }
    Hello::More
}

fn read_handshake(handshake: &[u8]) -> Hello {
    if handshake.len() < 4 {
        return Hello::More;
    }
    if handshake[0] == 2 && handshake.len() >= 6 && handshake[4] == 3 {
        return Hello::Read { host: None, old: handshake[5] < 3 };
    }
    if handshake[0] != 1 {
        return Hello::None;
    }
    let len = u32::from_be_bytes([0, handshake[1], handshake[2], handshake[3]]) as usize;
    if handshake.len() < 4 + len {
        return Hello::More;
    }
    let Ok((_, TlsMessage::Handshake(TlsMessageHandshake::ClientHello(hello)))) =
        tls_parser::parse_tls_message_handshake(&handshake[..4 + len])
    else {
        return Hello::None;
    };
    let mut host = None;
    let mut newest = hello.version.0;
    if let Some(Ok((_, extensions))) = hello.ext.map(parse_tls_extensions) {
        for e in &extensions {
            match e {
                TlsExtension::SNI(names) => {
                    host = names
                        .iter()
                        .find(|(kind, _)| *kind == SNIType::HostName)
                        .and_then(|(_, name)| clean_host(std::str::from_utf8(name).ok()?));
                }
                TlsExtension::SupportedVersions(versions) => {
                    let real = versions.iter().map(|v| v.0).filter(|v| v & 0xff00 == 0x0300);
                    newest = newest.max(real.max().unwrap_or(0));
                }
                _ => {}
            }
        }
    }
    Hello::Read { host, old: newest < 0x0303 }
}

fn readable(data: &[u8]) -> bool {
    let head = &data[..data.len().min(256)];
    head.len() >= 12 && head.iter().filter(|b| matches!(b, 0x20..=0x7e | b'\r' | b'\n' | b'\t')).count() * 100 >= head.len() * 95
}

pub fn clean_host(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_');
    ok.then_some(host)
}

fn looks_http(data: &[u8]) -> bool {
    ["GET ", "POST ", "PUT ", "PATCH ", "DELETE ", "HEAD ", "OPTIONS "].iter().any(|m| data.starts_with(m.as_bytes()))
}

fn http_complete(data: &[u8]) -> bool {
    let mut headers = [httparse::EMPTY_HEADER; 96];
    let mut request = httparse::Request::new(&mut headers);
    match request.parse(data) {
        Ok(httparse::Status::Complete(head)) => {
            let length = request
                .headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case("content-length"))
                .and_then(|h| std::str::from_utf8(h.value).ok()?.trim().parse::<usize>().ok())
                .unwrap_or(0);
            data.len() >= head.saturating_add(length)
        }
        _ => false,
    }
}

fn http_host(data: &[u8]) -> Option<String> {
    let mut headers = [httparse::EMPTY_HEADER; 96];
    let mut request = httparse::Request::new(&mut headers);
    request.parse(data).ok()?;
    let value = request.headers.iter().find(|h| h.name.eq_ignore_ascii_case("host"))?.value;
    let host = std::str::from_utf8(value).ok()?;
    clean_host(host.split(':').next()?)
}

#[cfg(test)]
mod tests {
    use super::super::quic::tests::seal_initial;
    use super::*;
    use etherparse::PacketBuilder;

    fn hello(host: &str, padding: usize) -> Vec<u8> {
        let mut ext = vec![];
        ext.extend_from_slice(&21u16.to_be_bytes());
        ext.extend_from_slice(&(padding as u16).to_be_bytes());
        ext.extend(std::iter::repeat_n(0, padding));
        let name = host.as_bytes();
        ext.extend_from_slice(&0u16.to_be_bytes());
        ext.extend_from_slice(&((name.len() + 5) as u16).to_be_bytes());
        ext.extend_from_slice(&((name.len() + 3) as u16).to_be_bytes());
        ext.push(0);
        ext.extend_from_slice(&(name.len() as u16).to_be_bytes());
        ext.extend_from_slice(name);
        let mut body = vec![3, 3];
        body.extend([7; 32]);
        body.push(0);
        body.extend_from_slice(&[0, 2, 0x13, 0x01, 1, 0]);
        body.extend_from_slice(&(ext.len() as u16).to_be_bytes());
        body.extend(ext);
        let mut out = vec![1];
        out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        out.extend(body);
        out
    }

    fn record(handshake: &[u8]) -> Vec<u8> {
        let mut out = vec![0x16, 3, 1];
        out.extend_from_slice(&(handshake.len() as u16).to_be_bytes());
        out.extend_from_slice(handshake);
        out
    }

    fn tcp(port: u16, seq: u32, syn: bool, payload: &[u8]) -> Vec<u8> {
        let b = PacketBuilder::ethernet2([1; 6], [2; 6]).ipv4([10, 0, 0, 2], [93, 184, 216, 34], 64).tcp(50123, port, seq, 1024);
        let b = if syn { b.syn() } else { b.ack(1) };
        let mut out = vec![];
        b.write(&mut out, payload).unwrap();
        out
    }

    fn names(signals: Vec<Signal>) -> Vec<String> {
        signals.into_iter().filter_map(|s| if let Signal::Named(n) = s { n.host } else { None }).collect()
    }

    #[test]
    fn names_a_tls_connection_split_and_reordered() {
        let data = record(&hello("Api.Example.com", 1800));
        let (a, rest) = data.split_at(1200);
        let (b, c) = rest.split_at(300);
        let mut d = Decoder::default();
        assert!(d.packet(1, &tcp(443, 99, true, &[])).is_empty());
        assert!(d.packet(1, &tcp(443, 1300, false, b)).is_empty());
        assert!(d.packet(1, &tcp(443, 100, false, a)).is_empty());
        assert_eq!(names(d.packet(1, &tcp(443, 1600, false, c))), vec!["api.example.com"]);
        assert!(d.packet(1, &tcp(443, 9999, false, b"later")).is_empty());
    }

    #[test]
    fn names_a_quic_connection() {
        let handshake = hello("video.example.org", 600);
        let mut frames = vec![0x06, 0x00];
        frames.extend_from_slice(&((handshake.len() as u16) | 0x4000).to_be_bytes());
        frames.extend_from_slice(&handshake);
        let datagram = seal_initial(&[9, 9, 9, 9, 1, 2, 3, 4], 0, &frames);
        let b = PacketBuilder::ethernet2([1; 6], [2; 6]).ipv4([10, 0, 0, 2], [93, 184, 216, 34], 64).udp(50124, 443);
        let mut out = vec![];
        b.write(&mut out, &datagram).unwrap();
        assert_eq!(names(Decoder::default().packet(1, &out)), vec!["video.example.org"]);
    }

    #[test]
    fn reads_an_unencrypted_request() {
        let mut d = Decoder::default();
        d.packet(1, &tcp(80, 9, true, &[]));
        let head = b"POST /track HTTP/1.1\r\nHost: plain.example.net\r\nContent-Length: 5\r\n\r\n";
        assert!(d.packet(1, &tcp(80, 10, false, head)).is_empty());
        let out = d.packet(1, &tcp(80, 10 + head.len() as u32, false, b"a=b&c"));
        assert!(matches!(&out[1], Signal::Plain(p) if p.bytes.ends_with(b"a=b&c")));
        assert_eq!(names(out), vec!["plain.example.net"]);
    }

    #[test]
    fn reads_a_capture_stream() {
        let mut file = vec![];
        {
            let mut w = pcap_file::pcap::PcapWriter::new(&mut file).unwrap();
            for data in [tcp(443, 9, true, &[]), tcp(443, 10, false, &record(&hello("one.example.com", 10)))] {
                let p = pcap_file::pcap::PcapPacket::new(std::time::Duration::from_secs(1), data.len() as u32, &data);
                w.write_packet(&p).unwrap();
            }
        }
        let (tx, rx) = flume::unbounded();
        read_capture(&file[..], &tx).unwrap();
        assert_eq!(names(rx.drain().collect()), vec!["one.example.com"]);
    }

    fn wires(signals: Vec<Signal>) -> Vec<Wire> {
        signals.into_iter().filter_map(|s| if let Signal::Named(n) = s { Some(n.wire) } else { None }).collect()
    }

    #[test]
    fn tells_encrypted_from_not() {
        let open = |port: u16, data: &[u8]| {
            let mut d = Decoder::default();
            d.packet(1, &tcp(port, 9, true, &[]));
            wires(d.packet(1, &tcp(port, 10, false, data)))
        };
        assert_eq!(open(443, &record(&hello("a.example.com", 4))), vec![Wire::Tls]);
        let mut old = hello("a.example.com", 4);
        old[4..6].copy_from_slice(&[3, 1]);
        assert_eq!(open(443, &record(&old)), vec![Wire::OldTls]);
        assert_eq!(open(8080, b"GET / HTTP/1.1\r\nHost: a.example.com\r\n\r\n"), vec![Wire::Plain]);
        assert_eq!(open(22, b"SSH-2.0-OpenSSH_9.8\r\n"), vec![Wire::Ssh]);
        assert_eq!(open(25, b"ehlo my-mac.local and more text\r\n"), vec![Wire::Plain]);
        assert_eq!(open(5222, &[0xee; 40]), vec![Wire::Other]);
    }

    #[test]
    fn knows_datagrams_by_what_is_in_them_and_not_by_port_alone() {
        let question = b"\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x06sample\x04test\x00\x00\x01\x00\x01";
        assert_eq!(datagram_wire(53, question), Some(Wire::Dns));
        assert_eq!(datagram_wire(5353, question), Some(Wire::Finding));
        assert_eq!(datagram_wire(53, b"not a name lookup at all"), None);
        let mut clock = [0u8; 48];
        clock[0] = 0x23;
        assert_eq!(datagram_wire(123, &clock), Some(Wire::Clock));
        assert_eq!(datagram_wire(123, &[9; 48]), None);
        let mut call = [0u8; 20];
        call[4..8].copy_from_slice(&[0x21, 0x12, 0xa4, 0x42]);
        assert_eq!(datagram_wire(3478, &call), Some(Wire::Call));
        let mut tunnel = [7u8; 148];
        tunnel[..4].copy_from_slice(&[1, 0, 0, 0]);
        assert_eq!(datagram_wire(40000, &tunnel), Some(Wire::Tunnel));
        assert_eq!(datagram_wire(51820, &[0; 30]), None);
    }

    #[test]
    fn an_answering_server_is_known_to_be_encrypted() {
        assert!(matches!(read_handshake(&[2, 0, 0, 70, 3, 3, 1]), Hello::Read { host: None, old: false }));
        assert!(matches!(read_handshake(&[2, 0, 0, 70, 3, 1, 1]), Hello::Read { host: None, old: true }));
    }

    #[test]
    fn ignores_garbage() {
        let mut d = Decoder::default();
        assert!(d.packet(1, &[0; 3]).is_empty());
        assert!(d.packet(99, &[0; 60]).is_empty());
        d.packet(1, &tcp(443, 9, true, &[]));
        assert!(names(d.packet(1, &tcp(443, 10, false, &[0x17, 3, 3, 0, 1, 0]))).is_empty());
        assert!(clean_host("bad host").is_none());
    }
}
