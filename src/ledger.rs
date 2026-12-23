use crate::apps::{AppClass, AppInfo, Resolver};
use crate::capture::{Flow, Listener, Named, PlainRequest, Signal};
use crate::classify::{self, Reach};
use crate::inspect::{self, Found, Me};
use crate::kinds::{Basis, Kind, Wire};
use crate::ports::{Reading as PortReading, Way};
use crate::relay::Report;
use crate::store::{Amount, Bucket, Finding, Send};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub const HISTORY: usize = 300;
const NAME_TTL: i64 = 120;
const KEPT_REQUESTS: usize = 300;
const SEND_EVERY: i64 = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum Names {
    Off,
    Asking,
    Starting,
    On,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    Off,
    Starting,
    On { port: u16, spki: String, trusted: bool },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Direction {
    In,
    Out,
    Both,
}

impl Direction {
    pub fn label(self) -> &'static str {
        match self {
            Direction::In => "Coming in",
            Direction::Out => "Going out",
            Direction::Both => "Both ways",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Door {
    pub link: String,
    pub direction: Direction,
    pub udp: bool,
    pub port: u16,
    pub app: String,
    pub kind: Kind,
    pub basis: Basis,
    pub wire: Wire,
    pub lan: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DoorSum {
    pub sent: i64,
    pub received: i64,
    pub opened: i64,
    pub open: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorUse {
    pub app: String,
    pub sent: u64,
    pub received: u64,
    pub open: usize,
    pub in_rate: u64,
    pub out_rate: u64,
}

#[derive(Debug, Clone)]
pub struct Port {
    pub reading: PortReading,
    last_in: Way,
    last_out: Way,
    pub total_in: Way,
    pub total_out: Way,
    pub in_rate: VecDeque<u64>,
    pub out_rate: VecDeque<u64>,
    pub in_units: u64,
    pub out_units: u64,
    pub in_apps: Vec<String>,
    pub out_apps: Vec<String>,
    pub open_in: usize,
    pub open_out: usize,
    pub seen_sent: i64,
    pub seen_received: i64,
    seen_before: Option<(i64, i64)>,
    pub since: Option<std::time::Instant>,
    pub spells: Vec<(i64, Option<i64>)>,
}

impl Port {
    fn new(reading: PortReading) -> Self {
        let (into, out) = (reading.into.unwrap_or_default(), reading.out.unwrap_or_default());
        Self {
            reading,
            last_in: into,
            last_out: out,
            total_in: Way::default(),
            total_out: Way::default(),
            in_rate: VecDeque::new(),
            out_rate: VecDeque::new(),
            in_units: 0,
            out_units: 0,
            in_apps: vec![],
            out_apps: vec![],
            open_in: 0,
            open_out: 0,
            seen_sent: 0,
            seen_received: 0,
            seen_before: None,
            since: None,
            spells: vec![],
        }
    }

    fn update(&mut self, reading: PortReading) {
        let seconds = reading.at - self.reading.at;
        let (into, out) = (reading.into.unwrap_or_default(), reading.out.unwrap_or_default());
        let step = |now: Way, last: Way| Way { bytes: now.bytes.saturating_sub(last.bytes), units: now.units.saturating_sub(last.units) };
        let (up, down) = (step(out, self.last_out), step(into, self.last_in));
        let each = |n: u64| (n as f64 / seconds.max(0.2)).round() as u64;
        self.total_in = Way { bytes: self.total_in.bytes + down.bytes, units: self.total_in.units + down.units };
        self.total_out = Way { bytes: self.total_out.bytes + up.bytes, units: self.total_out.units + up.units };
        push(&mut self.in_rate, each(down.bytes));
        push(&mut self.out_rate, each(up.bytes));
        self.in_units = each(down.units);
        self.out_units = each(up.units);
        self.last_in = into;
        self.last_out = out;
        self.reading = reading;
    }

    pub fn now_in(&self) -> u64 {
        self.in_rate.back().copied().unwrap_or(0)
    }

    pub fn now_out(&self) -> u64 {
        self.out_rate.back().copied().unwrap_or(0)
    }

    pub fn moving(&self) -> bool {
        self.now_in() + self.now_out() > 0
    }
}

#[derive(Debug, Clone)]
pub struct Going {
    pub app: String,
    pub company: String,
    pub server: String,
    pub kind: Kind,
    pub rate: u64,
}

#[derive(Debug, Clone)]
pub struct ReadRequest {
    pub at: i64,
    pub app: String,
    pub host: String,
    pub method: String,
    pub path: String,
    pub bytes: u64,
    pub whole: bool,
    pub found: Vec<Found>,
    pub preview: String,
}

#[derive(Debug, Clone)]
pub struct Live {
    pub history: VecDeque<u64>,
    pub by_app: HashMap<String, VecDeque<u64>>,
    pub going: Vec<Going>,
    pub connections: usize,
    pub names: Names,
    pub reading: Reading,
    pub read_requests: u64,
    pub trust_note: String,
    pub tunnel: Option<String>,
    pub launch_note: String,
    pub closing: Option<bool>,
    pub staged: Option<std::path::PathBuf>,
    pub fetched: u64,
    pub fetched_at: i64,
    pub fetch_note: String,
    pub own_internet_sent: u64,
    pub passed_on: u64,
    pub apps: HashMap<String, AppInfo>,
    pub agents: Vec<String>,
    pub changed: u64,
    pub ports: Vec<Port>,
    pub doors: Vec<(Door, DoorSum)>,
    pub listening: Vec<(String, Listener)>,
    pub tor: Vec<TorUse>,
    pub tor_relays: usize,
    pub tor_on: bool,
    pub helper_old: bool,
    pub wall: crate::blocks::Wall,
    pub tor_in: VecDeque<u64>,
    pub tor_out: VecDeque<u64>,
    pub app_rates: HashMap<String, VecDeque<(u64, u64)>>,
    pub open_in: VecDeque<u64>,
    pub open_out: VecDeque<u64>,
    pub notices: Vec<crate::notices::Notice>,
    pub network: crate::netwatch::Network,
    pub mac: crate::macwatch::MacState,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            history: VecDeque::new(),
            by_app: HashMap::new(),
            agents: vec![],
            going: vec![],
            connections: 0,
            names: Names::Off,
            reading: Reading::Off,
            read_requests: 0,
            trust_note: String::new(),
            tunnel: None,
            launch_note: String::new(),
            closing: None,
            staged: None,
            fetched: 0,
            fetched_at: 0,
            fetch_note: String::new(),
            own_internet_sent: 0,
            passed_on: 0,
            apps: HashMap::new(),
            changed: 0,
            ports: vec![],
            doors: vec![],
            listening: vec![],
            tor: vec![],
            tor_relays: 0,
            tor_on: false,
            helper_old: false,
            wall: Default::default(),
            tor_in: VecDeque::new(),
            tor_out: VecDeque::new(),
            app_rates: HashMap::new(),
            open_in: VecDeque::new(),
            open_out: VecDeque::new(),
            notices: vec![],
            network: Default::default(),
            mac: Default::default(),
        }
    }
}

struct Tracked {
    app: AppInfo,
    pid: i32,
    remote: Option<SocketAddr>,
    local_port: u16,
    udp: bool,
    link: String,
    direction: Direction,
    door: DoorSum,
    host: Option<String>,
    wire: Wire,
    process: String,
    burst: Amount,
    place: Placed,
    sent: u64,
    received: u64,
    recent: u64,
    counted: HashMap<i64, Amount>,
    opened: bool,
    installed: Option<(i64, Amount)>,
}

#[derive(Clone, PartialEq)]
struct Placed {
    process: String,
    company: String,
    host: String,
    likely: String,
    address: String,
    port: u16,
    udp: bool,
    kind: Kind,
    basis: Basis,
    wire: Wire,
    lan: bool,
}

fn install_key(id: i64, place: &Placed) -> (i64, String, String) {
    (id, crate::store::server_name(&place.host, &place.likely, &place.address).to_string(), place.company.clone())
}

struct Waiting {
    until: i64,
    client_port: u16,
    request: ReadRequest,
}

pub struct Ledger {
    pub live: Live,
    resolver: Resolver,
    flows: HashMap<(u8, u64), Tracked>,
    names: HashMap<(u16, SocketAddr, bool), (Option<String>, Wire, i64)>,
    reader_port: Option<u16>,
    reader_hosts: HashMap<u16, (String, i64)>,
    reader_apps: HashMap<u16, (String, i64)>,
    helper_pids: HashSet<i32>,
    helper_sent: HashMap<(u8, u64), u64>,
    own_pid: i32,
    listening: HashSet<(i32, u16)>,
    doors: HashMap<Door, DoorSum>,
    tor_ports: HashSet<u16>,
    tor_links: HashMap<(u8, u64), (String, u64, u64)>,
    tor_done: HashMap<String, (u64, u64)>,
    tor_before: HashMap<String, (u64, u64)>,
    tor_second: (u64, u64),
    second_all: HashMap<String, (u64, u64)>,
    waiting: Vec<Waiting>,
    second: u64,
    second_by_app: HashMap<String, u64>,
    pub me: Me,
    pub pending: HashMap<Bucket, Amount>,
    pub installs: HashMap<i32, i64>,
    joined: HashMap<i32, i64>,
    pub install_sends: HashMap<(i64, String, String), Amount>,
    pub pulses: HashMap<(i64, String), i64>,
    pub findings: Vec<Finding>,
    pub sends: Vec<Send>,
    pub requests: VecDeque<ReadRequest>,
    pub new_apps: Vec<AppInfo>,
    pub looked_up: Vec<(String, Vec<String>)>,
}

impl Ledger {
    pub fn new(resolver: Resolver, apps: HashMap<String, AppInfo>) -> Self {
        Self {
            live: Live { apps, ..Live::default() },
            resolver,
            flows: HashMap::new(),
            names: HashMap::new(),
            reader_port: None,
            reader_hosts: HashMap::new(),
            reader_apps: HashMap::new(),
            helper_pids: HashSet::new(),
            helper_sent: HashMap::new(),
            own_pid: std::process::id() as i32,
            listening: HashSet::new(),
            doors: HashMap::new(),
            tor_ports: HashSet::new(),
            tor_links: HashMap::new(),
            tor_done: HashMap::new(),
            tor_before: HashMap::new(),
            tor_second: (0, 0),
            second_all: HashMap::new(),
            waiting: vec![],
            second: 0,
            second_by_app: HashMap::new(),
            me: Me::default(),
            pending: HashMap::new(),
            installs: HashMap::new(),
            joined: HashMap::new(),
            install_sends: HashMap::new(),
            pulses: HashMap::new(),
            findings: vec![],
            sends: vec![],
            requests: VecDeque::new(),
            new_apps: vec![],
            looked_up: vec![],
        }
    }

    pub fn helper(&mut self, pid: i32) {
        self.helper_pids.insert(pid);
    }

    pub fn signal(&mut self, signal: Signal, now: i64) {
        match signal {
            Signal::Flow(flow) => {
                let app = self.resolver.resolve(flow.pid, flow.epid, &flow.process);
                self.flow(flow, app, now);
            }
            Signal::Listening(list) => self.hears(list),
            Signal::Ports(readings) => self.ports(readings),
            Signal::Named(named) => self.named(named, now),
            Signal::Plain(plain) => self.plain(plain, now),
            Signal::NamesOn => self.live.names = Names::On,
            Signal::NamesOff(why) => self.live.names = Names::Failed(why),
        }
    }

    pub fn report(&mut self, report: Report, now: i64) {
        match report {
            Report::Reading { port, spki } => {
                self.reader_port = Some(port);
                self.live.reading = Reading::On { port, spki, trusted: false };
            }
            Report::ReadingFailed { why } => self.live.reading = Reading::Failed(why),
            Report::Allowed { on: true, ok: true, .. } => {
                self.live.helper_old = false;
                if self.live.names != Names::On {
                    self.live.names = Names::Starting;
                }
            }
            Report::Allowed { on: false, ok: true, .. } => self.live.names = Names::Off,
            Report::Allowed { on: true, ok: false, why } => self.live.names = Names::Failed(why),
            Report::Allowed { on: false, ok: false, .. } => {}
            Report::Opened { client_port, host } => {
                self.reader_hosts.insert(client_port, (host, now));
                self.reader_hosts.retain(|_, (_, at)| now - *at < 3600);
            }
            Report::Request { client_port, host, method, path, bytes, whole, found, preview } => {
                self.live.read_requests += 1;
                self.reader_hosts.insert(client_port, (host.clone(), now));
                let request = ReadRequest { at: now, app: String::new(), host, method, path, bytes, whole, found, preview };
                self.waiting.push(Waiting { until: now + 5, client_port, request });
                self.settle(now);
            }
            Report::LookedUp { server, addresses } => self.looked_up.push((server, addresses)),
            Report::Launched { ok, why } => {
                self.live.launch_note = if ok { String::new() } else { why };
            }
            Report::Fetched { ok, why } => {
                self.live.fetched += 1;
                self.live.fetched_at = now;
                self.live.fetch_note = if ok { String::new() } else { why };
            }
            Report::Staged { ok, path } => self.live.staged = ok.then_some(path),
            Report::Updating { ok, why } => {
                self.live.launch_note = why;
                self.live.closing = Some(ok);
            }
            Report::Trusted { on, ok, why } => {
                if let (true, Reading::On { trusted, .. }) = (ok, &mut self.live.reading) {
                    *trusted = on;
                }
                self.live.trust_note = why;
            }
        }
    }

    pub fn flow(&mut self, flow: Flow, app: AppInfo, now: i64) {
        if self.helper_pids.contains(&flow.pid) {
            if !flow.loopback {
                let last = self.helper_sent.entry(flow.key).or_default();
                self.live.passed_on += flow.sent.saturating_sub(*last);
                *last = flow.sent;
                if flow.closed {
                    self.helper_sent.remove(&flow.key);
                }
            }
            return;
        }
        let local_port = flow.local.map(|a| a.port()).unwrap_or(0);
        let through_reader = flow.loopback
            && self.reader_port.is_some()
            && flow.remote.is_some_and(|r| r.ip().is_loopback() && Some(r.port()) == self.reader_port);
        if through_reader {
            self.reader_apps.insert(local_port, (app.id.clone(), now));
            self.reader_apps.retain(|_, (_, at)| now - *at < 3600);
        }
        if flow.loopback && !through_reader {
            self.flows.remove(&flow.key);
            self.into_tor(&flow, &app);
            return;
        }
        if !self.live.apps.get(&app.id).is_some_and(|a| a.name == app.name && a.path == app.path && a.agent == app.agent) {
            self.live.apps.insert(app.id.clone(), app.clone());
            self.new_apps.push(app.clone());
        }
        let (host, wire) = match (through_reader, flow.remote) {
            (true, _) => (self.reader_hosts.get(&local_port).map(|(h, _)| h.clone()), Wire::Unseen),
            (false, Some(remote)) => self
                .names
                .get(&(local_port, remote, flow.udp))
                .map(|(h, w, _)| (h.clone(), *w))
                .unwrap_or((None, Wire::Unseen)),
            (false, None) => (None, Wire::Unseen),
        };
        if through_reader && host.is_none() {
            return;
        }
        let key = flow.key;
        let process = crate::apps::pid_path(flow.pid)
            .filter(|_| !self.flows.contains_key(&key))
            .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string()))
            .filter(|f| !f.chars().next().is_some_and(|c| c.is_ascii_digit()))
            .unwrap_or_else(|| flow.process.clone());
        let known = self.flows.get(&key).map(|t| (t.remote, t.host.clone(), t.wire, t.process.clone()));
        match known {
            Some((remote, named, seen, process)) => {
                let better = host.is_some() && host != named || wire != Wire::Unseen && wire != seen;
                let moved = self.flows.get(&key).is_some_and(|t| !flow.link.is_empty() && t.link != flow.link);
                if remote != flow.remote || better || moved {
                    let host = host.or(named);
                    let wire = if wire == Wire::Unseen { seen } else { wire };
                    let direction = self.direction(flow.pid, flow.udp, local_port, flow.remote);
                    let at = Where { host: host.as_deref(), hints: self.resolver.hints(flow.pid), remote: flow.remote, local_port, udp: flow.udp, through_reader, wire, direction };
                    let place = place(&app, &process, &at);
                    self.relocate(key, place, host, flow.remote, wire, direction, &flow.link);
                }
            }
            None => {
                let running = &self.installs;
                self.joined.retain(|_, id| running.values().any(|v| v == id));
                if !self.installs.is_empty() && !self.installs.contains_key(&flow.pid) && !self.joined.contains_key(&flow.pid) {
                    let under = crate::apps::ancestors(flow.pid).into_iter().find_map(|p| self.installs.get(&p).copied());
                    if let Some(id) = under {
                        self.joined.insert(flow.pid, id);
                    }
                }
                let direction = self.direction(flow.pid, flow.udp, local_port, flow.remote);
                let at = Where { host: host.as_deref(), hints: self.resolver.hints(flow.pid), remote: flow.remote, local_port, udp: flow.udp, through_reader, wire, direction };
                let place = place(&app, &process, &at);
                self.flows.insert(
                    key,
                    Tracked {
                        app,
                        pid: flow.pid,
                        remote: flow.remote,
                        local_port,
                        udp: flow.udp,
                        link: flow.link.clone(),
                        direction,
                        door: DoorSum::default(),
                        host,
                        wire,
                        process,
                        burst: Amount::default(),
                        place,
                        sent: 0,
                        received: 0,
                        recent: 0,
                        counted: HashMap::new(),
                        opened: false,
                        installed: None,
                    },
                );
            }
        }
        self.count(key, flow.sent, flow.received, now);
        if flow.closed {
            self.emit(key, now);
            if let Some(t) = self.flows.remove(&key) {
                if !self.flows.values().any(|o| o.pid == t.pid) {
                    self.resolver.forget(t.pid);
                }
            }
        }
    }

    fn count(&mut self, key: (u8, u64), sent: u64, received: u64, now: i64) {
        let Some(t) = self.flows.get_mut(&key) else { return };
        let up = sent.saturating_sub(t.sent);
        let down = received.saturating_sub(t.received);
        t.sent = t.sent.max(sent);
        t.received = t.received.max(received);
        if up == 0 && down == 0 {
            return;
        }
        if t.place.kind == Kind::Tor && !t.place.lan {
            self.tor_second.0 += down;
            self.tor_second.1 += up;
        }
        let all = self.second_all.entry(t.app.id.clone()).or_default();
        all.0 += down;
        all.1 += up;
        let opened = i64::from(!t.opened);
        t.opened = true;
        let amount = Amount { sent: up as i64, received: down as i64, connections: opened };
        t.door.sent += up as i64;
        t.door.received += down as i64;
        t.door.opened += opened;
        let (door, step) = (Self::door(t), DoorSum { sent: up as i64, received: down as i64, opened, open: 0 });
        self.shift(door, step, 1);
        let Some(t) = self.flows.get_mut(&key) else { return };
        *t.counted.entry(now / 3600).or_default() += amount;
        *self.pending.entry(bucket(&t.app.id, &t.place, now / 3600)).or_default() += amount;
        if let Some(id) = self.installs.get(&t.pid).or_else(|| self.joined.get(&t.pid)).copied().filter(|_| !t.place.lan) {
            let all = t.counted.values().fold(Amount::default(), |mut sum, a| {
                sum += *a;
                sum
            });
            let had = t.installed.filter(|(was, _)| *was == id).map(|(_, a)| a).unwrap_or_default();
            *self.install_sends.entry(install_key(id, &t.place)).or_default() += Amount { sent: all.sent - had.sent, received: all.received - had.received, connections: all.connections - had.connections };
            t.installed = Some((id, all));
        }
        if t.place.lan || t.place.kind == Kind::Vpn || up == 0 {
            return;
        }
        t.recent += up;
        t.burst += amount;
        if t.app.id == "si.prlabs.trmbl" || t.pid == self.own_pid {
            self.live.own_internet_sent += up;
        }
        self.second += up;
        *self.second_by_app.entry(t.app.id.clone()).or_default() += up;
        *self.pulses.entry((now / 60, t.app.id.clone())).or_default() += up as i64;
    }

    fn direction(&self, pid: i32, udp: bool, local_port: u16, remote: Option<SocketAddr>) -> Direction {
        match remote {
            None => Direction::Both,
            Some(_) if !udp && (self.listening.contains(&(pid, local_port)) || self.listening.contains(&(1, local_port))) => Direction::In,
            Some(_) => Direction::Out,
        }
    }

    fn into_tor(&mut self, flow: &Flow, app: &AppInfo) {
        let to_tor = flow.remote.is_some_and(|r| self.tor_ports.contains(&r.port())) && !crate::tor::program(&flow.process);
        if !to_tor {
            return;
        }
        self.meet(app);
        if flow.closed {
            self.tor_links.remove(&flow.key);
            let done = self.tor_done.entry(app.id.clone()).or_default();
            done.0 += flow.sent;
            done.1 += flow.received;
            return;
        }
        self.tor_links.insert(flow.key, (app.id.clone(), flow.sent, flow.received));
    }

    fn tor_now(&mut self) {
        let mut uses: HashMap<String, TorUse> = HashMap::new();
        for (app, (sent, received)) in &self.tor_done {
            uses.insert(app.clone(), TorUse { app: app.clone(), sent: *sent, received: *received, open: 0, in_rate: 0, out_rate: 0 });
        }
        for (app, sent, received) in self.tor_links.values() {
            let u = uses.entry(app.clone()).or_insert_with(|| TorUse { app: app.clone(), sent: 0, received: 0, open: 0, in_rate: 0, out_rate: 0 });
            u.sent += sent;
            u.received += received;
            u.open += 1;
        }
        for u in uses.values_mut() {
            let before = self.tor_before.insert(u.app.clone(), (u.sent, u.received)).unwrap_or((u.sent, u.received));
            u.out_rate = u.sent.saturating_sub(before.0);
            u.in_rate = u.received.saturating_sub(before.1);
        }
        self.live.tor = uses.into_values().collect();
        self.live.tor.sort_by(|a, b| (b.sent + b.received).cmp(&(a.sent + a.received)).then(a.app.cmp(&b.app)));
        let relays: HashSet<IpAddr> =
            self.flows.values().filter(|t| t.place.kind == Kind::Tor && !t.place.lan).filter_map(|t| t.remote.map(|r| r.ip())).collect();
        self.live.tor_relays = relays.len();
        self.live.tor_on = !self.tor_ports.is_empty() || !relays.is_empty();
        let (into, out) = std::mem::take(&mut self.tor_second);
        push(&mut self.live.tor_in, into);
        push(&mut self.live.tor_out, out);
        if !self.live.tor_on {
            self.live.tor.clear();
            self.live.tor_in.clear();
            self.live.tor_out.clear();
            self.tor_links.clear();
            self.tor_done.clear();
            self.tor_before.clear();
        }
    }

    fn hears(&mut self, list: Vec<Listener>) {
        self.tor_ports = list.iter().filter(|l| !l.udp && crate::tor::program(&l.process)).map(|l| l.port).collect();
        self.listening = list.iter().filter(|l| !l.udp).map(|l| (l.pid, l.port)).collect();
        let mut named: Vec<(String, Listener)> = vec![];
        for l in list {
            let app = self.resolver.resolve(l.pid, 0, &l.process);
            if self.helper_pids.contains(&l.pid) || l.pid == self.own_pid {
                continue;
            }
            self.meet(&app);
            if !named.iter().any(|(id, o)| *id == app.id && o.port == l.port && o.udp == l.udp && o.only_here == l.only_here) {
                named.push((app.id, l));
            }
        }
        named.sort_by(|a, b| (a.1.only_here, a.1.port, a.1.udp, &a.0).cmp(&(b.1.only_here, b.1.port, b.1.udp, &b.0)));
        self.live.listening = named;
        let turned: Vec<((u8, u64), Direction)> = self
            .flows
            .iter()
            .map(|(k, t)| (*k, t.direction, self.direction(t.pid, t.udp, t.local_port, t.remote)))
            .filter(|(_, was, is)| was != is)
            .map(|(k, _, is)| (k, is))
            .collect();
        for (key, direction) in turned {
            let Some(t) = self.flows.get(&key) else { continue };
            let at = Where {
                host: t.host.as_deref(),
                hints: self.resolver.hints(t.pid),
                remote: t.remote,
                local_port: t.local_port,
                udp: t.udp,
                through_reader: false,
                wire: t.wire,
                direction,
            };
            let next = place(&t.app, &t.process, &at);
            let (host, remote, wire, link) = (t.host.clone(), t.remote, t.wire, t.link.clone());
            self.relocate(key, next, host, remote, wire, direction, &link);
        }
    }

    fn meet(&mut self, app: &AppInfo) {
        if !self.live.apps.get(&app.id).is_some_and(|a| a.name == app.name && a.path == app.path && a.agent == app.agent) {
            self.live.apps.insert(app.id.clone(), app.clone());
            self.new_apps.push(app.clone());
        }
    }

    pub fn ports(&mut self, readings: Vec<PortReading>) {
        let mut held: HashMap<String, Port> = std::mem::take(&mut self.live.ports).into_iter().map(|p| (p.reading.id.clone(), p)).collect();
        let mut next = vec![];
        for reading in readings {
            let mut apps = |pids: &[i32]| -> Vec<String> {
                let mut out: Vec<String> = vec![];
                for pid in pids {
                    let app = self.resolver.resolve(*pid, 0, "");
                    self.meet(&app);
                    if !out.contains(&app.id) {
                        out.push(app.id);
                    }
                }
                out
            };
            let (in_apps, out_apps) = (apps(&reading.in_users), apps(&reading.out_users));
            let mut port = match held.remove(&reading.id) {
                Some(mut p) => {
                    p.update(reading);
                    p
                }
                None => Port::new(reading),
            };
            let now = chrono_free_now();
            match (port.reading.on, port.since) {
                (true, None) => {
                    port.since = Some(std::time::Instant::now());
                    port.spells.push((now, None));
                }
                (false, Some(_)) => {
                    port.since = None;
                    if let Some(last) = port.spells.last_mut() {
                        last.1 = Some(now);
                    }
                }
                _ => {}
            }
            port.spells.retain(|(_, end)| end.is_none_or(|e| now - e < 86_400));
            port.in_apps = in_apps;
            port.out_apps = out_apps;
            next.push(port);
        }
        self.live.ports = next;
    }

    fn door(t: &Tracked) -> Option<Door> {
        if t.link.starts_with("lo") {
            return None;
        }
        let port = match (t.direction, t.remote) {
            (Direction::Out, Some(remote)) => remote.port(),
            _ => t.local_port,
        };
        Some(Door {
            link: t.link.clone(),
            direction: t.direction,
            udp: t.udp,
            port,
            app: t.app.id.clone(),
            kind: t.place.kind,
            basis: t.place.basis,
            wire: t.place.wire,
            lan: t.place.lan,
        })
    }

    fn shift(&mut self, door: Option<Door>, sum: DoorSum, sign: i64) {
        let Some(door) = door else { return };
        let e = self.doors.entry(door.clone()).or_default();
        e.sent += sign * sum.sent;
        e.received += sign * sum.received;
        e.opened += sign * sum.opened;
        if e.sent == 0 && e.received == 0 && e.opened == 0 {
            self.doors.remove(&door);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn relocate(&mut self, key: (u8, u64), next: Placed, host: Option<String>, remote: Option<SocketAddr>, wire: Wire, direction: Direction, link: &str) {
        let Some(t) = self.flows.get_mut(&key) else { return };
        let (old_door, sum) = (Self::door(t), t.door);
        t.host = host;
        t.remote = remote;
        t.wire = wire;
        t.direction = direction;
        if !link.is_empty() {
            t.link = link.to_string();
        }
        let same = t.place == next;
        let before = t.place.clone();
        t.place = next.clone();
        let new_door = Self::door(t);
        t.place = before;
        if old_door != new_door {
            self.shift(old_door, sum, -1);
            self.shift(new_door, sum, 1);
        }
        let Some(t) = self.flows.get_mut(&key) else { return };
        if same {
            return;
        }
        let old = std::mem::replace(&mut t.place, next);
        for (hour, a) in &t.counted {
            let back = Amount { sent: -a.sent, received: -a.received, connections: -a.connections };
            *self.pending.entry(bucket(&t.app.id, &old, *hour)).or_default() += back;
            *self.pending.entry(bucket(&t.app.id, &t.place, *hour)).or_default() += *a;
        }
        if let Some((id, a)) = t.installed {
            *self.install_sends.entry(install_key(id, &old)).or_default() += Amount { sent: -a.sent, received: -a.received, connections: -a.connections };
            *self.install_sends.entry(install_key(id, &t.place)).or_default() += a;
        }
    }

    fn emit(&mut self, key: (u8, u64), now: i64) {
        let Some(t) = self.flows.get_mut(&key) else { return };
        let burst = std::mem::take(&mut t.burst);
        if burst.sent == 0 {
            return;
        }
        let p = &t.place;
        self.sends.push(Send {
            at: now,
            app: t.app.id.clone(),
            process: p.process.clone(),
            company: p.company.clone(),
            host: p.host.clone(),
            likely: p.likely.clone(),
            address: p.address.clone(),
            port: p.port,
            udp: p.udp,
            kind: p.kind,
            basis: p.basis,
            wire: p.wire,
            sent: burst.sent,
            received: burst.received,
        });
    }

    fn named(&mut self, n: Named, now: i64) {
        self.names.insert((n.local_port, n.remote, n.udp), (n.host.clone(), n.wire, now));
        let hit: Vec<(u8, u64)> = self
            .flows
            .iter()
            .filter(|(_, t)| t.local_port == n.local_port && t.remote == Some(n.remote) && t.udp == n.udp)
            .map(|(k, _)| *k)
            .collect();
        for key in hit {
            let Some(t) = self.flows.get(&key) else { continue };
            let host = n.host.clone().or_else(|| t.host.clone());
            let at = Where {
                host: host.as_deref(),
                hints: self.resolver.hints(t.pid),
                remote: t.remote,
                local_port: t.local_port,
                udp: t.udp,
                through_reader: false,
                wire: n.wire,
                direction: t.direction,
            };
            let next = place(&t.app, &t.process, &at);
            let (remote, direction, link) = (t.remote, t.direction, t.link.clone());
            self.relocate(key, next, host, remote, n.wire, direction, &link);
        }
    }

    fn plain(&mut self, p: PlainRequest, now: i64) {
        let Some(t) = self.flows.values().find(|t| t.local_port == p.local_port && t.remote == Some(p.remote)) else { return };
        let Some(read) = inspect::read_plain(&p.bytes, &self.me) else { return };
        let app = t.app.id.clone();
        let host = t.host.clone().unwrap_or_else(|| p.remote.ip().to_string());
        let company = t.place.company.clone();
        let request = ReadRequest {
            at: now,
            app: app.clone(),
            host: host.clone(),
            method: read.method,
            path: read.path,
            bytes: p.bytes.len() as u64,
            whole: true,
            found: read.found.clone(),
            preview: read.preview,
        };
        self.keep(request);
        self.record(&app, &host, &company, read.found, false, now);
    }

    fn keep(&mut self, request: ReadRequest) {
        self.requests.push_front(request);
        self.requests.truncate(KEPT_REQUESTS);
    }

    fn settle(&mut self, now: i64) {
        for mut w in std::mem::take(&mut self.waiting) {
            let app = self.reader_apps.get(&w.client_port).map(|(a, _)| a.clone());
            if app.is_none() && now < w.until {
                self.waiting.push(w);
                continue;
            }
            w.request.app = app.unwrap_or_default();
            let host = w.request.host.clone();
            let company = classify::service_of(&host).map(|(c, _)| c.to_string()).unwrap_or_else(|| classify::site_of(&host));
            self.record(&w.request.app.clone(), &host, &company, w.request.found.clone(), true, now);
            self.keep(w.request);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record(&mut self, app: &str, host: &str, company: &str, found: Vec<Found>, encrypted: bool, now: i64) {
        for f in found {
            self.findings.push(Finding {
                at: now,
                app: app.to_string(),
                host: host.to_string(),
                company: company.to_string(),
                what: f.what.id(),
                place: f.place,
                yours: f.yours,
                encrypted,
                times: 1,
            });
        }
    }

    pub fn tick(&mut self, now: i64) {
        self.settle(now);
        push(&mut self.live.history, self.second);
        self.second = 0;
        let mut seen = std::mem::take(&mut self.second_by_app);
        for (app, line) in self.live.by_app.iter_mut() {
            push(line, seen.remove(app).unwrap_or(0));
        }
        for (app, bytes) in seen {
            let mut line = VecDeque::from(vec![0; self.live.history.len().saturating_sub(1)]);
            push(&mut line, bytes);
            self.live.by_app.insert(app, line);
        }
        let mut all = std::mem::take(&mut self.second_all);
        for (app, line) in self.live.app_rates.iter_mut() {
            line.push_back(all.remove(app).unwrap_or_default());
            while line.len() > 10 {
                line.pop_front();
            }
        }
        for (app, now) in all {
            self.live.app_rates.insert(app, VecDeque::from(vec![now]));
        }
        self.live.app_rates.retain(|_, line| line.iter().any(|(i, o)| i + o > 0));
        self.live.by_app.retain(|_, line| line.iter().any(|v| *v > 0));
        if now % SEND_EVERY == 0 {
            let keys: Vec<(u8, u64)> = self.flows.iter().filter(|(_, t)| t.burst.sent > 0).map(|(k, _)| *k).collect();
            for key in keys {
                self.emit(key, now);
            }
        }
        let mut going: HashMap<(String, String, Kind), Going> = HashMap::new();
        for t in self.flows.values_mut() {
            let rate = std::mem::take(&mut t.recent);
            if t.place.lan || t.place.kind == Kind::Vpn || rate == 0 {
                continue;
            }
            let server = crate::store::server_name(&t.place.host, &t.place.likely, &t.place.address).to_string();
            let g = going.entry((t.app.id.clone(), server.clone(), t.place.kind)).or_insert_with(|| Going {
                app: t.app.id.clone(),
                company: t.place.company.clone(),
                server,
                kind: t.place.kind,
                rate: 0,
            });
            g.rate += rate;
        }
        self.live.going = going.into_values().collect();
        self.live.going.sort_by_key(|g| std::cmp::Reverse(g.rate));
        self.live.connections = self.flows.values().filter(|t| !t.place.lan && t.remote.is_some()).count();
        if now % 30 == 0 {
            self.names.retain(|_, (_, _, at)| now - *at < NAME_TTL);
        }
        self.survey();
        self.tor_now();
        self.live.changed += 1;
    }
}

impl Ledger {
    fn survey(&mut self) {
        let mut open: HashMap<Door, usize> = HashMap::new();
        let (mut into, mut out) = (0, 0);
        let mut per_link: HashMap<String, (usize, usize)> = HashMap::new();
        for t in self.flows.values().filter(|t| t.remote.is_some()) {
            let Some(door) = Self::door(t) else { continue };
            let link = per_link.entry(t.link.clone()).or_default();
            match t.direction {
                Direction::In => {
                    into += 1;
                    link.0 += 1;
                }
                _ => {
                    out += 1;
                    link.1 += 1;
                }
            }
            *open.entry(door).or_default() += 1;
        }
        push(&mut self.live.open_in, into);
        push(&mut self.live.open_out, out);
        let mut doors: Vec<(Door, DoorSum)> = self
            .doors
            .iter()
            .map(|(d, s)| (d.clone(), DoorSum { open: open.remove(d).unwrap_or(0), ..*s }))
            .collect();
        doors.extend(open.into_iter().map(|(d, n)| (d, DoorSum { open: n, ..Default::default() })));
        doors.sort_by(|a, b| (b.1.sent + b.1.received).cmp(&(a.1.sent + a.1.received)).then(a.0.port.cmp(&b.0.port)).then(a.0.app.cmp(&b.0.app)));
        for port in &mut self.live.ports {
            let Some(name) = port.reading.id.strip_prefix("link:") else { continue };
            (port.open_in, port.open_out) = per_link.get(name).copied().unwrap_or_default();
            let (sent, received) = doors.iter().filter(|(d, _)| d.link == name).fold((0, 0), |(s, r), (_, sum)| (s + sum.sent, r + sum.received));
            let before = *port.seen_before.get_or_insert((sent, received));
            (port.seen_sent, port.seen_received) = (sent - before.0, received - before.1);
        }
        self.live.doors = doors;
    }
}

fn chrono_free_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn push(line: &mut VecDeque<u64>, value: u64) {
    line.push_back(value);
    while line.len() > HISTORY {
        line.pop_front();
    }
}

fn bucket(app: &str, p: &Placed, hour: i64) -> Bucket {
    Bucket {
        hour,
        app: app.to_string(),
        process: p.process.clone(),
        company: p.company.clone(),
        host: p.host.clone(),
        likely: p.likely.clone(),
        address: p.address.clone(),
        port: p.port,
        udp: p.udp,
        kind: p.kind,
        basis: p.basis,
        wire: p.wire,
        lan: p.lan,
    }
}

struct Where<'a> {
    host: Option<&'a str>,
    hints: &'a [String],
    remote: Option<SocketAddr>,
    local_port: u16,
    udp: bool,
    through_reader: bool,
    wire: Wire,
    direction: Direction,
}

fn place(app: &AppInfo, process: &str, at: &Where) -> Placed {
    let base = Placed {
        process: process.to_string(),
        company: String::new(),
        host: at.host.unwrap_or_default().to_string(),
        likely: String::new(),
        address: String::new(),
        port: 0,
        udp: at.udp,
        kind: Kind::Encrypted,
        basis: Basis::App,
        wire: at.wire,
        lan: false,
    };
    if at.through_reader {
        let verdict = classify::classify(app, at.host, &[], IpAddr::V4(Ipv4Addr::UNSPECIFIED), 443, false);
        let name = at.host.unwrap_or_default();
        let lan = name == "localhost"
            || name.ends_with(".local")
            || name.parse::<IpAddr>().is_ok_and(|ip| classify::reach_of(ip) != Reach::Internet);
        return Placed {
            company: if lan { "Your local network".into() } else { verdict.company },
            port: 443,
            kind: verdict.kind,
            basis: verdict.basis,
            lan,
            ..base
        };
    }
    if at.direction == Direction::In {
        return incoming(app, process, at, base);
    }
    let Some(remote) = at.remote else {
        let local_only = [5353, 1900, 137, 138, 67, 68, 546].contains(&at.local_port) || app.class == AppClass::System;
        return Placed {
            company: if local_only { "Your local network".into() } else { "Many addresses at once".into() },
            kind: classify::app_kind(app).unwrap_or(Kind::Encrypted),
            lan: local_only,
            ..base
        };
    };
    let ip = remote.ip();
    let lan = classify::reach_of(ip) != Reach::Internet;
    if !lan && crate::tor::program(process) {
        let owner = crate::owners::owner_of(ip).map(str::to_string).unwrap_or_else(|| ip.to_string());
        return Placed { company: owner, address: ip.to_string(), port: remote.port(), host: String::new(), kind: Kind::Tor, basis: Basis::Program, ..base };
    }
    let verdict = classify::classify(app, at.host, at.hints, ip, remote.port(), at.udp);
    let seen = at.wire.kind().filter(|_| !matches!(verdict.basis, Basis::Name));
    Placed {
        company: if lan { "Your local network".into() } else { verdict.company },
        likely: verdict.likely,
        address: ip.to_string(),
        port: remote.port(),
        kind: seen.unwrap_or(if at.wire == Wire::Plain && verdict.kind == Kind::Encrypted { Kind::Open } else { verdict.kind }),
        basis: if seen.is_some() { Basis::Seen } else { verdict.basis },
        lan,
        ..base
    }
}

fn incoming(app: &AppInfo, process: &str, at: &Where, base: Placed) -> Placed {
    let ip = at.remote.map(|r| r.ip()).unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let lan = classify::reach_of(ip) != Reach::Internet;
    let serves = match process {
        "sshd" | "sshd-session" | "sshd-auth" | "screensharingd" | "ARDAgent" => Some(Kind::Remote),
        "smbd" => Some(Kind::Sync),
        "ControlCenter" | "AirPlayXPCHelper" => Some(Kind::Media),
        _ => None,
    };
    let (kind, basis) = match (at.wire.kind(), serves.or_else(|| classify::app_kind(app)), at.wire) {
        (Some(kind), _, _) => (kind, Basis::Seen),
        (_, Some(kind), _) => (kind, Basis::App),
        (_, _, Wire::Plain) => (Kind::Open, Basis::Seen),
        _ => (Kind::Encrypted, Basis::Address),
    };
    Placed {
        company: if lan { "Your local network".into() } else { crate::owners::owner_of(ip).map(str::to_string).unwrap_or_else(|| ip.to_string()) },
        address: ip.to_string(),
        port: at.local_port,
        kind,
        basis,
        lan,
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> AppInfo {
        AppInfo { id: name.into(), name: name.into(), class: AppClass::App, path: name.into(), bundle_id: Some(name.into()), via: None, signer: crate::apps::Signer::NotChecked, agent: None }
    }

    fn flow(key: u64, remote: &str, sent: u64) -> Flow {
        Flow {
            key: (0, key),
            pid: 4242,
            epid: 0,
            process: "x".into(),
            udp: false,
            local: Some("10.0.0.2:50000".parse().unwrap()),
            remote: Some(remote.parse().unwrap()),
            loopback: remote.starts_with("127."),
            link: "en0".into(),
            sent,
            received: 0,
            closed: false,
        }
    }

    fn ledger() -> Ledger {
        Ledger::new(Resolver::new(std::env::temp_dir()), HashMap::new())
    }

    fn totals(l: &Ledger) -> Vec<(String, Kind, Basis, bool, i64)> {
        let mut v: Vec<_> = l
            .pending
            .iter()
            .filter(|(_, a)| a.sent != 0)
            .map(|(b, a)| (b.company.clone(), b.kind, b.basis, b.lan, a.sent))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    #[test]
    fn counts_only_what_is_new_and_names_the_owner() {
        let mut l = ledger();
        l.flow(flow(1, "160.79.104.10:443", 100), app("com.example.thing"), 0);
        l.flow(flow(1, "160.79.104.10:443", 250), app("com.example.thing"), 1);
        l.flow(flow(1, "160.79.104.10:443", 250), app("com.example.thing"), 2);
        assert_eq!(totals(&l), vec![("Anthropic".into(), Kind::Encrypted, Basis::Address, false, 250)]);
    }

    #[test]
    fn a_late_server_name_moves_everything_already_counted() {
        let mut l = ledger();
        l.flow(flow(1, "142.250.1.1:443", 900), app("com.google.chrome"), 0);
        assert_eq!(totals(&l)[0].1, Kind::Browser);
        let named = Named { local_port: 50000, remote: "142.250.1.1:443".parse().unwrap(), udp: false, host: Some("www.google-analytics.com".into()), wire: Wire::Tls };
        l.signal(Signal::Named(named), 0);
        assert_eq!(totals(&l), vec![("Google".into(), Kind::Analytics, Basis::Name, false, 900)]);
    }

    #[test]
    fn keeps_local_traffic_out_of_the_outside_total() {
        let mut l = ledger();
        l.flow(flow(1, "127.0.0.1:5432", 5000), app("a"), 0);
        l.flow(flow(2, "192.168.1.5:445", 700), app("a"), 0);
        l.tick(0);
        assert_eq!(totals(&l).len(), 1);
        assert!(totals(&l)[0].3);
        assert_eq!(l.live.history.back(), Some(&0));
    }

    #[test]
    fn traffic_through_the_reader_belongs_to_the_app_that_sent_it() {
        let mut l = ledger();
        l.helper(99);
        l.report(Report::Reading { port: 7000, spki: String::new() }, 0);
        l.flow(flow(1, "127.0.0.1:7000", 400), app("curl"), 0);
        assert!(totals(&l).is_empty());
        let found = vec![Found { what: inspect::What::Email, place: "user.email".into(), yours: true }];
        l.report(
            Report::Request { client_port: 50000, host: "api.mixpanel.com".into(), method: "POST".into(), path: "/track".into(), bytes: 9, whole: true, found, preview: "hi".into() },
            1,
        );
        l.flow(flow(1, "127.0.0.1:7000", 450), app("curl"), 1);
        assert_eq!(totals(&l), vec![("Mixpanel".into(), Kind::Analytics, Basis::Name, false, 450)]);
        assert_eq!((l.findings[0].app.as_str(), l.findings[0].company.as_str(), l.findings[0].yours), ("curl", "Mixpanel", true));
        let mut own = flow(2, "8.8.8.8:443", 10);
        own.pid = 99;
        l.flow(own, app("trmbl"), 1);
        assert_eq!(totals(&l).len(), 1);
        assert_eq!(l.live.passed_on, 10);
        assert_eq!((l.requests[0].app.as_str(), l.requests[0].path.as_str()), ("curl", "/track"));
    }

    #[test]
    fn every_send_is_kept_with_its_server_and_how_it_was_protected() {
        let mut l = ledger();
        let named = Named { local_port: 50000, remote: "8.8.8.8:80".parse().unwrap(), udp: false, host: Some("plain.sample.test".into()), wire: Wire::Plain };
        l.signal(Signal::Named(named), 0);
        l.flow(flow(1, "8.8.8.8:80", 70), app("a"), 1);
        l.tick(5);
        l.flow(flow(1, "8.8.8.8:80", 100), app("a"), 6);
        let mut end = flow(1, "8.8.8.8:80", 120);
        end.closed = true;
        l.flow(end, app("a"), 7);
        let got: Vec<_> = l.sends.iter().map(|s| (s.server().to_string(), s.address.as_str(), s.port, s.wire, s.sent)).collect();
        assert_eq!(got, vec![
            ("plain.sample.test".to_string(), "8.8.8.8", 80, Wire::Plain, 70),
            ("plain.sample.test".to_string(), "8.8.8.8", 80, Wire::Plain, 50),
        ]);
    }

    fn doors(l: &Ledger) -> Vec<(Direction, u16, Kind, Basis, i64, i64, usize)> {
        l.live.doors.iter().map(|(d, s)| (d.direction, d.port, d.kind, d.basis, s.sent, s.received, s.open)).collect()
    }

    #[test]
    fn a_connection_to_a_waiting_port_is_coming_in_and_counted_once() {
        let mut l = ledger();
        let mut f = flow(1, "192.168.1.9:61000", 400);
        f.local = Some("10.0.0.2:22".parse().unwrap());
        f.process = "sshd".into();
        f.received = 90;
        l.flow(f.clone(), app("/usr/sbin/sshd"), 0);
        l.tick(0);
        assert_eq!(doors(&l), vec![(Direction::Out, 61000, Kind::Encrypted, Basis::Address, 400, 90, 1)]);
        l.signal(Signal::Listening(vec![Listener { pid: 1, process: "launchd".into(), udp: false, port: 22, only_here: false }]), 1);
        f.sent = 500;
        l.flow(f.clone(), app("/usr/sbin/sshd"), 1);
        l.tick(1);
        assert_eq!(doors(&l), vec![(Direction::In, 22, Kind::Remote, Basis::App, 500, 90, 1)]);
        let seen = Named { local_port: 22, remote: "192.168.1.9:61000".parse().unwrap(), udp: false, host: None, wire: Wire::Ssh };
        l.signal(Signal::Named(seen), 2);
        f.closed = true;
        l.flow(f, app("/usr/sbin/sshd"), 2);
        l.tick(2);
        assert_eq!(doors(&l), vec![(Direction::In, 22, Kind::Remote, Basis::Seen, 500, 90, 0)]);
        assert_eq!((l.live.open_in.back(), l.live.open_out.back()), (Some(&0), Some(&0)));
        assert_eq!(l.live.open_in.iter().copied().collect::<Vec<_>>(), vec![0, 1, 0]);
    }

    #[test]
    fn tor_is_named_with_the_app_behind_it_and_never_the_sites() {
        let mut l = ledger();
        let mut relay = flow(1, "203.0.113.134:443", 900);
        relay.process = "tor".into();
        l.flow(relay.clone(), app("org.torproject.torbrowser"), 0);
        let named = Named { local_port: 50000, remote: "203.0.113.134:443".parse().unwrap(), udp: false, host: Some("www.k3v9x2q7.test".into()), wire: Wire::Tls };
        l.signal(Signal::Named(named), 0);
        l.tick(0);
        assert_eq!(l.live.tor_relays, 1);
        assert!(l.pending.iter().filter(|(_, a)| a.sent > 0).all(|(b, _)| b.kind == Kind::Tor && b.host.is_empty() && b.basis == Basis::Program));
        l.signal(Signal::Listening(vec![Listener { pid: 77, process: "tor".into(), udp: false, port: 9150, only_here: true }]), 1);
        let mut inside = flow(2, "127.0.0.1:9150", 300);
        inside.process = "firefox".into();
        inside.received = 5000;
        l.flow(inside.clone(), app("org.torproject.torbrowser"), 1);
        l.flow(flow(3, "127.0.0.1:5432", 44), app("other"), 1);
        l.tick(1);
        assert_eq!(l.live.tor, vec![TorUse { app: "org.torproject.torbrowser".into(), sent: 300, received: 5000, open: 1, in_rate: 0, out_rate: 0 }]);
        assert!(l.live.tor_on && l.live.tor_out.contains(&900));
        inside.received = 5600;
        l.flow(inside.clone(), app("org.torproject.torbrowser"), 1);
        l.tick(2);
        assert_eq!((l.live.tor[0].in_rate, l.live.tor[0].out_rate), (600, 0));
        inside.closed = true;
        l.flow(inside, app("org.torproject.torbrowser"), 2);
        l.tick(2);
        assert_eq!(l.live.tor, vec![TorUse { app: "org.torproject.torbrowser".into(), sent: 300, received: 5600, open: 0, in_rate: 0, out_rate: 0 }]);
        relay.closed = true;
        l.flow(relay, app("org.torproject.torbrowser"), 3);
        l.tick(3);
        assert_eq!(l.live.tor_relays, 0);
        assert!(l.live.tor_on);
        l.signal(Signal::Listening(vec![]), 4);
        l.tick(4);
        assert!(!l.live.tor_on && l.live.tor.is_empty());
    }

    #[test]
    fn each_port_adds_up_to_what_its_connections_moved() {
        let mut l = ledger();
        let reading = |at: f64, into: u64, out: u64| PortReading {
            id: "link:en0".into(),
            name: "Wi-Fi".into(),
            detail: "en0".into(),
            group: crate::ports::Group::Network,
            on: true,
            unit: Some(crate::ports::Unit::Packets),
            into: Some(Way { bytes: into, units: into / 10 }),
            out: Some(Way { bytes: out, units: out / 10 }),
            in_users: vec![],
            out_users: vec![],
            at,
        };
        l.ports(vec![reading(10.0, 1000, 5000)]);
        l.flow(flow(2, "8.8.4.4:443", 90), app("b"), 0);
        l.tick(0);
        l.flow(flow(1, "8.8.8.8:443", 700), app("a"), 0);
        l.ports(vec![reading(12.0, 3000, 5800)]);
        l.tick(0);
        let p = &l.live.ports[0];
        assert_eq!((p.now_in(), p.now_out(), p.out_units), (1000, 400, 40));
        assert_eq!((p.total_in.bytes, p.total_out.bytes, p.seen_sent), (2000, 800, 700));
        assert_eq!((p.open_in, p.open_out), (0, 2));
        l.ports(vec![reading(13.0, 0, 0)]);
        assert_eq!(l.live.ports[0].total_out.bytes, 800);
    }

    #[test]
    fn rates_follow_each_second() {
        let mut l = ledger();
        l.flow(flow(1, "1.1.1.1:443", 100), app("a"), 0);
        l.tick(0);
        l.tick(1);
        assert_eq!(l.live.history, VecDeque::from(vec![100, 0]));
        assert_eq!(l.live.by_app["a"], VecDeque::from(vec![100, 0]));
        assert_eq!(l.live.app_rates["a"], VecDeque::from(vec![(0, 100), (0, 0)]));
        assert!(l.live.going.is_empty());
    }
}
