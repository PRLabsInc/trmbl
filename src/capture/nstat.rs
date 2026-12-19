use super::{Flow, Signal};
use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::raw::{c_char, c_int, c_void};

#[repr(C)]
struct RawEvent {
    source: u64,
    kind: i32,
    pid: i32,
    epid: i32,
    proto: i32,
    flags: u32,
    tx: u64,
    rx: u64,
    name: *const c_char,
    local: *const u8,
    local_len: u32,
    remote: *const u8,
    remote_len: u32,
}

extern "C" {
    fn oh_nstat_start(callback: extern "C" fn(*const RawEvent, *mut c_void), context: *mut c_void) -> c_int;
    fn oh_nstat_poll();
}

pub fn start(sender: flume::Sender<Signal>) -> Result<(), String> {
    let context = Box::into_raw(Box::new(sender)).cast();
    match unsafe { oh_nstat_start(on_event, context) } {
        0 => {}
        code => return Err(format!("macOS did not start network statistics (code {code})")),
    }
    std::thread::Builder::new()
        .name("traffic-poll".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_millis(1000));
            unsafe { oh_nstat_poll() };
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

extern "C" fn on_event(event: *const RawEvent, context: *mut c_void) {
    let (event, sender) = unsafe { (&*event, &*(context as *const flume::Sender<Signal>)) };
    let process = if event.name.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(event.name) }.to_string_lossy().to_string()
    };
    let flow = Flow {
        key: (0, event.source),
        pid: event.pid,
        epid: event.epid,
        process,
        udp: event.proto == 17,
        local: address(event.local, event.local_len),
        remote: address(event.remote, event.remote_len),
        loopback: event.flags & 1 != 0,
        link: link_name(event.flags >> 16),
        sent: event.tx,
        received: event.rx,
        closed: event.kind == 2,
    };
    let _ = sender.send(Signal::Flow(flow));
}

fn link_name(index: u32) -> String {
    if index == 0 {
        return String::new();
    }
    let mut name = [0 as c_char; libc::IF_NAMESIZE];
    if unsafe { libc::if_indextoname(index, name.as_mut_ptr()) }.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().to_string()
}

fn address(data: *const u8, len: u32) -> Option<SocketAddr> {
    if data.is_null() || len < 16 {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, len as usize) };
    let port = u16::from_be_bytes([bytes[2], bytes[3]]);
    let ip: IpAddr = match bytes[1] as i32 {
        libc::AF_INET => Ipv4Addr::new(bytes[4], bytes[5], bytes[6], bytes[7]).into(),
        libc::AF_INET6 if bytes.len() >= 24 => Ipv6Addr::from(<[u8; 16]>::try_from(&bytes[8..24]).ok()?).into(),
        _ => return None,
    };
    if ip.is_unspecified() || port == 0 {
        return None;
    }
    Some(SocketAddr::new(ip.to_canonical(), port))
}
