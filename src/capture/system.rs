use super::{Flow, Listener, Signal};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader};
use std::net::{IpAddr, SocketAddr};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const NETTOP: &str = "/usr/bin/nettop";
const BOUND: &[&str] = &["-L", "0", "-s", "1", "-x", "-n", "-t", "external", "-t", "loopback"];
const LOOSE_TCP: &[&str] = &["-L", "0", "-s", "1", "-x", "-n", "-t", "undefined", "-m", "tcp"];
const LOOSE_UDP: &[&str] = &["-L", "1", "-x", "-n", "-t", "undefined", "-m", "udp"];
const GLANCE_EVERY: Duration = Duration::from_secs(2);

pub fn start(sender: flume::Sender<Signal>) -> Result<(), String> {
    let heard = Arc::new(Mutex::new(Heard::default()));
    for (part, args) in [(0, BOUND), (1, LOOSE_TCP)] {
        let (sender, heard) = (sender.clone(), heard.clone());
        std::thread::Builder::new()
            .name("system-traffic".into())
            .spawn(move || loop {
                let _ = stream(&sender, &heard, part, args);
                std::thread::sleep(Duration::from_secs(5));
            })
            .map_err(|e| e.to_string())?;
    }
    std::thread::Builder::new()
        .name("system-listeners".into())
        .spawn(move || {
            let mut parser = Parser { salt: 2, ..Default::default() };
            loop {
                let _ = glance(&sender, &heard, &mut parser);
                std::thread::sleep(GLANCE_EVERY);
            }
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[derive(Default)]
struct Heard {
    parts: [Option<Vec<Listener>>; 3],
}

impl Heard {
    fn all(&self) -> Option<Vec<Listener>> {
        let mut all = vec![];
        for part in &self.parts {
            all.extend(part.as_ref()?.iter().cloned());
        }
        Some(all)
    }
}

fn stream(sender: &flume::Sender<Signal>, heard: &Mutex<Heard>, part: usize, args: &[&str]) -> std::io::Result<()> {
    let mut child =
        Command::new(NETTOP).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let _input = child.stdin.take();
    let Some(out) = child.stdout.take() else { return Ok(()) };
    let mut parser = Parser { salt: part as u8, ..Default::default() };
    for line in BufReader::new(out).lines() {
        let line = line?;
        for flow in parser.line(&line) {
            let _ = sender.send(Signal::Flow(flow));
        }
        if let Some(list) = parser.listening() {
            let mut heard = heard.lock().unwrap_or_else(|e| e.into_inner());
            heard.parts[part] = Some(list);
            if part == 0 {
                if let Some(all) = heard.all() {
                    let _ = sender.send(Signal::Listening(all));
                }
            }
        }
    }
    child.wait()?;
    Ok(())
}

fn glance(sender: &flume::Sender<Signal>, heard: &Mutex<Heard>, parser: &mut Parser) -> std::io::Result<()> {
    let out = Command::new(NETTOP).args(LOOSE_UDP).stdin(Stdio::null()).stderr(Stdio::null()).output()?;
    if !out.status.success() {
        return Err(std::io::Error::other("nettop failed"));
    }
    for flow in parser.glance(&String::from_utf8_lossy(&out.stdout)) {
        let _ = sender.send(Signal::Flow(flow));
    }
    heard.lock().unwrap_or_else(|e| e.into_inner()).parts[2] = Some(parser.rest());
    Ok(())
}

#[derive(Default)]
pub struct Parser {
    process: Option<(String, i32)>,
    frames: usize,
    base: HashMap<u64, (u64, u64)>,
    alive: HashMap<u64, Flow>,
    seen: HashSet<u64>,
    own_user: HashMap<i32, bool>,
    waiting: HashSet<Listener>,
    ready: Option<Vec<Listener>>,
    salt: u8,
}

impl Parser {
    pub fn line(&mut self, line: &str) -> Vec<Flow> {
        let columns: Vec<&str> = line.split(',').collect();
        if columns.len() < 6 {
            return vec![];
        }
        if columns[0] == "time" {
            return self.frame();
        }
        match columns[1].split_once(' ') {
            Some((proto, pair)) if pair.contains("<->") => {
                self.connection(proto, pair, columns[2], columns[4], columns[5]).into_iter().collect()
            }
            _ => {
                self.process = columns[1].rsplit_once('.').and_then(|(n, p)| Some((n.to_string(), p.parse().ok()?)));
                vec![]
            }
        }
    }

    pub fn listening(&mut self) -> Option<Vec<Listener>> {
        self.ready.take()
    }

    pub fn glance(&mut self, text: &str) -> Vec<Flow> {
        text.lines().flat_map(|line| self.line(line)).collect()
    }

    pub fn rest(&mut self) -> Vec<Listener> {
        self.ready = None;
        self.waiting.drain().collect()
    }

    fn frame(&mut self) -> Vec<Flow> {
        self.frames += 1;
        if self.frames > 1 {
            self.ready = Some(self.waiting.drain().collect());
        }
        let gone: Vec<u64> = self.alive.keys().filter(|k| !self.seen.contains(k)).copied().collect();
        self.seen.clear();
        gone.into_iter()
            .filter_map(|k| {
                self.base.remove(&k);
                self.alive.remove(&k).map(|f| Flow { closed: true, ..f })
            })
            .collect()
    }

    fn connection(&mut self, proto: &str, pair: &str, interface: &str, rx: &str, tx: &str) -> Option<Flow> {
        let (process, pid) = self.process.clone()?;
        if let Some(listener) = listener(proto, pair, interface, &process, pid) {
            self.waiting.insert(listener);
            return None;
        }
        if *self.own_user.entry(pid).or_insert_with(|| is_own(pid)) {
            return None;
        }
        let (local, remote) = pair.split_once("<->")?;
        let v6 = proto.ends_with('6');
        let remote = endpoint(remote, v6)?;
        let local = endpoint(local, v6);
        let (tx, rx): (u64, u64) = (tx.parse().ok()?, rx.parse().ok()?);
        let mut hasher = DefaultHasher::new();
        (self.salt, proto, pair, pid).hash(&mut hasher);
        let key = hasher.finish();
        let first = (tx, rx);
        let opening = self.frames <= 1;
        let base = *self.base.entry(key).or_insert(if opening { first } else { (0, 0) });
        self.seen.insert(key);
        let flow = Flow {
            key: (1, key),
            pid,
            epid: 0,
            process,
            udp: proto.starts_with("udp"),
            local,
            remote: Some(remote),
            loopback: interface.starts_with("lo"),
            link: interface.to_string(),
            sent: tx.saturating_sub(base.0),
            received: rx.saturating_sub(base.1),
            closed: false,
        };
        self.alive.insert(key, flow.clone());
        Some(flow)
    }
}

fn listener(proto: &str, pair: &str, interface: &str, process: &str, pid: i32) -> Option<Listener> {
    let (local, remote) = pair.split_once("<->")?;
    if remote != "*:*" && remote != "*.*" {
        return None;
    }
    let v6 = proto.ends_with('6');
    let (host, port) = if v6 { local.rsplit_once('.')? } else { local.rsplit_once(':')? };
    Some(Listener {
        pid,
        process: process.to_string(),
        udp: proto.starts_with("udp"),
        port: port.parse().ok().filter(|p| *p > 0)?,
        only_here: interface.starts_with("lo") || host == "::1" || host.starts_with("127."),
    })
}

fn endpoint(text: &str, v6: bool) -> Option<SocketAddr> {
    let (host, port) = if v6 { text.rsplit_once('.')? } else { text.rsplit_once(':')? };
    let ip: IpAddr = host.split('%').next()?.parse().ok()?;
    let port: u16 = port.parse().ok()?;
    if ip.is_unspecified() || port == 0 {
        return None;
    }
    Some(SocketAddr::new(ip.to_canonical(), port))
}

fn is_own(pid: i32) -> bool {
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as i32;
    let n = unsafe {
        libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut info as *mut libc::proc_bsdshortinfo).cast(), size)
    };
    n == size && info.pbsi_uid == unsafe { libc::getuid() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "time,,interface,state,bytes_in,bytes_out,rx_dupe,";

    #[test]
    fn reads_system_connections_and_counts_only_new_bytes() {
        let mut p = Parser::default();
        p.own_user.insert(393, false);
        assert!(p.line(HEAD).is_empty());
        assert!(p.line("20:00:45.1,apsd.393,,,44057,202325,0,").is_empty());
        let f = p.line("20:00:45.1,tcp4 192.168.1.11:59669<->17.242.13.4:5223,en0,Established,44057,202325,0,");
        assert_eq!(f[0].sent, 0);
        p.line(HEAD);
        p.line("20:00:47.1,apsd.393,,,44057,202425,0,");
        let f = p.line("20:00:47.1,tcp4 192.168.1.11:59669<->17.242.13.4:5223,en0,Established,44057,202425,0,");
        assert_eq!(f[0].sent, 100);
        assert_eq!(f[0].remote.unwrap().to_string(), "17.242.13.4:5223");
        p.line("20:00:47.2,tcp6 2001:db8::1.50000<->2606:4700:4700::1111.443,en0,Established,10,20,0,");
        p.line(HEAD);
        let closed = p.line(HEAD);
        assert!(closed.iter().all(|f| f.closed));
        assert_eq!(closed.len(), 2);
    }

    #[test]
    fn skips_listeners_and_own_processes() {
        let mut p = Parser::default();
        p.own_user.insert(1, false);
        p.own_user.insert(2, true);
        p.line(HEAD);
        p.line("20:00:45.1,launchd.1,,,0,0,0,");
        assert!(p.line("20:00:45.1,tcp4 127.0.0.1:8021<->*:*,lo0,Listen,,,,").is_empty());
        p.line("20:00:45.1,tcp6 *.5000<->*.*,,Listen,,,,");
        p.line("20:00:45.1,mine.2,,,0,0,0,");
        assert!(p.line("20:00:45.1,tcp4 10.0.0.2:1<->1.1.1.1:443,en0,Established,1,1,0,").is_empty());
        p.line(HEAD);
        let mut list: Vec<_> = p.listening().unwrap().into_iter().map(|l| (l.port, l.only_here, l.udp)).collect();
        list.sort();
        assert_eq!(list, vec![(5000, false, false), (8021, true, false)]);
        assert!(p.listening().is_none());
    }

    #[test]
    fn listeners_are_told_only_once_every_reader_has_reported() {
        let one = |port| Listener { pid: 1, process: "launchd".into(), udp: false, port, only_here: false };
        let mut heard = Heard::default();
        heard.parts[0] = Some(vec![one(22)]);
        heard.parts[1] = Some(vec![]);
        assert!(heard.all().is_none());
        heard.parts[2] = Some(vec![one(53)]);
        let ports: Vec<u16> = heard.all().unwrap().iter().map(|l| l.port).collect();
        assert_eq!(ports, vec![22, 53]);
    }

    #[test]
    fn a_glance_gives_its_listeners_at_once_and_closes_flows_on_the_next() {
        let mut p = Parser { salt: 2, ..Default::default() };
        p.own_user.insert(7, false);
        let first = format!("{HEAD}\n1,mDNSResponder.7,,,0,0,0,\n1,udp4 *:5353<->*:*,,,,,,\n1,udp4 10.0.0.2:5000<->10.0.0.9:53,utun3,,10,20,0,\n");
        let flows = p.glance(&first);
        assert_eq!((flows.len(), flows[0].sent, flows[0].closed), (1, 0, false));
        assert_eq!(p.rest().iter().map(|l| (l.port, l.udp)).collect::<Vec<_>>(), vec![(5353, true)]);
        let second = format!("{HEAD}\n2,mDNSResponder.7,,,0,0,0,\n2,udp4 10.0.0.2:5000<->10.0.0.9:53,utun3,,15,50,0,\n");
        let flows = p.glance(&second);
        assert_eq!((flows[0].sent, flows[0].received), (30, 5));
        assert!(p.rest().is_empty());
        let third = format!("{HEAD}\n3,mDNSResponder.7,,,0,0,0,\n");
        assert!(p.glance(&third).is_empty());
        let closed = p.glance(HEAD);
        assert_eq!((closed.len(), closed[0].closed), (1, true));
    }

    #[test]
    fn readers_never_share_a_flow_key() {
        let key = |salt| {
            let mut p = Parser { salt, ..Default::default() };
            p.own_user.insert(7, false);
            p.glance(&format!("{HEAD}\n1,a.7,,,0,0,0,\n1,tcp4 10.0.0.2:5000<->10.0.0.9:443,en0,Established,1,1,0,\n"))[0].key
        };
        assert_ne!(key(0), key(1));
    }
}

