use crate::apps::Resolver;
use crate::capture::{self, packets, Signal};
use crate::ledger::{Ledger, Live, Names, ReadRequest, Reading};
use crate::relay::{Command, Report};
use crate::store::{data_dir, Store};
use anyhow::Result;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SEAL: &str = r#"(version 1)
(allow default)
(deny network-outbound (remote ip "*:*"))
(deny network-outbound (literal "/private/var/run/mDNSResponder"))
(deny network-inbound (local ip "*:*"))
"#;

pub struct Helper {
    child: Child,
    stdin: ChildStdin,
}

impl Helper {
    pub fn spawn() -> Result<(Self, flume::Receiver<Report>)> {
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .arg("--relay")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let (out, reports) = flume::unbounded();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(report) = serde_json::from_str(&line) {
                    if out.send(report).is_err() {
                        return;
                    }
                }
            }
        });
        Ok((Self { child, stdin }, reports))
    }

    fn send(&mut self, command: &Command) {
        if let Ok(line) = serde_json::to_string(command) {
            let _ = writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush());
        }
    }
}

extern "C" {
    fn oh_claim_app() -> std::os::raw::c_int;
    fn oh_seal(profile: *const std::os::raw::c_char) -> std::os::raw::c_int;
    fn oh_alert(title: *const std::os::raw::c_char, text: *const std::os::raw::c_char);
}

pub fn claim_app() -> bool {
    unsafe { oh_claim_app() != 0 }
}

pub fn seal() -> bool {
    let profile = std::ffi::CString::new(SEAL).expect("profile");
    unsafe { oh_seal(profile.as_ptr()) == 0 }
}

pub fn sealed_for_real() -> bool {
    use std::net::{SocketAddr, TcpStream};
    let target: SocketAddr = "192.0.2.1:9".parse().expect("address");
    match TcpStream::connect_timeout(&target, Duration::from_millis(50)) {
        Err(e) => e.raw_os_error() == Some(libc::EPERM),
        Ok(_) => false,
    }
}

pub fn alert(title: &str, text: &str) {
    if let (Ok(title), Ok(text)) = (std::ffi::CString::new(title), std::ffi::CString::new(text)) {
        unsafe { oh_alert(title.as_ptr(), text.as_ptr()) };
    }
}

pub struct Engine {
    pub dir: PathBuf,
    pub store: Mutex<Store>,
    pub sealed: bool,
    live: Mutex<Live>,
    ledger: Mutex<Ledger>,
    helper: Mutex<Option<Helper>>,
    signals: flume::Sender<Signal>,
    session: Mutex<Option<packets::Session>>,
    version: std::sync::atomic::AtomicU64,
    restarting: std::sync::atomic::AtomicBool,
    outbox: Mutex<Vec<crate::notices::Notice>>,
}

impl Engine {
    pub fn start(helper: Helper, reports: flume::Receiver<Report>, sealed: bool) -> Result<Arc<Self>> {
        let dir = data_dir();
        let _ = std::fs::remove_file(dir.join("license"));
        #[allow(unused_mut)]
        let mut store = Store::open(&dir)?;
        #[cfg(debug_assertions)]
        let demo = crate::demo::on();
        #[cfg(not(debug_assertions))]
        let demo = false;
        #[cfg(debug_assertions)]
        if demo {
            crate::demo::seed(&mut store, &dir.join("icons"), now())?;
        }
        let days: i64 = store.note("keep_days").unwrap_or(30);
        store.prune(now() - days * 86400)?;
        let mut ledger = Ledger::new(Resolver::new(dir.join("icons")), store.apps()?);
        ledger.live.notices = store.notices()?;
        crate::notices::order(&mut ledger.live.notices);
        ledger.helper(helper.child.id() as i32);
        #[cfg(debug_assertions)]
        if demo {
            crate::demo::requests(&mut ledger, now());
        }
        let (signals, receiver) = flume::unbounded();
        let engine = Arc::new(Self {
            dir,
            store: Mutex::new(store),
            sealed,
            live: Mutex::new(ledger.live.clone()),
            ledger: Mutex::new(ledger),
            helper: Mutex::new(Some(helper)),
            signals,
            session: Mutex::new(None),
            version: Default::default(),
            restarting: Default::default(),
            outbox: Default::default(),
        });
        if !demo {
            engine.share_machine();
        }
        if !demo && crate::relay::allowed_already() {
            let old = crate::relay::helper_is_old(&engine.dir.join("names.sock"));
            engine.change(|l| l.live.helper_old = old);
            engine.hear_names(Names::Starting);
        }
        #[cfg(debug_assertions)]
        if demo {
            crate::demo::stream(engine.signals.clone());
            crate::demo::watch(engine.clone());
            engine.change(|l| l.live.agents = vec!["glidepath".into(), "pairloom".into()]);
            if let Ok(wanted) = engine.apply_blocks() {
                engine.change(|l| l.live.wall.firewall = Some(crate::blocks::Firewall { at: i64::MAX / 2, wanted, held: wanted }));
            }
        }
        if !demo {
            capture::nstat::start(engine.signals.clone()).map_err(anyhow::Error::msg)?;
            capture::system::start(engine.signals.clone()).map_err(anyhow::Error::msg)?;
            crate::ports::start(engine.signals.clone())?;
        }
        let watcher = Arc::downgrade(&engine);
        std::thread::Builder::new().name("tunnel".into()).spawn(move || {
            while let Some(engine) = watcher.upgrade().filter(|_| !demo) {
                let tunnel = crate::vpn::tunnel();
                engine.change(|l| l.live.tunnel = tunnel);
                drop(engine);
                std::thread::sleep(Duration::from_secs(1));
            }
        })?;
        let counter = Arc::downgrade(&engine);
        std::thread::Builder::new().name("agents".into()).spawn(move || {
            let started = now();
            let mut watch = crate::agents::Watch::default();
            let mut active = crate::agents::Active::default();
            let mut installs = crate::installs::Running::default();
            let mut unsettled = crate::installs::Unsettled::default();
            let mut joined: std::collections::HashMap<i32, i64> = Default::default();
            let mut shown: Vec<String> = vec![];
            let mut pending: std::collections::HashMap<(i64, crate::agents::Seen), i64> = Default::default();
            let mut ticks = 0u64;
            while let Some(engine) = counter.upgrade().filter(|_| !demo) {
                let running = crate::apps::running();
                let look = watch.look(&running);
                let mut by: std::collections::HashMap<i32, String> = Default::default();
                let mut found = vec![];
                for pid in &look.new {
                    let seen = crate::agents::judge(crate::agents::catalog(), &crate::apps::chain(*pid));
                    active.note(*pid, seen.as_ref());
                    if let Some(seen) = &seen {
                        by.insert(*pid, seen.agent.clone());
                    }
                    if let Some(seen) = seen.filter(|_| !look.first) {
                        *pending.entry((now() / 3600, seen)).or_default() += 1;
                    }
                }
                let again = unsettled.again(&running);
                for pid in look.new.iter().chain(again.iter()) {
                    let above = crate::apps::ancestors(*pid);
                    if installs.member(&above).is_some() {
                        unsettled.settle(*pid);
                        continue;
                    }
                    let read = crate::apps::command(*pid).map(|a| crate::installs::read(crate::installs::catalog(), &a));
                    match read {
                        Some(crate::installs::Read::Install(command)) => {
                            unsettled.settle(*pid);
                            found.push((*pid, above, command));
                        }
                        Some(crate::installs::Read::Unsettled) if !again.contains(pid) => {
                            let start = running.iter().find(|(p, _)| p == pid).map(|(_, s)| *s).unwrap_or_default();
                            unsettled.add(*pid, start);
                        }
                        Some(crate::installs::Read::Unsettled) => {}
                        _ => unsettled.settle(*pid),
                    }
                }
                for (pid, _, command) in crate::installs::roots(&found) {
                    let start = running.iter().find(|(p, _)| p == pid).map(|(_, s)| *s).unwrap_or_default();
                    let agent = by.get(pid).cloned().or_else(|| crate::agents::judge(crate::agents::catalog(), &crate::apps::chain(*pid)).map(|s| s.agent));
                    let id = engine.store.lock().ok().and_then(|s| s.start_install(command, start as i64, *pid, agent.as_deref()).ok());
                    if let Some(id) = id {
                        installs.begin(*pid, start, id);
                    }
                }
                for pid in &look.new {
                    if let Some(id) = installs.member(&crate::apps::ancestors(*pid)) {
                        installs.join(*pid, id);
                    }
                }
                let done = installs.ended(&running);
                if let Ok(store) = engine.store.lock() {
                    let _ = store.end_installs(&done, now());
                    if look.first {
                        let _ = store.lose_installs(&installs.ids());
                    }
                }
                if installs.members() != &joined {
                    joined = installs.members().clone();
                    let members = joined.clone();
                    engine.change(|l| l.installs = members);
                }
                let here = active.now(&running);
                if here != shown {
                    shown = here.clone();
                    engine.change(|l| l.live.agents = here);
                }
                if ticks.is_multiple_of(5) {
                    if let Ok(mut store) = engine.store.lock() {
                        if store.add_agent_counts(&pending).is_ok() {
                            pending.clear();
                        }
                        let _ = store.beat(started, now());
                    }
                }
                ticks += 1;
                drop(engine);
                std::thread::sleep(Duration::from_secs(1));
            }
        })?;
        let blocker = Arc::downgrade(&engine);
        std::thread::Builder::new().name("blocks".into()).spawn(move || {
            while let Some(engine) = blocker.upgrade().filter(|_| !demo) {
                let _ = engine.apply_blocks();
                engine.warn_if_blocks_fail();
                drop(engine);
                std::thread::sleep(Duration::from_secs(15));
            }
        })?;
        if !demo {
            crate::netwatch::start(Arc::downgrade(&engine), &engine.dir);
            crate::macwatch::start(Arc::downgrade(&engine));
        }
        let runner = engine.clone();
        std::thread::Builder::new().name("ledger".into()).spawn(move || runner.run(receiver, reports))?;
        Ok(engine)
    }

    #[cfg(test)]
    pub fn quiet() -> Arc<Self> {
        let dir = std::env::temp_dir().join(format!("trmbl-ui-{}", rand::random::<u64>()));
        crate::store::prepare_dir(&dir).expect("folder");
        let ledger = Ledger::new(Resolver::new(dir.join("icons")), Default::default());
        let store = Store::open_at(&dir.join("trmbl.db"), &"ab".repeat(32)).expect("store");
        store.set_note("setup_done", &true).expect("note");
        Arc::new(Self {
            store: Mutex::new(store),
            dir,
            sealed: false,
            live: Mutex::new(ledger.live.clone()),
            ledger: Mutex::new(ledger),
            helper: Mutex::new(None),
            signals: flume::unbounded().0,
            session: Mutex::new(None),
            version: Default::default(),
            restarting: Default::default(),
            outbox: Default::default(),
        })
    }

    fn run(&self, signals: flume::Receiver<Signal>, reports: flume::Receiver<Report>) {
        let mut next = Instant::now() + Duration::from_secs(1);
        let mut ticks = 0u64;
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            enum Got {
                Signal(Signal),
                Report(Report),
                Nothing,
            }
            let got = flume::Selector::new()
                .recv(&signals, |s| s.map(Got::Signal).unwrap_or(Got::Nothing))
                .recv(&reports, |r| r.map(Got::Report).unwrap_or(Got::Nothing))
                .wait_timeout(wait)
                .unwrap_or(Got::Nothing);
            let Ok(mut ledger) = self.ledger.lock() else { return };
            match got {
                Got::Signal(s) => {
                    ledger.signal(s, now());
                    for s in signals.drain() {
                        ledger.signal(s, now());
                    }
                }
                Got::Report(r) => ledger.report(r, now()),
                Got::Nothing => std::thread::sleep(Duration::from_millis(1)),
            }
            if Instant::now() < next {
                continue;
            }
            next = Instant::now() + Duration::from_secs(1);
            ticks += 1;
            ledger.tick(now());
            if let Ok(mut live) = self.live.lock() {
                *live = ledger.live.clone();
            }
            if ticks.is_multiple_of(2) {
                self.flush(&mut ledger);
            }
            if ticks.is_multiple_of(3600) {
                if let Ok(store) = self.store.lock() {
                    let days: i64 = store.note("keep_days").unwrap_or(30);
                    let _ = store.prune(now() - days * 86400);
                }
            }
        }
    }

    fn flush(&self, ledger: &mut Ledger) {
        let Ok(mut store) = self.store.lock() else { return };
        for app in ledger.new_apps.drain(..) {
            let _ = store.save_app(&app);
        }
        for (server, addresses) in ledger.looked_up.drain(..) {
            let _ = store.looked_up(&server, &addresses, now());
        }
        for f in ledger.findings.drain(..) {
            let _ = store.add_finding(&f);
        }
        if store.add_install_sends(&ledger.install_sends).is_ok() {
            ledger.install_sends.clear();
        }
        if store.add_traffic(&ledger.pending, &ledger.pulses, &ledger.sends).is_ok() {
            ledger.pending.clear();
            ledger.pulses.clear();
            ledger.sends.clear();
        }
        self.version.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn live(&self) -> Live {
        self.live.lock().map(|l| l.clone()).unwrap_or_default()
    }

    fn command(&self, command: Command) {
        if let Ok(mut helper) = self.helper.lock() {
            if let Some(helper) = helper.as_mut() {
                helper.send(&command);
            }
        }
    }

    fn share_machine(&self) {
        let me = crate::mac::this_mac();
        if let Ok(mut ledger) = self.ledger.lock() {
            ledger.me = me.clone();
        }
        self.command(Command::Me { me });
    }

    pub fn requests(&self) -> Vec<ReadRequest> {
        self.ledger.lock().map(|l| l.requests.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn forget_requests(&self) {
        if let Ok(mut ledger) = self.ledger.lock() {
            ledger.requests.clear();
        }
    }

    pub fn set_network(&self, network: crate::netwatch::Network) {
        self.change(|l| l.live.network = network);
    }

    pub fn change_mac(&self, f: impl FnOnce(&mut crate::macwatch::MacState)) {
        self.change(|l| f(&mut l.live.mac));
    }

    pub fn notice(&self, n: crate::notices::Notice) {
        let tell = match self.store.lock() {
            Ok(store) => {
                let _ = store.save_notice(&n);
                crate::notify::Tell::from_name(&store.note::<String>("notify").unwrap_or_default())
            }
            Err(_) => crate::notify::Tell::Off,
        };
        let copy = n.clone();
        let mut fresh = false;
        self.change(|l| fresh = crate::notices::merge(&mut l.live.notices, n));
        if fresh && tell.wants(copy.level) {
            if let Ok(mut out) = self.outbox.lock() {
                out.push(copy);
            }
        }
    }

    pub fn blocks(&self) -> crate::blocks::Blocks {
        self.store.lock().ok().and_then(|s| s.note("blocks")).unwrap_or_default()
    }

    pub fn set_blocks(&self, b: &crate::blocks::Blocks) -> Result<usize, String> {
        self.store.lock().map_err(|e| e.to_string())?.set_note("blocks", b).map_err(|e| e.to_string())?;
        self.apply_blocks()
    }

    pub fn apply_blocks(&self) -> Result<usize, String> {
        let b = self.blocks();
        let seen = match b.on.iter().any(|x| !matches!(x, crate::blocks::Block::Country(_))) {
            true => {
                let store = self.store.lock().map_err(|e| e.to_string())?;
                store.remember_blocked().map_err(|e| e.to_string())?;
                store.blocked_addresses().map_err(|e| e.to_string())?
            }
            false => vec![],
        };
        let nets = crate::blocks::nets(&b.on, &seen);
        let counts = b.on.iter().map(|x| (x.clone(), crate::blocks::nets(&std::collections::BTreeSet::from([x.clone()]), &seen).len())).collect();
        if crate::blocks::too_many(&nets) {
            return Err(format!("That is {} address ranges, more than macOS can hold at once. Unblock a large country to make room.", nets.len()));
        }
        let changed = crate::blocks::write(&self.dir, &crate::blocks::text(&nets)).map_err(|e| e.to_string())?;
        self.change(|l| {
            let wall = &mut l.live.wall;
            if changed || wall.changed == 0 {
                wall.changed = now();
            }
            wall.wanted = nets.len();
            wall.counts = counts;
            wall.firewall = crate::netwatch::firewall();
        });
        #[cfg(debug_assertions)]
        if crate::demo::on() {
            return Ok(nets.len());
        }
        let servers = crate::blocks::names_to_look_up(&b.on, &seen);
        if !servers.is_empty() {
            self.command(Command::LookUp { servers });
        }
        Ok(nets.len())
    }

    fn warn_if_blocks_fail(&self) {
        if self.live().wall.hold(now()) == crate::blocks::Hold::Failing {
            self.notice(crate::notices::Notice::new(
                "mac:blocks",
                crate::notices::Area::Mac,
                crate::risk::Level::High,
                "Your blocks are not in place",
                "macOS's firewall is not holding everything on your Firewall page, so some of it can still be reached.",
                "Another firewall or VPN app can cause this. Open Firewall to see it. trmbl keeps trying to put the blocks back.",
                now(),
            ));
        }
    }

    pub fn say(&self, n: crate::notices::Notice) {
        if let Ok(mut out) = self.outbox.lock() {
            out.push(n);
        }
    }

    pub fn take_outbox(&self) -> Vec<crate::notices::Notice> {
        self.outbox.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default()
    }

    pub fn okay_notice(&self, key: &str, okay: bool) {
        if let Ok(store) = self.store.lock() {
            let _ = store.okay_notice(key, okay);
        }
        self.change(|l| {
            if let Some(n) = l.live.notices.iter_mut().find(|n| n.key == key) {
                n.okay = okay;
            }
        });
    }

    fn change<T>(&self, f: impl FnOnce(&mut Ledger) -> T) -> Option<T> {
        let mut ledger = self.ledger.lock().ok()?;
        let out = f(&mut ledger);
        if let Ok(mut live) = self.live.lock() {
            *live = ledger.live.clone();
        }
        Some(out)
    }

    fn hear_names(&self, state: Names) {
        let socket = self.dir.join("names.sock");
        match packets::listen(&socket, self.signals.clone()) {
            Ok(session) => {
                if let Ok(mut held) = self.session.lock() {
                    if let Some(old) = held.replace(session) {
                        old.stop();
                    }
                }
                self.command(Command::Forget { socket });
                self.change(|l| l.live.names = state);
            }
            Err(e) => {
                self.change(|l| l.live.names = Names::Failed(e.to_string()));
            }
        }
    }

    pub fn allow(&self) {
        self.hear_names(Names::Asking);
        self.command(Command::Allow { socket: self.dir.join("names.sock") });
    }

    pub fn disallow(&self) {
        self.command(Command::Disallow);
    }

    pub fn close_names(&self) {
        if let Ok(mut held) = self.session.lock() {
            if let Some(session) = held.take() {
                session.stop();
            }
        }
        let _ = std::fs::remove_file(self.dir.join("names.sock"));
    }

    pub fn fetch_updates(&self) {
        if let (Some(_), Some(build)) = (crate::update::bundle(), crate::update::build()) {
            self.command(Command::Fetch { build });
        }
    }

    pub fn stage(&self) {
        if let (Some(target), Some(build)) = (crate::update::bundle(), crate::update::build()) {
            self.command(Command::Stage { target, build });
        }
    }

    pub fn apply_on_quit(&self) {
        if self.restarting.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let auto = self.store.lock().ok().and_then(|s| s.note::<bool>("auto_update")).unwrap_or(true);
        if let (true, Some(staged), Some(target)) = (auto, self.live().staged, crate::update::bundle()) {
            let _ = crate::update::hand_over(&staged, &target, std::process::id(), false);
        }
    }

    pub fn update(&self) {
        self.restarting.store(true, std::sync::atomic::Ordering::SeqCst);
        self.change(|l| {
            l.live.launch_note.clear();
            l.live.closing = None;
        });
        if let (Some(target), Some(build)) = (crate::update::bundle(), crate::update::build()) {
            self.command(Command::Update { target, build, quit: std::process::id() });
        }
    }

    pub fn start_reading(&self) {
        self.change(|l| l.live.reading = Reading::Starting);
        self.command(Command::StartReading { dir: self.dir.join("reader") });
    }

    pub fn trust(&self, on: bool) {
        self.command(Command::Trust { dir: self.dir.join("reader"), on });
    }

    pub fn open_terminal(&self, port: u16) {
        self.command(Command::OpenTerminal { dir: self.dir.join("reader"), port });
    }

    pub fn open_app(&self, path: &str, bundle_id: &str, port: u16, spki: &str, own_profile: bool) {
        self.command(Command::OpenApp {
            dir: self.dir.join("reader"),
            path: PathBuf::from(path),
            bundle_id: bundle_id.to_string(),
            port,
            spki: spki.to_string(),
            own_profile,
        });
    }

    pub fn bring_back(&self) -> Result<()> {
        let key = Store::earlier_key()?;
        let mut store = self.store.lock().map_err(|_| anyhow::anyhow!("trmbl is busy"))?;
        store.merge(&self.dir, &key)
    }

    pub fn erase_traffic(&self) {
        if let Ok(store) = self.store.lock() {
            let _ = store.erase_traffic();
        }
        self.after_erase();
    }

    pub fn erase_everything(&self) {
        if let Ok(store) = self.store.lock() {
            let _ = store.erase_everything();
            if Store::has_earlier(&self.dir) {
                let _ = Store::drop_earlier(&self.dir);
            }
        }
        self.after_erase();
    }

    fn after_erase(&self) {
        let _ = std::fs::remove_dir_all(self.dir.join("reader").join("browser"));
        self.change(|l| {
            l.pending.clear();
            l.pulses.clear();
            l.findings.clear();
            l.sends.clear();
            l.requests.clear();
            l.new_apps = l.live.apps.values().cloned().collect();
            l.live.notices.clear();
        });
    }
}

pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{Block, Blocks};
    use crate::kinds::{Basis, Kind, Wire};
    use crate::store::{Amount, Bucket};
    use std::collections::HashMap;

    #[test]
    fn a_block_stays_in_the_firewall_list_after_history_is_pruned_or_erased() {
        let engine = Engine::quiet();
        let bucket = Bucket {
            hour: now() / 3600 - 31 * 24,
            app: "a".into(),
            process: String::new(),
            company: "Alpha".into(),
            host: "a.example".into(),
            likely: String::new(),
            address: "203.0.113.5".into(),
            port: 443,
            udp: false,
            kind: Kind::Web,
            basis: Basis::Name,
            wire: Wire::Tls,
            lan: false,
        };
        let sent = HashMap::from([(bucket, Amount { sent: 10, received: 10, connections: 1 })]);
        engine.store.lock().unwrap().add_traffic(&sent, &HashMap::new(), &[]).unwrap();
        let block = Block::Server("a.example".into());
        let mut blocks = Blocks::default();
        blocks.toggle(block.clone());
        let list = || std::fs::read_to_string(crate::blocks::file(&engine.dir)).unwrap();
        assert_eq!(engine.set_blocks(&blocks), Ok(1));
        engine.store.lock().unwrap().prune(now() - 30 * 86400).unwrap();
        assert_eq!((engine.apply_blocks(), list().as_str()), (Ok(1), "203.0.113.5\n"));
        engine.erase_traffic();
        assert_eq!((engine.apply_blocks(), list().as_str()), (Ok(1), "203.0.113.5\n"));
        assert_eq!(engine.live().wall.counts[&block], 1);
        blocks.toggle(block);
        assert_eq!((engine.set_blocks(&blocks), list().as_str()), (Ok(0), ""));
        std::fs::remove_dir_all(&engine.dir).unwrap();
    }
}
