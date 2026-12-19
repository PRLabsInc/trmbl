use crate::capture::Signal;
use serde::Deserialize;
use std::collections::HashMap;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Network,
    Sound,
    Storage,
    Camera,
    Socket,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Packets,
    Transfers,
    Samples,
}

impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Unit::Packets => "packets",
            Unit::Transfers => "reads and writes",
            Unit::Samples => "samples",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Way {
    pub bytes: u64,
    pub units: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub group: Group,
    pub on: bool,
    pub unit: Option<Unit>,
    pub into: Option<Way>,
    pub out: Option<Way>,
    pub in_users: Vec<i32>,
    pub out_users: Vec<i32>,
    pub at: f64,
}

#[derive(Debug, Deserialize)]
struct Raw {
    sound_at: f64,
    disks_at: f64,
    links: Vec<RawLink>,
    disks: Vec<RawDisk>,
    audio: Vec<RawAudio>,
    audio_users: Vec<RawUser>,
    cameras: Vec<RawCamera>,
    sockets: Vec<RawSocket>,
    usb: Vec<RawUsb>,
}

#[derive(Debug, Deserialize)]
struct RawLink {
    name: String,
    label: String,
    kind: String,
    up: bool,
    loopback: bool,
    #[serde(rename = "in")]
    into: u64,
    out: u64,
    packets_in: u64,
    packets_out: u64,
}

#[derive(Debug, Deserialize)]
struct RawDisk {
    id: u64,
    bsd: String,
    name: String,
    through: String,
    #[serde(rename = "where")]
    place: String,
    #[serde(rename = "in")]
    into: u64,
    out: u64,
    packets_in: u64,
    packets_out: u64,
}

#[derive(Debug, Deserialize)]
struct RawAudio {
    id: u32,
    uid: String,
    name: String,
    transport: String,
    #[serde(rename = "in")]
    into: Option<RawSide>,
    out: Option<RawSide>,
}

#[derive(Debug, Deserialize)]
struct RawSide {
    frame: u64,
    channels: u32,
    bits: u32,
    rate: f64,
    source: String,
    frames: f64,
    running: bool,
}

#[derive(Debug, Deserialize)]
struct RawUser {
    pid: i32,
    #[serde(rename = "in")]
    into: bool,
    out: bool,
    in_devices: Vec<u32>,
    out_devices: Vec<u32>,
}

#[derive(Debug, Deserialize)]
struct RawCamera {
    id: u32,
    name: String,
    running: bool,
}

#[derive(Debug, Deserialize)]
struct RawSocket {
    #[serde(rename = "type")]
    kind: String,
    number: u32,
    active: bool,
    through: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawUsb {
    name: String,
    #[serde(rename = "where")]
    place: u64,
}

extern "C" {
    fn oh_ports() -> *mut std::os::raw::c_char;
    fn oh_clock() -> f64;
    fn oh_free(text: *mut std::os::raw::c_char);
}

pub fn start(sender: flume::Sender<Signal>) -> std::io::Result<()> {
    std::thread::Builder::new().name("ports".into()).spawn(move || {
        let mut next = std::time::Instant::now();
        loop {
            if let Some(readings) = read() {
                if sender.send(Signal::Ports(readings)).is_err() {
                    return;
                }
            }
            next += std::time::Duration::from_secs(1);
            let now = std::time::Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                None => next = now,
            }
        }
    })?;
    Ok(())
}

fn read() -> Option<Vec<Reading>> {
    let text = unsafe {
        let raw = oh_ports();
        if raw.is_null() {
            return None;
        }
        let text = std::ffi::CStr::from_ptr(raw).to_string_lossy().to_string();
        oh_free(raw);
        text
    };
    let exact = Command::new("/usr/sbin/netstat")
        .args(["-ibn"])
        .stdin(Stdio::null())
        .output()
        .map(|o| exact_counts(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    readings(&text, &exact, unsafe { oh_clock() })
}

fn exact_counts(text: &str) -> HashMap<String, [u64; 4]> {
    let mut out = HashMap::new();
    for line in text.lines().filter(|l| l.contains("<Link#")) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(tail) = words.len().checked_sub(7).map(|n| &words[n..]) else { continue };
        let n: Vec<u64> = tail.iter().filter_map(|w| w.parse().ok()).collect();
        if let [packets_in, _, bytes_in, packets_out, _, bytes_out, _] = n[..] {
            out.insert(words[0].trim_end_matches('*').to_string(), [bytes_in, bytes_out, packets_in, packets_out]);
        }
    }
    out
}

fn readings(text: &str, exact: &HashMap<String, [u64; 4]>, links_at: f64) -> Option<Vec<Reading>> {
    let raw: Raw = serde_json::from_str(text).ok()?;
    let mut out = vec![];
    for l in &raw.links {
        let [bytes_in, bytes_out, packets_in, packets_out] = exact.get(&l.name).copied().unwrap_or([l.into, l.out, l.packets_in, l.packets_out]);
        let (group, name) = link_name(l);
        out.push(Reading {
            id: format!("link:{}", l.name),
            name,
            detail: l.name.clone(),
            group,
            on: l.up,
            unit: Some(Unit::Packets),
            into: Some(Way { bytes: bytes_in, units: packets_in }),
            out: Some(Way { bytes: bytes_out, units: packets_out }),
            in_users: vec![],
            out_users: vec![],
            at: links_at,
        });
    }
    for a in &raw.audio {
        let group = if a.transport.trim() == "virt" { Group::Software } else { Group::Sound };
        let users = |input: bool| -> Vec<i32> {
            raw.audio_users
                .iter()
                .filter(|u| if input { u.into && u.in_devices.contains(&a.id) } else { u.out && u.out_devices.contains(&a.id) })
                .map(|u| u.pid)
                .collect()
        };
        for (side, input) in [(&a.into, true), (&a.out, false)] {
            let Some(side) = side else { continue };
            let way = Way { bytes: (side.frames * side.frame as f64) as u64, units: side.frames as u64 };
            out.push(Reading {
                id: format!("sound:{}:{}", if input { "in" } else { "out" }, a.uid),
                name: sound_name(a, side, input),
                detail: format!("{:.0} kHz, {}-bit, {}", side.rate / 1000.0, side.bits, if side.channels == 1 { "1 channel".to_string() } else { format!("{} channels", side.channels) }),
                group,
                on: side.running,
                unit: Some(Unit::Samples),
                into: input.then_some(way),
                out: (!input).then_some(way),
                in_users: if input { users(true) } else { vec![] },
                out_users: if input { vec![] } else { users(false) },
                at: raw.sound_at,
            });
        }
    }
    for d in raw.disks.iter().filter(|d| d.through != "Virtual Interface") {
        let name = match (d.through.as_str(), d.place.as_str()) {
            ("Secure Digital", _) => "SD card slot".to_string(),
            (_, "Internal") => "Internal disk".to_string(),
            ("USB", _) => format!("USB: {}", d.name),
            ("PCI-Express" | "PCI", _) => format!("Thunderbolt: {}", d.name),
            _ if d.name.is_empty() => "External disk".to_string(),
            _ => d.name.clone(),
        };
        out.push(Reading {
            id: format!("disk:{}", d.id),
            name,
            detail: d.name.clone(),
            group: Group::Storage,
            on: !d.bsd.is_empty(),
            unit: Some(Unit::Transfers),
            into: Some(Way { bytes: d.into, units: d.packets_in }),
            out: Some(Way { bytes: d.out, units: d.packets_out }),
            in_users: vec![],
            out_users: vec![],
            at: raw.disks_at,
        });
    }
    for c in &raw.cameras {
        out.push(plain(format!("camera:{}", c.id), c.name.clone(), if c.running { "On now" } else { "Off" }, Group::Camera, c.running));
    }
    let mut sockets: Vec<&RawSocket> = raw.sockets.iter().collect();
    sockets.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.number.cmp(&b.number)));
    for s in sockets {
        let many = raw.sockets.iter().filter(|o| o.kind == s.kind).count() > 1;
        let name = if many { format!("{} port {}", s.kind, s.number) } else { s.kind.clone() };
        out.push(plain(format!("socket:{}:{}", s.kind, s.number), name, &plugged(s), Group::Socket, s.active));
    }
    for u in &raw.usb {
        let counted = raw.disks.iter().any(|d| d.through == "USB" && d.name == u.name) || raw.audio.iter().any(|a| a.transport == "usb " && a.name == u.name);
        if !counted {
            out.push(plain(format!("usb:{}", u.place), u.name.clone(), "Plugged in over USB", Group::Socket, true));
        }
    }
    Some(out)
}

fn plain(id: String, name: String, detail: &str, group: Group, on: bool) -> Reading {
    Reading { id, name, detail: detail.to_string(), group, on, unit: None, into: None, out: None, in_users: vec![], out_users: vec![], at: 0.0 }
}

fn plugged(s: &RawSocket) -> String {
    if !s.active {
        return "Nothing plugged in".into();
    }
    let carries: Vec<&str> = s
        .through
        .iter()
        .filter_map(|t| match t.as_str() {
            "USB2" | "USB3" => Some("USB"),
            "CIO" => Some("Thunderbolt"),
            "DisplayPort" => Some("a display"),
            "SD" => Some("a card"),
            _ => None,
        })
        .collect();
    let mut seen: Vec<&str> = vec![];
    for c in carries {
        if !seen.contains(&c) {
            seen.push(c);
        }
    }
    match seen.is_empty() {
        true => "Plugged in, power only".into(),
        false => format!("Plugged in, carrying {}", seen.join(" and ")),
    }
}

fn link_name(l: &RawLink) -> (Group, String) {
    let hardware = matches!(l.kind.as_str(), "IEEE80211" | "Ethernet" | "Bluetooth" | "WWAN" | "FireWire");
    let base = l.name.trim_end_matches(|c: char| c.is_ascii_digit());
    match base {
        _ if l.loopback => (Group::Software, "Inside this Mac".into()),
        _ if hardware => (Group::Network, l.label.split(" (").next().unwrap_or(&l.label).to_string() + &adapter_number(l)),
        "awdl" | "llw" => (Group::Software, "AirDrop and AirPlay over Wi-Fi".into()),
        "utun" | "ipsec" | "ppp" => (Group::Software, "Tunnel".into()),
        "vmenet" | "bridge" if l.label.is_empty() => (Group::Software, "Virtual machine network".into()),
        _ if l.label.is_empty() => (Group::Software, "Part of macOS".into()),
        _ => (Group::Software, l.label.clone()),
    }
}

fn adapter_number(l: &RawLink) -> String {
    if l.label.contains(" (") {
        return format!(" {}", l.name);
    }
    if l.label.starts_with("Thunderbolt") {
        return " networking".into();
    }
    String::new()
}

fn sound_name(a: &RawAudio, side: &RawSide, input: bool) -> String {
    match (a.transport.trim(), side.source.as_str(), input) {
        (_, "hdpn", _) => "Headphone jack".into(),
        (_, "emic", _) => "Headset mic in the jack".into(),
        ("bltn", "imic", _) => "Built-in mic".into(),
        ("bltn", "ispk", _) => "Built-in speakers".into(),
        ("hdmi", ..) => format!("HDMI sound: {}", a.name),
        ("dprt", ..) => format!("Display sound: {}", a.name),
        ("airp", ..) => format!("AirPlay: {}", a.name),
        ("blue" | "blea", _, true) => format!("Bluetooth mic: {}", a.name),
        ("blue" | "blea", ..) => format!("Bluetooth sound: {}", a.name),
        ("usb", _, true) => format!("USB mic: {}", a.name),
        ("usb", ..) => format!("USB sound: {}", a.name),
        _ => a.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"sound_at":1.5,"disks_at":1.6,
        "links":[
            {"index":14,"name":"en0","label":"Wi-Fi","kind":"IEEE80211","up":true,"loopback":false,"in":1024,"out":2048,"packets_in":3,"packets_out":4,"speed":0},
            {"index":7,"name":"en4","label":"Ethernet Adapter (en4)","kind":"Ethernet","up":true,"loopback":false,"in":0,"out":0,"packets_in":0,"packets_out":0,"speed":0},
            {"index":1,"name":"lo0","label":"","kind":"","up":true,"loopback":true,"in":9,"out":9,"packets_in":1,"packets_out":1,"speed":0},
            {"index":19,"name":"utun3","label":"","kind":"","up":true,"loopback":false,"in":0,"out":9,"packets_in":0,"packets_out":1,"speed":0}],
        "disks":[
            {"id":5,"bsd":"disk0","name":"SSD","through":"Apple Fabric","where":"Internal","in":10,"out":20,"packets_in":1,"packets_out":2},
            {"id":6,"bsd":"disk4","name":"Disk Image","through":"Virtual Interface","where":"","in":10,"out":20,"packets_in":1,"packets_out":2},
            {"id":7,"bsd":"disk5","name":"Stick","through":"USB","where":"External","in":1,"out":2,"packets_in":1,"packets_out":2}],
        "audio":[
            {"id":94,"uid":"jack","name":"External Headphones","transport":"bltn","out":{"frame":8,"channels":2,"bits":32,"rate":48000,"active":1,"source":"hdpn","frames":48000.0,"running":true}},
            {"id":89,"uid":"mic","name":"Microphone","transport":"bltn","in":{"frame":4,"channels":1,"bits":32,"rate":48000,"active":1,"source":"imic","frames":0,"running":false}},
            {"id":49,"uid":"v","name":"Call Audio","transport":"virt","in":{"frame":4,"channels":1,"bits":32,"rate":48000,"active":1,"source":"","frames":0,"running":false}}],
        "audio_users":[{"pid":77,"in":false,"out":true,"in_devices":[],"out_devices":[94]},{"pid":78,"in":true,"out":false,"in_devices":[94],"out_devices":[]}],
        "cameras":[{"id":33,"name":"Camera","running":false}],
        "sockets":[{"type":"USB-C","number":2,"active":true,"through":["CC","USB2","USB3"]},{"type":"USB-C","number":1,"active":false,"through":[]},{"type":"MagSafe 3","number":1,"active":true,"through":["CC"]}],
        "usb":[{"name":"Stick","where":1},{"name":"Keyboard","where":2}]}"#;

    fn sample() -> Vec<Reading> {
        let exact = exact_counts("Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll\nen0 1500 <Link#14> 02:00:00:00:00:05 51 0 1500 37 0 2300 0\nen0 1500 192.168.1 192.168.1.2 51 - 1500 37 - 2300 -\nlo0 16384 <Link#1> 3 0 99 3 0 99 0\n");
        assert_eq!(exact["lo0"], [99, 99, 3, 3]);
        readings(SAMPLE, &exact, 2.0).unwrap()
    }

    fn named<'a>(all: &'a [Reading], name: &str) -> &'a Reading {
        all.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("{name} in {:?}", all.iter().map(|r| &r.name).collect::<Vec<_>>()))
    }

    #[test]
    fn network_ports_use_the_exact_counts_and_tunnels_are_not_called_hardware() {
        let all = sample();
        let wifi = named(&all, "Wi-Fi");
        assert_eq!((wifi.into, wifi.out), (Some(Way { bytes: 1500, units: 51 }), Some(Way { bytes: 2300, units: 37 })));
        assert_eq!((wifi.group, wifi.at), (Group::Network, 2.0));
        assert_eq!(named(&all, "Headphone jack").at, 1.5);
        assert_eq!(named(&all, "Ethernet Adapter en4").group, Group::Network);
        assert_eq!(named(&all, "Tunnel").group, Group::Software);
        assert_eq!(named(&all, "Inside this Mac").group, Group::Software);
    }

    #[test]
    fn sound_goes_one_way_and_names_who_is_using_it() {
        let all = sample();
        let jack = named(&all, "Headphone jack");
        assert_eq!((jack.into, jack.out.unwrap().bytes), (None, 384_000));
        assert_eq!((jack.out_users.clone(), jack.in_users.clone()), (vec![77], vec![]));
        let mic = named(&all, "Built-in mic");
        assert!(mic.out.is_none() && mic.into.is_some() && !mic.on);
        assert_eq!(named(&all, "Call Audio").group, Group::Software);
    }

    #[test]
    fn sockets_say_what_they_carry_and_never_a_byte_count() {
        let all = sample();
        assert_eq!(named(&all, "USB-C port 2").detail, "Plugged in, carrying USB");
        assert_eq!(named(&all, "USB-C port 1").detail, "Nothing plugged in");
        assert_eq!(named(&all, "MagSafe 3").detail, "Plugged in, power only");
        assert!(all.iter().filter(|r| matches!(r.group, Group::Socket | Group::Camera)).all(|r| r.unit.is_none()));
        assert!(named(&all, "USB: Stick").unit.is_some());
        assert!(all.iter().any(|r| r.name == "Keyboard") && !all.iter().any(|r| r.name == "Stick"));
        assert!(!all.iter().any(|r| r.detail == "Disk Image"));
    }
}
