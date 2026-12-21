use crate::engine::Engine;
use crate::notices::{Area, Notice};
use crate::risk::Level;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Weak;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Neighbor {
    pub ip: String,
    pub hw: String,
    pub iface: String,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub ip: String,
    pub network: String,
    pub maker: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub hw: String,
    pub ip: String,
    pub maker: String,
    pub private: bool,
    pub router: bool,
    pub mine: bool,
    pub here: bool,
    pub first: i64,
    pub last: i64,
}

impl Device {
    pub fn name(&self) -> String {
        match (self.mine, self.router, self.private, self.maker.is_empty()) {
            (true, ..) => "This Mac".into(),
            (_, true, _, false) => format!("Router, made by {}", self.maker),
            (_, true, _, true) => "Router".into(),
            (_, _, true, _) => "A device hiding its hardware ID".into(),
            (_, _, _, false) => format!("A device made by {}", self.maker),
            _ => "A device with an unlisted maker".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wifi {
    pub on: bool,
    pub security: String,
    pub weak: bool,
    pub profile: String,
    pub familiar: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiSeen {
    pub routers: Vec<String>,
    pub security: String,
}

pub fn strength(security: &str) -> Option<u8> {
    match security {
        "None" => Some(0),
        "WEP" | "Dynamic WEP" | "Open (enhanced)" => Some(1),
        "WPA Personal" | "WPA Enterprise" => Some(2),
        "" => None,
        _ => Some(3),
    }
}

pub fn profile_from(airport: &str) -> String {
    field(airport, "ProfileID").unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Network {
    pub checked: i64,
    pub iface: String,
    pub gateway: Option<String>,
    pub router_hw: Option<String>,
    pub seeing: bool,
    pub offline_since: Option<i64>,
    pub outages: Vec<(i64, i64)>,
    pub devices: Vec<Device>,
    pub dns: Vec<String>,
    pub proxies: Vec<String>,
    pub hosts: usize,
    pub wifi: Wifi,
}


pub fn hw(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() != 6 || parts.iter().any(|p| p.is_empty() || p.len() > 2 || !p.chars().all(|c| c.is_ascii_hexdigit())) {
        return None;
    }
    Some(parts.iter().map(|p| format!("{:0>2}", p.to_ascii_lowercase())).collect::<Vec<_>>().join(":"))
}

fn group_or_broadcast(hw: &str) -> bool {
    let first = u8::from_str_radix(&hw[..2], 16).unwrap_or(1);
    first & 1 == 1 || hw == "00:00:00:00:00:00"
}

pub fn private(hw: &str) -> bool {
    u8::from_str_radix(&hw[..2], 16).map(|b| b & 2 == 2).unwrap_or(false)
}

pub fn maker(hw: &str) -> String {
    if private(hw) {
        return String::new();
    }
    oui_data::lookup(hw).map(|r| tidy(r.organization())).unwrap_or_default()
}

fn tidy(name: &str) -> String {
    let mut out = name.trim().to_string();
    let shout = out.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase()) && out.len() > 4;
    if shout {
        out = out
            .split_whitespace()
            .map(|w| {
                let mut c = w.chars();
                c.next().map(|f| f.to_string() + &c.as_str().to_lowercase()).unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    for end in [", Inc", " Inc", ", Ltd", " Ltd", " Co.,", " Co.", " Corporation", " Corp", " Limited", " Gmbh", " GmbH", " LLC", " Llc", " B.V.", " B.v."] {
        if let Some(cut) = out.find(end) {
            out.truncate(cut);
        }
    }
    out.trim_end_matches([',', '.']).trim().to_string()
}

pub fn parse_arp(text: &str) -> Vec<Neighbor> {
    let mut out = vec![];
    for line in text.lines() {
        let (Some(open), Some(close)) = (line.find('('), line.find(')')) else { continue };
        let ip = line[open + 1..close].to_string();
        let rest: Vec<&str> = line[close + 1..].split_whitespace().collect();
        let Some(at) = rest.iter().position(|w| *w == "at") else { continue };
        let Some(hw) = rest.get(at + 1).and_then(|r| hw(r)) else { continue };
        let iface = rest.iter().position(|w| *w == "on").and_then(|i| rest.get(i + 1)).map(|s| s.to_string()).unwrap_or_default();
        if group_or_broadcast(&hw) || ip.starts_with("169.254.") && iface.is_empty() {
            continue;
        }
        out.push(Neighbor { ip, hw, iface, mine: rest.contains(&"permanent") });
    }
    out
}

pub fn parse_ndp(text: &str) -> Vec<Neighbor> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let w: Vec<&str> = line.split_whitespace().collect();
            let (addr, raw, netif) = (w.first()?, w.get(1)?, w.get(2)?);
            let hw = hw(raw)?;
            if group_or_broadcast(&hw) {
                return None;
            }
            let ip = addr.split('%').next()?.to_string();
            Some(Neighbor { ip, hw, iface: netif.to_string(), mine: w.contains(&"permanent") })
        })
        .collect()
}

pub fn parse_dns(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut scoped = false;
    for line in text.lines() {
        if line.starts_with("DNS configuration (for scoped queries)") {
            scoped = true;
        }
        if scoped {
            break;
        }
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("nameserver[") {
            if let Some(addr) = rest.split(':').skip(1).collect::<Vec<_>>().join(":").split_whitespace().next() {
                if !out.iter().any(|x| x == addr) {
                    out.push(addr.to_string());
                }
            }
        }
    }
    out
}

pub fn parse_proxy(text: &str) -> Vec<String> {
    let mut on: BTreeMap<String, bool> = BTreeMap::new();
    let mut at: HashMap<String, String> = HashMap::new();
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once(" : ") else { continue };
        let (k, v) = (k.trim(), v.trim());
        for kind in ["HTTP", "HTTPS", "SOCKS", "ProxyAutoConfig", "FTP", "RTSP", "Gopher"] {
            if k == format!("{kind}Enable") {
                on.insert(kind.to_string(), v == "1");
            }
            if k == format!("{kind}Proxy") || (kind == "ProxyAutoConfig" && k == "ProxyAutoConfigURLString") {
                at.entry(kind.to_string()).or_default().insert_str(0, v);
            }
            if k == format!("{kind}Port") {
                at.entry(kind.to_string()).or_default().push_str(&format!(":{v}"));
            }
        }
    }
    on.into_iter()
        .filter(|(_, on)| *on)
        .map(|(kind, _)| {
            let label = match kind.as_str() {
                "ProxyAutoConfig" => "Automatic setup file".to_string(),
                "SOCKS" => "SOCKS proxy".to_string(),
                k => format!("{k} proxy"),
            };
            match at.get(&kind) {
                Some(a) if !a.is_empty() && !a.starts_with(':') => format!("{label} at {a}"),
                _ => label,
            }
        })
        .collect()
}

pub fn hosts_entries(text: &str) -> Vec<String> {
    let stock = ["127.0.0.1 localhost", "255.255.255.255 broadcasthost", "::1 localhost", "fe80::1%lo0 localhost"];
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty() && !stock.contains(&l.as_str()))
        .collect()
}

fn run(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn ask_scutil(keys: &[String]) -> Vec<String> {
    use std::io::Write;
    let Ok(mut child) = std::process::Command::new("/usr/sbin/scutil").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn() else { return vec![] };
    if let Some(mut input) = child.stdin.take() {
        let script: String = keys.iter().map(|k| format!("get {k}\nd.show\n")).collect();
        let _ = input.write_all(script.as_bytes());
    }
    let out = child.wait_with_output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    out.split("<dictionary> {").skip(1).map(|x| x.to_string()).collect()
}

pub fn field(dict: &str, name: &str) -> Option<String> {
    dict.lines().find_map(|l| {
        let (k, v) = l.split_once(" : ")?;
        (l.starts_with("  ") && !l.starts_with("   ") && k.trim() == name).then(|| v.trim().to_string())
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Session {
    pub iface: String,
    pub router: String,
    pub router_hw: Option<String>,
    pub address: String,
    pub lease: String,
}

pub fn session_from(global: &str, ipv4: &str, dhcp: &str) -> Option<Session> {
    let router = field(global, "Router").or_else(|| field(ipv4, "Router"))?;
    let resolved = field(ipv4, "ARPResolvedIPAddress");
    let router_hw = field(ipv4, "ARPResolvedHardwareAddress").filter(|_| resolved.as_deref().is_none_or(|r| r == router)).and_then(|h| hw(&h));
    let address = ipv4.lines().skip_while(|l| !l.trim_start().starts_with("Addresses")).nth(1).and_then(|l| l.split(" : ").nth(1)).map(|s| s.trim().to_string()).unwrap_or_default();
    Some(Session { iface: field(global, "PrimaryInterface").unwrap_or_default(), router, router_hw, address, lease: field(dhcp, "LeaseStartTime").unwrap_or_default() })
}

fn session() -> Option<Session> {
    let global = ask_scutil(&["State:/Network/Global/IPv4".to_string()]).into_iter().next()?;
    let service = field(&global, "PrimaryService")?;
    let rest = ask_scutil(&[format!("State:/Network/Service/{service}/IPv4"), format!("State:/Network/Service/{service}/DHCP")]);
    session_from(&global, rest.first().map(String::as_str).unwrap_or(""), rest.get(1).map(String::as_str).unwrap_or(""))
}

extern "C" {
    fn oh_wifi(security: *mut std::os::raw::c_char, len: usize) -> std::os::raw::c_int;
}

pub fn wifi() -> Wifi {
    let mut buf = [0 as std::os::raw::c_char; 64];
    let state = unsafe { oh_wifi(buf.as_mut_ptr(), buf.len()) };
    let security = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
    let weak = state == 1 && matches!(security.as_str(), "None" | "WEP" | "Dynamic WEP" | "WPA Personal" | "WPA Enterprise");
    Wifi { on: state == 1, weak, security, profile: String::new(), familiar: None }
}

static NEAR: std::sync::Mutex<Option<(i64, Vec<Neighbor>)>> = std::sync::Mutex::new(None);

static FIREWALL: std::sync::Mutex<Option<crate::blocks::Firewall>> = std::sync::Mutex::new(None);

pub fn firewall() -> Option<crate::blocks::Firewall> {
    FIREWALL.lock().ok().and_then(|f| *f)
}

fn hear_near(path: std::path::PathBuf) {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::io::AsRawFd;
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = std::os::unix::net::UnixListener::bind(&path) else { return };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let _ = std::thread::Builder::new().name("near".into()).spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let (mut uid, mut gid) = (1, 1);
            if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 || uid != 0 {
                continue;
            }
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut text = String::new();
            if stream.take(4 << 20).read_to_string(&mut text).is_ok() {
                if let (Some(firewall), Ok(mut held)) = (crate::blocks::Firewall::read(&text, crate::engine::now()), FIREWALL.lock()) {
                    *held = Some(firewall);
                }
                if let Ok(mut held) = NEAR.lock() {
                    *held = Some((crate::engine::now(), parse_arp_and_ndp(&text)));
                }
            }
        }
    });
}

fn parse_arp_and_ndp(text: &str) -> Vec<Neighbor> {
    let (arp, rest) = text.split_once("\n---\n").unwrap_or((text, ""));
    let ndp = rest.split_once("\n---\n").map_or(rest, |(n, _)| n);
    let mut out = parse_arp(arp);
    for n in parse_ndp(ndp) {
        if !n.mine && !out.iter().any(|x| x.hw == n.hw) {
            out.push(n);
        }
    }
    out
}

fn near(at: i64, iface: &str) -> Option<Vec<Neighbor>> {
    let held = NEAR.lock().ok()?;
    let (when, list) = held.as_ref()?;
    (at - when < 60).then(|| list.iter().filter(|n| n.iface == iface).cloned().collect())
}

pub struct Look {
    pub at: i64,
    pub session: Option<Session>,
    pub neighbors: Option<Vec<Neighbor>>,
    pub dns: Vec<String>,
    pub proxies: Vec<String>,
    pub hosts: Vec<String>,
    pub wifi: Wifi,
}

pub fn look(at: i64) -> Look {
    let session = session();
    let neighbors = session.as_ref().and_then(|s| near(at, &s.iface));
    let mut wifi = wifi();
    if let Some(s) = session.as_ref().filter(|_| wifi.on) {
        wifi.profile = ask_scutil(&[format!("State:/Network/Interface/{}/AirPort", s.iface)]).first().map(|a| profile_from(a)).unwrap_or_default();
    }
    Look {
        at,
        session,
        neighbors,
        dns: parse_dns(&run("/usr/sbin/scutil", &["--dns"])),
        proxies: parse_proxy(&run("/usr/sbin/scutil", &["--proxy"])),
        hosts: hosts_entries(&std::fs::read_to_string("/etc/hosts").unwrap_or_default()),
        wifi,
    }
}

#[derive(Default)]
pub struct Memory {
    last: Option<(Session, Vec<String>, Vec<String>)>,
    offline: Option<i64>,
}

fn same_network(a: &Session, b: &Session) -> bool {
    a.iface == b.iface && a.router == b.router && a.address == b.address && a.lease == b.lease
}

pub fn judge(store: &Store, memory: &mut Memory, l: &Look) -> (Network, Vec<Notice>) {
    let mut notes = vec![];
    let at = l.at;
    match (&l.session, memory.offline) {
        (None, None) => memory.offline = Some(at),
        (Some(_), Some(from)) => {
            if at - from >= 30 {
                let _ = store.watch("outage", &from.to_string(), &at, at);
            }
            memory.offline = None;
        }
        _ => {}
    }
    let mut outages: Vec<(i64, i64)> = store.watched::<i64>("outage").unwrap_or_default().into_iter().filter_map(|w| Some((w.key.parse().ok()?, w.value))).collect();
    outages.sort_by(|a, b| b.0.cmp(&a.0));
    outages.truncate(20);
    let joined = |list: &[String]| list.join(", ");
    if let Some(now) = &l.session {
        if let Some((before, dns, proxies)) = memory.last.as_ref().filter(|(b, ..)| same_network(b, now)) {
            if let (Some(old), Some(new)) = (&before.router_hw, &now.router_hw) {
                if old != new {
                    notes.push(Notice::new(
                        format!("net:router:{}:{new}", now.router),
                        Area::Network,
                        Level::Look,
                        "Your router's hardware address changed",
                        format!("The router at {} answered as {old} and now answers as {new}, without your Mac leaving the network.", now.router),
                        "If you did not restart or replace your router, look at the devices on this network and leave it if one is unknown.",
                        at,
                    ));
                }
            }
            if dns != &l.dns && !l.dns.is_empty() {
                notes.push(Notice::new(
                    format!("net:dns:{}", l.dns.join(",")),
                    Area::Network,
                    Level::Look,
                    "Your Mac looks up names somewhere new",
                    format!("Website names are now looked up at {}. A moment ago it was {}, on the same network.", joined(&l.dns), if dns.is_empty() { "nothing set".into() } else { joined(dns) }),
                    "A VPN or a settings change can do this. If you did neither, check System Settings, Network, Details, DNS.",
                    at,
                ));
            }
            if proxies != &l.proxies && !l.proxies.is_empty() {
                notes.push(Notice::new(
                    format!("net:proxy:{}", l.proxies.join(",")),
                    Area::Network,
                    Level::Look,
                    "Web traffic now goes through a proxy",
                    format!("Your Mac was just set to send traffic through: {}.", l.proxies.join("; ")),
                    "Work Macs and some VPNs set this. If you did not, turn it off in System Settings, Network, Details, Proxies.",
                    at,
                ));
            }
        }
        memory.last = Some((now.clone(), l.dns.clone(), l.proxies.clone()));
    }

    let before = store.watched::<Vec<String>>("hosts").unwrap_or_default().into_iter().next().map(|w| w.value);
    if let Some(before) = before {
        let added: Vec<&String> = l.hosts.iter().filter(|h| !before.contains(h)).collect();
        if !added.is_empty() {
            let list = added.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; ");
            notes.push(Notice::new(
                format!("net:hosts:{list}"),
                Area::Network,
                Level::Look,
                "Website names were pointed at other addresses",
                format!("New lines in the Mac's hosts file: {list}."),
                "Developer tools and ad blockers add lines here. If you do not know why these are here, remove them from /etc/hosts.",
                at,
            ));
        }
    }
    let _ = store.watch("hosts", "now", &l.hosts, at);

    if l.wifi.weak {
        notes.push(Notice::new(
            format!("net:wifi:{}", l.wifi.security),
            Area::Network,
            Level::Look,
            if l.wifi.security == "None" { "This Wi-Fi has no password".to_string() } else { format!("This Wi-Fi uses old {} protection", l.wifi.security) },
            "Others nearby can read what is not encrypted, and they can join without asking.".to_string(),
            "Use a VPN here, or a network with WPA2 or WPA3.",
            at,
        ));
    }

    let mut wifi = l.wifi.clone();
    if let (true, false, Some(hw)) = (wifi.on, wifi.profile.is_empty(), l.session.as_ref().and_then(|s| s.router_hw.clone())) {
        let seen = store.watched::<WifiSeen>("wifi").unwrap_or_default().into_iter().find(|w| w.key == wifi.profile).map(|w| w.value);
        let mut keep = seen.clone().unwrap_or(WifiSeen { routers: vec![], security: wifi.security.clone() });
        wifi.familiar = seen.as_ref().map(|s| s.routers.contains(&hw));
        if let Some(before) = &seen {
            if !before.routers.contains(&hw) {
                let made = maker(&hw);
                notes.push(Notice::new(
                    format!("net:copycat:{}:{hw}", wifi.profile),
                    Area::Network,
                    Level::Look,
                    "This Wi-Fi has a router your Mac has not met before",
                    format!(
                        "Your Mac joined a Wi-Fi network it knows by name, but the router answering is {hw}{}, not the one it found here every time before. A copycat network that borrows a trusted name looks exactly like this.",
                        if made.is_empty() { String::new() } else { format!(", made by {made}") }
                    ),
                    "If this is your home or office and nobody replaced the router, disconnect and ask who runs it. A café or hotel chain using one name in many places explains it.",
                    at,
                ));
                keep.routers.push(hw.clone());
            }
            if let (Some(was), Some(now)) = (strength(&before.security), strength(&wifi.security)) {
                if now < was {
                    notes.push(Notice::new(
                        format!("net:downgrade:{}:{}", wifi.profile, wifi.security),
                        Area::Network,
                        Level::High,
                        "This Wi-Fi is less protected than before",
                        format!("Every time before, this network used {}. Now it uses {}. A copycat network often has weaker protection than the real one.", before.security, if wifi.security == "None" { "no password".to_string() } else { wifi.security.clone() }),
                        "Disconnect and forget this network unless you know it was changed on purpose.",
                        at,
                    ));
                } else {
                    keep.security = wifi.security.clone();
                }
            }
        } else {
            keep.routers.push(hw.clone());
        }
        let _ = store.watch("wifi", &wifi.profile, &keep, at);
    }

    let router_ip = l.session.as_ref().map(|s| s.router.clone());
    let router_hw = l.session.as_ref().and_then(|s| s.router_hw.clone());
    let mut devices: Vec<Device> = vec![];
    if let (Some(list), Some(ip), Some(network)) = (&l.neighbors, &router_ip, &router_hw) {
        if let Some(answer) = list.iter().find(|n| &n.ip == ip).filter(|n| &n.hw != network) {
            notes.push(Notice::new(
                format!("net:spoof:{}", answer.hw),
                Area::Network,
                Level::High,
                "Another device is answering as your router",
                format!("When your Mac joined, the router at {ip} was {network}. Now {} answers for that address. Someone on the network may be reading your traffic.", answer.hw),
                "Leave this network if you do not trust everyone on it. At home, restart the router and check its list of connected devices.",
                at,
            ));
        }
        let known: HashMap<String, crate::store::Watched<Seen>> = store.watched::<Seen>("device").unwrap_or_default().into_iter().filter(|w| &w.value.network == network).map(|w| (w.key.clone(), w)).collect();
        let fresh = known.is_empty();
        for n in list {
            if devices.iter().any(|d| d.hw == n.hw) {
                continue;
            }
            let made = maker(&n.hw);
            let router = &n.hw == network;
            let key = format!("{network}/{}", n.hw);
            if !fresh && !n.mine && !router && !known.contains_key(&key) {
                let who = if private(&n.hw) { "A device hiding its hardware ID".to_string() } else if made.is_empty() { "A device".to_string() } else { format!("A device made by {made}") };
                notes.push(Notice::new(
                    format!("net:device:{}", n.hw),
                    Area::Network,
                    Level::Note,
                    format!("{who} joined your network"),
                    format!("It took the address {} and answers as {}.", n.ip, n.hw),
                    "If you do not recognize it and this is your own network, change the Wi-Fi password.",
                    at,
                ));
            }
            let _ = store.watch("device", &key, &Seen { ip: n.ip.clone(), network: network.clone(), maker: made.clone() }, at);
            let first = known.get(&key).map(|w| w.first).unwrap_or(at);
            devices.push(Device { hw: n.hw.clone(), ip: n.ip.clone(), maker: made, private: private(&n.hw), router, mine: n.mine, here: true, first, last: at });
        }
        for w in known.values() {
            let hw = w.key.rsplit('/').next().unwrap_or(&w.key).to_string();
            if !devices.iter().any(|d| d.hw == hw) {
                devices.push(Device { hw: hw.clone(), ip: w.value.ip.clone(), maker: w.value.maker.clone(), private: private(&hw), router: false, mine: false, here: false, first: w.first, last: w.last });
            }
        }
        devices.sort_by(|a, b| b.mine.cmp(&a.mine).then(b.router.cmp(&a.router)).then(b.here.cmp(&a.here)).then(b.last.cmp(&a.last)));
    }
    let net = Network {
        checked: at,
        iface: l.session.as_ref().map(|s| s.iface.clone()).unwrap_or_default(),
        gateway: router_ip,
        router_hw,
        seeing: l.neighbors.is_some(),
        offline_since: memory.offline,
        outages,
        devices,
        dns: l.dns.clone(),
        proxies: l.proxies.clone(),
        hosts: l.hosts.len(),
        wifi,
    };
    (net, notes)
}

pub fn start(engine: Weak<Engine>, dir: &std::path::Path) {
    hear_near(dir.join("near.sock"));
    let _ = std::thread::Builder::new().name("network".into()).spawn(move || {
        let mut memory = Memory::default();
        while let Some(e) = engine.upgrade() {
            let l = look(crate::engine::now());
            let judged = e.store.lock().ok().map(|s| judge(&s, &mut memory, &l));
            if let Some((net, notes)) = judged {
                e.set_network(net);
                for n in notes {
                    e.notice(n);
                }
            }
            drop(e);
            std::thread::sleep(Duration::from_secs(15));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARP: &str = "? (192.168.1.1) at 0:0:5e:0:53:1 on en0 ifscope [ethernet]
? (192.168.1.3) at a:0:0:0:0:2a on en0 ifscope [ethernet]
? (192.168.1.6) at 76:0:0:0:0:6 on en0 ifscope permanent [ethernet]
? (192.168.1.9) at (incomplete) on en0 ifscope [ethernet]
? (192.168.1.255) at ff:ff:ff:ff:ff:ff on en0 ifscope [ethernet]
? (224.0.0.251) at 1:0:5e:0:0:fb on en0 ifscope permanent [ethernet]";

    const NDP: &str = "Neighbor                                Linklayer Address  Netif Expire    St Flgs Prbs
fe80::1%lo0                             (incomplete)         lo0 permanent R
fe80::aa:bbff:fecc:1%en0                0:1b:63:aa:bb:cc    en0 23h59m58s S
fe80::aa:bbff:fecc:2%awdl0         2:0:0:0:0:0        awdl0 permanent R";

    fn session(hw: &str) -> Session {
        Session { iface: "en0".into(), router: "192.168.1.1".into(), router_hw: Some(hw.into()), address: "192.168.1.6".into(), lease: "12/07/2026 19:00:00".into() }
    }

    fn look(at: i64, s: Session, neighbors: Option<Vec<Neighbor>>) -> Look {
        Look { at, session: Some(s), neighbors, dns: vec!["1.1.1.1".into()], proxies: vec![], hosts: vec![], wifi: Wifi::default() }
    }

    fn n(ip: &str, hw: &str) -> Neighbor {
        Neighbor { ip: ip.into(), hw: hw.into(), iface: "en0".into(), mine: false }
    }

    const R: &str = "00:00:5e:00:53:01";

    #[test]
    fn reads_the_neighbor_tables_and_pads_short_hardware_addresses() {
        let got = parse_arp_and_ndp(&format!("{ARP}\n---\n{NDP}"));
        assert_eq!(got.iter().map(|n| (n.ip.as_str(), n.hw.as_str(), n.mine)).collect::<Vec<_>>(), vec![
            ("192.168.1.1", R, false),
            ("192.168.1.3", "0a:00:00:00:00:2a", false),
            ("192.168.1.6", "76:00:00:00:00:06", true),
            ("fe80::aa:bbff:fecc:1", "00:1b:63:aa:bb:cc", false),
        ]);
        assert!(private("0a:00:00:00:00:2a"));
        assert!(!private(R));
    }

    #[test]
    fn reads_the_router_from_the_system_network_store() {
        let global = "\n  PrimaryInterface : en0\n  PrimaryService : ABC\n  Router : 192.168.1.1\n}";
        let ipv4 = "\n  ARPResolvedHardwareAddress : 00:00:5e:00:53:01\n  ARPResolvedIPAddress : 192.168.1.1\n  AdditionalRoutes : <array> {\n    0 : <dictionary> {\n      DestinationAddress : 192.168.1.6\n    }\n  }\n  Addresses : <array> {\n    0 : 192.168.1.6\n  }\n  Router : 192.168.1.1\n}";
        let dhcp = "\n  LeaseStartTime : 12/07/2026 19:00:00\n}";
        assert_eq!(session_from(global, ipv4, dhcp), Some(session(R)));
        assert_eq!(session_from("\n  PrimaryInterface : en0\n}", "", ""), None);
    }

    #[test]
    fn reads_name_servers_proxies_and_the_hosts_file() {
        let dns = "DNS configuration\n\nresolver #1\n  nameserver[0] : 1.1.1.1\n  nameserver[1] : 2606:4700::1111\nresolver #2\n  nameserver[0] : 1.1.1.1\n\nDNS configuration (for scoped queries)\n\nresolver #1\n  nameserver[0] : 9.9.9.9\n";
        assert_eq!(parse_dns(dns), vec!["1.1.1.1", "2606:4700::1111"]);
        let proxy = "<dictionary> {\n  HTTPEnable : 1\n  HTTPPort : 8080\n  HTTPProxy : 10.0.0.5\n  HTTPSEnable : 0\n  SOCKSEnable : 1\n}";
        assert_eq!(parse_proxy(proxy), vec!["HTTP proxy at 10.0.0.5:8080", "SOCKS proxy"]);
        assert!(parse_proxy("<dictionary> {\n  FTPPassive : 1\n}").is_empty());
        assert_eq!(hosts_entries("##\n127.0.0.1\tlocalhost\n255.255.255.255\tbroadcasthost\n::1             localhost\n10.1.1.1 bank.example # mine\n"), vec!["10.1.1.1 bank.example"]);
    }

    #[test]
    fn the_first_look_is_quiet_and_later_changes_are_noticed() {
        let store = crate::store::tests::temp();
        let mut m = Memory::default();
        let (net, notes) = judge(&store, &mut m, &look(100, session(R), Some(vec![n("192.168.1.1", R), n("192.168.1.3", "00:1b:63:00:00:01")])));
        assert!(notes.is_empty());
        assert_eq!(net.devices.len(), 2);
        assert!(net.devices[0].router);
        let mut later = look(200, session(R), Some(vec![n("192.168.1.1", R), n("192.168.1.4", "0a:00:00:00:00:02")]));
        later.dns = vec!["10.9.9.9".into()];
        let (net, notes) = judge(&store, &mut m, &later);
        let titles: Vec<&str> = notes.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, vec!["Your Mac looks up names somewhere new", "A device hiding its hardware ID joined your network"]);
        let gone = net.devices.iter().find(|d| d.hw == "00:1b:63:00:00:01").unwrap();
        assert!(!gone.here);
        assert_eq!(gone.first, 100);
        let (_, notes) = judge(&store, &mut m, &later);
        assert!(notes.is_empty());
    }

    #[test]
    fn a_known_wifi_with_a_new_router_or_weaker_lock_is_noticed() {
        let store = crate::store::tests::temp();
        let mut m = Memory::default();
        let on_wifi = |at: i64, hw: &str, security: &str| {
            let mut s = session(hw);
            s.lease = at.to_string();
            let mut l = look(at, s, None);
            l.wifi = Wifi { on: true, security: security.into(), weak: false, profile: "home".into(), familiar: None };
            l
        };
        let (net, notes) = judge(&store, &mut m, &on_wifi(100, R, "WPA3 Personal"));
        assert!(notes.is_empty());
        assert_eq!(net.wifi.familiar, None);
        let (net, notes) = judge(&store, &mut m, &on_wifi(200, R, "WPA2 Personal"));
        assert!(notes.is_empty());
        assert_eq!(net.wifi.familiar, Some(true));
        let twin = "0a:11:22:33:44:55";
        let (net, notes) = judge(&store, &mut m, &on_wifi(300, twin, "WPA2 Personal"));
        assert_eq!(notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), vec!["This Wi-Fi has a router your Mac has not met before"]);
        assert_eq!(net.wifi.familiar, Some(false));
        let (net, notes) = judge(&store, &mut m, &on_wifi(400, twin, "None"));
        assert_eq!(notes.iter().map(|n| (n.title.as_str(), n.level)).collect::<Vec<_>>(), vec![("This Wi-Fi is less protected than before", Level::High)]);
        assert_eq!(net.wifi.familiar, Some(true));
        let mut ethernet = look(500, session(R), None);
        ethernet.wifi = Wifi::default();
        assert!(judge(&store, &mut m, &ethernet).1.is_empty());
        assert_eq!(profile_from("<dictionary> {\n  CHANNEL : 36\n  ProfileID : 0a1b2c3d\n  SSID_STR : \n}"), "0a1b2c3d");
        assert_eq!((strength("WPA3 Personal"), strength("WPA2 Personal"), strength("None"), strength("")), (Some(3), Some(3), Some(0), None));
    }

    #[test]
    fn moving_to_another_network_is_quiet() {
        let store = crate::store::tests::temp();
        let mut m = Memory::default();
        judge(&store, &mut m, &look(100, session(R), Some(vec![n("192.168.1.1", R), n("192.168.1.3", "00:1b:63:00:00:01")])));
        let mut cafe = session("00:11:22:33:44:55");
        cafe.lease = "12/07/2026 20:00:00".into();
        let mut there = look(200, cafe, Some(vec![n("192.168.1.1", "00:11:22:33:44:55"), n("192.168.1.9", "00:1b:63:00:00:09")]));
        there.dns = vec!["192.168.1.1".into()];
        let (net, notes) = judge(&store, &mut m, &there);
        assert!(notes.is_empty());
        assert_eq!(net.devices.len(), 2);
    }

    #[test]
    fn without_the_helper_there_is_no_device_list_and_no_device_notices() {
        let store = crate::store::tests::temp();
        let mut m = Memory::default();
        let (net, notes) = judge(&store, &mut m, &look(100, session(R), None));
        assert!(notes.is_empty() && net.devices.is_empty() && !net.seeing);
        assert_eq!(net.router_hw.as_deref(), Some(R));
    }

    #[test]
    fn another_device_answering_as_the_router_is_high_risk() {
        let store = crate::store::tests::temp();
        let mut m = Memory::default();
        let bad = "aa:bb:cc:00:00:01";
        let (_, notes) = judge(&store, &mut m, &look(100, session(R), Some(vec![n("192.168.1.1", bad), n("192.168.1.66", bad)])));
        assert!(notes.iter().any(|n| n.level == Level::High && n.title == "Another device is answering as your router"));
        let (_, notes) = judge(&store, &mut m, &look(200, session(R), Some(vec![n("192.168.1.1", R), n("192.168.1.66", R)])));
        assert!(notes.iter().all(|n| n.level != Level::High));
    }

    #[test]
    fn a_dropped_connection_is_kept_once_it_comes_back() {
        let store = crate::store::tests::temp();
        let mut m = Memory::default();
        let mut off = look(100, session(R), None);
        off.session = None;
        let (net, _) = judge(&store, &mut m, &off);
        assert_eq!(net.offline_since, Some(100));
        off.at = 130;
        judge(&store, &mut m, &off);
        let (net, _) = judge(&store, &mut m, &look(190, session(R), None));
        assert_eq!((net.offline_since, net.outages.clone()), (None, vec![(100, 190)]));
    }

    #[test]
    fn makers_come_from_the_ieee_list() {
        assert_eq!(maker("00:00:00:00:00:01"), "Xerox");
        assert_eq!(maker("0a:00:00:00:00:01"), "");
        assert_eq!(tidy("Apple, Inc."), "Apple");
    }
}
