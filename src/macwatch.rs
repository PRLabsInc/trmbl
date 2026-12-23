use crate::engine::Engine;
use crate::notices::{Area, Notice};
use crate::risk::Level;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::Duration;

pub const KEEP: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Startup {
    pub path: String,
    pub label: String,
    pub program: String,
    pub scope: Scope,
    pub stamp: i64,
    #[serde(default)]
    pub first: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord, Hash)]
pub enum Scope {
    System,
    Everyone,
    You,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Scope::System => "Runs in the background for the whole Mac, with full rights",
            Scope::Everyone => "Starts for everyone who signs in",
            Scope::You => "Starts when you sign in",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: &'static str,
    pub on: bool,
    pub how: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Health {
    pub cpu: VecDeque<f32>,
    pub memory: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub memory_total: u64,
    pub disk_free: u64,
    pub disk_total: u64,
    pub idle: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MacState {
    pub checked: i64,
    pub startup: Vec<Startup>,
    pub remote: Vec<Remote>,
    pub health: Health,
}

extern "C" {
    fn oh_cpu_ticks(busy: *mut u64, total: *mut u64) -> std::os::raw::c_int;
    fn oh_memory(used: *mut u64, total: *mut u64) -> std::os::raw::c_int;
    fn oh_gpu_busy() -> std::os::raw::c_int;
    fn oh_idle_seconds() -> i64;
}

fn cpu_ticks() -> Option<(u64, u64)> {
    let (mut busy, mut total) = (0, 0);
    (unsafe { oh_cpu_ticks(&mut busy, &mut total) } == 1).then_some((busy, total))
}

fn memory() -> Option<(u64, u64)> {
    let (mut used, mut total) = (0, 0);
    (unsafe { oh_memory(&mut used, &mut total) } == 1).then_some((used, total))
}

fn disk() -> (u64, u64) {
    let path = std::ffi::CString::new("/System/Volumes/Data").expect("path");
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(path.as_ptr(), &mut s) } != 0 {
        return (0, 0);
    }
    let block = s.f_bsize as u64;
    (s.f_bavail * block, s.f_blocks * block)
}

pub fn idle() -> i64 {
    unsafe { oh_idle_seconds() }
}

pub fn push(list: &mut VecDeque<f32>, v: f32) {
    list.push_back(v);
    while list.len() > KEEP {
        list.pop_front();
    }
}

pub fn share(busy: (u64, u64), before: (u64, u64)) -> f32 {
    let (b, t) = (busy.0.saturating_sub(before.0), busy.1.saturating_sub(before.1));
    if t == 0 { 0.0 } else { b as f32 / t as f32 * 100.0 }
}

pub fn read_plist(path: &Path) -> Option<serde_json::Value> {
    let out = std::process::Command::new("/usr/bin/plutil").args(["-convert", "json", "-o", "-", "--"]).arg(path).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

pub fn startup_from(path: &Path, plist: &serde_json::Value, scope: Scope, stamp: i64) -> Option<Startup> {
    if plist.get("Disabled").and_then(|d| d.as_bool()) == Some(true) {
        return None;
    }
    let label = plist.get("Label").and_then(|l| l.as_str()).unwrap_or_default().to_string();
    let program = plist
        .get("Program")
        .and_then(|p| p.as_str())
        .or_else(|| plist.get("ProgramArguments").and_then(|a| a.get(0)).and_then(|p| p.as_str()))
        .or_else(|| plist.get("BundleProgram").and_then(|p| p.as_str()))
        .unwrap_or_default()
        .to_string();
    Some(Startup { path: path.to_string_lossy().into_owned(), label, program, scope, stamp, first: 0 })
}

pub fn places() -> Vec<(PathBuf, Scope)> {
    let mut out = vec![(PathBuf::from("/Library/LaunchDaemons"), Scope::System), (PathBuf::from("/Library/LaunchAgents"), Scope::Everyone)];
    if let Some(home) = dirs::home_dir() {
        out.push((home.join("Library/LaunchAgents"), Scope::You));
    }
    out
}

pub fn scan(places: &[(PathBuf, Scope)], known: &HashMap<String, Startup>) -> Vec<Startup> {
    let mut out = vec![];
    for (dir, scope) in places {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("plist") {
                continue;
            }
            let stamp = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            let key = path.to_string_lossy().into_owned();
            match known.get(&key) {
                Some(k) if k.stamp == stamp => out.push(k.clone()),
                _ => {
                    if let Some(s) = read_plist(&path).and_then(|v| startup_from(&path, &v, *scope, stamp)) {
                        out.push(s);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.scope.cmp(&b.scope).then(a.label.cmp(&b.label)));
    out
}

fn short(program: &str) -> String {
    let p = Path::new(program);
    p.ancestors()
        .find(|a| a.extension().is_some_and(|x| x == "app"))
        .and_then(|a| a.file_stem())
        .or_else(|| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_string())
}

pub fn startup_name(s: &Startup) -> String {
    if !s.program.is_empty() {
        return short(&s.program);
    }
    if s.label.is_empty() { Path::new(&s.path).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default() } else { s.label.clone() }
}

pub fn judge_startup(store: &Store, now: Vec<Startup>, at: i64) -> (Vec<Startup>, Vec<Notice>) {
    let known: HashMap<String, crate::store::Watched<Startup>> = store.watched::<Startup>("startup").unwrap_or_default().into_iter().map(|w| (w.key.clone(), w)).collect();
    let fresh = known.is_empty() && store.note::<bool>("startup_seen").is_none();
    let mut notes = vec![];
    let mut out = vec![];
    for mut s in now {
        match known.get(&s.path) {
            None if !fresh => notes.push(Notice::new(
                format!("mac:startup:{}:{}", s.path, s.program),
                Area::Mac,
                if s.scope == Scope::System { Level::Look } else { Level::Note },
                format!("{} now starts with your Mac", startup_name(&s)),
                format!("{}. It runs {}, set up in {}.", s.scope.label(), if s.program.is_empty() { "a program trmbl could not read" } else { &s.program }, s.path),
                "If you just installed something, that explains it. If not, delete the file named here and restart.",
                at,
            )),
            Some(old) if old.value.program != s.program && !s.program.is_empty() => notes.push(Notice::new(
                format!("mac:startup:{}:{}", s.path, s.program),
                Area::Mac,
                Level::Look,
                format!("{} now starts something different", startup_name(&s)),
                format!("{} used to run {} and now runs {}.", s.path, old.value.program, s.program),
                "Updates do this. If the new program is not from the same app, delete the file named here and restart.",
                at,
            )),
            _ => {}
        }
        s.first = known.get(&s.path).map(|w| w.value.first).unwrap_or(if fresh { 0 } else { at });
        let _ = store.watch("startup", &s.path, &s, at);
        out.push(s);
    }
    for gone in known.keys().filter(|k| !out.iter().any(|s| &&s.path == k)) {
        let _ = store.unwatch("startup", gone);
    }
    let _ = store.set_note("startup_seen", &true);
    (out, notes)
}

const REMOTE_APPS: [&str; 12] = [
    "TeamViewer", "AnyDesk", "RustDesk", "Splashtop", "ScreenConnect", "Chrome Remote Desktop", "Jump Desktop", "Parsec", "LogMeIn", "RealVNC", "VNC Viewer", "GoToMyPC",
];

pub fn switched_on(disabled: &str) -> Vec<String> {
    disabled
        .lines()
        .filter_map(|l| {
            let (name, state) = l.trim().split_once(" => ")?;
            (state.trim() == "enabled").then(|| name.trim().trim_matches('"').to_string())
        })
        .collect()
}

pub fn sharing() -> (Vec<String>, bool) {
    let out = std::process::Command::new("/bin/launchctl").args(["print-disabled", "system"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let ard = std::process::Command::new("/usr/bin/pgrep").args(["-x", "ARDAgent"]).output().is_ok_and(|o| o.status.success());
    (switched_on(&out), ard)
}

pub fn remote(listening: &[u16], running: &[String], services: &[String], ard: bool) -> Vec<Remote> {
    let has = |p: u16| listening.contains(&p);
    let on = |name: &str| services.iter().any(|s| s == name);
    let mut out = vec![
        Remote { name: "Screen Sharing", on: has(5900) || on("com.apple.screensharing"), how: "Others on the network can see and control this screen".into() },
        Remote { name: "Remote Login", on: has(22) || on("com.openssh.sshd"), how: "Others can sign in to this Mac's command line".into() },
        Remote { name: "Remote Management", on: has(3283) || ard, how: "An admin tool can manage this Mac from elsewhere".into() },
    ];
    for name in REMOTE_APPS {
        if running.iter().any(|r| r.to_lowercase().contains(&name.to_lowercase())) {
            out.push(Remote { name, on: true, how: "This remote control app was online in the last minute".into() });
        }
    }
    out
}

pub fn judge_remote(store: &Store, list: &[Remote], at: i64) -> Vec<Notice> {
    let before: HashMap<String, bool> = store.watched::<bool>("remote").unwrap_or_default().into_iter().map(|w| (w.key, w.value)).collect();
    let fresh = before.is_empty() && store.note::<bool>("remote_seen").is_none();
    let mut notes = vec![];
    for r in list {
        if r.on && !fresh && before.get(r.name) != Some(&true) {
            notes.push(Notice::new(
                format!("mac:remote:{}", r.name),
                Area::Mac,
                Level::Look,
                format!("{} turned on", r.name),
                format!("{}.", r.how),
                "If you did not turn this on, turn it off in System Settings, General, Sharing, or quit the app.",
                at,
            ));
        }
        let _ = store.watch("remote", r.name, &r.on, at);
    }
    for name in before.iter().filter(|(_, on)| **on).map(|(n, _)| n) {
        if !list.iter().any(|r| r.name == name) {
            let _ = store.watch("remote", name, &false, at);
        }
    }
    let _ = store.set_note("remote_seen", &true);
    notes
}

pub fn judge_online(store: &Store, names: &HashMap<String, String>, at: i64) -> Vec<Notice> {
    let fresh = store.note::<bool>("online_seen").is_none();
    let known: std::collections::HashSet<String> = store.watched::<i64>("online").unwrap_or_default().into_iter().map(|w| w.key).collect();
    let mut notes = vec![];
    for (app, hour) in store.apps_online().unwrap_or_default() {
        if known.contains(&app) {
            continue;
        }
        if !fresh {
            let name = names.get(&app).cloned().unwrap_or_else(|| app.rsplit('/').next().unwrap_or(&app).to_string());
            notes.push(Notice::new(
                format!("mac:online:{app}"),
                Area::Mac,
                Level::Note,
                format!("{name} used the internet for the first time"),
                format!("trmbl had not seen {name} reach the internet before. It is at {app}."),
                "If you just installed or updated it, that explains it. If you do not know it, look at Apps to see where it sends.",
                at,
            ));
        }
        let _ = store.watch("online", &app, &hour, at);
    }
    let _ = store.set_note("online_seen", &true);
    notes
}

pub fn judge_signers(store: &Store, apps: &[crate::apps::AppInfo], at: i64) -> Vec<Notice> {
    use crate::apps::Signer;
    let before: HashMap<String, String> = store.watched::<String>("signer").unwrap_or_default().into_iter().map(|w| (w.key, w.value)).collect();
    let mut notes = vec![];
    for a in apps.iter().filter(|a| a.signer != Signer::NotChecked && !a.path.is_empty()) {
        let now = a.signer.text();
        if let Some(old) = before.get(&a.path).filter(|old| **old != now) {
            let worse = matches!(a.signer, Signer::AdHoc | Signer::Unsigned) || old.starts_with("team ") && now.starts_with("team ") || old == "apple";
            let plain = |s: &str| match s {
                "apple" => "Apple".to_string(),
                "adhoc" => "no one (a quick local signature)".to_string(),
                "unsigned" => "no one".to_string(),
                t => format!("developer {}", t.trim_start_matches("team ")),
            };
            notes.push(Notice::new(
                format!("mac:signer:{}:{now}", a.path),
                Area::Mac,
                if worse { Level::High } else { Level::Look },
                format!("{} is signed by someone else now", a.name),
                format!("It was signed by {} and is now signed by {}. An app that changes hands like this may have been tampered with.", plain(old), plain(&now)),
                "Delete the app and download it again from its maker's own site.",
                at,
            ));
        }
        let _ = store.watch("signer", &a.path, &now, at);
    }
    notes
}

pub fn start(engine: Weak<Engine>) {
    let _ = std::thread::Builder::new().name("this-mac".into()).spawn(move || {
        let mut before = cpu_ticks().unwrap_or_default();
        let mut tick: u64 = 0;
        let mut known: HashMap<String, Startup> = HashMap::new();
        let mut away: Option<i64> = None;
        while let Some(e) = engine.upgrade() {
            let at = crate::engine::now();
            let now = cpu_ticks().unwrap_or(before);
            let cpu = share(now, before);
            before = now;
            let (used, total) = memory().unwrap_or_default();
            let gpu = unsafe { oh_gpu_busy() };
            let (free, size) = if tick.is_multiple_of(15) { disk() } else { (0, 0) };
            let quiet = idle();
            match (away, quiet) {
                (None, q) if q >= 300 => away = Some(at - q),
                (Some(from), q) if q >= 0 && q < 60 => {
                    if at - from >= 600 {
                        if let Ok(s) = e.store.lock() {
                            let _ = s.watch("away", &from.to_string(), &(at - quiet), at);
                        }
                    }
                    away = None;
                }
                _ => {}
            }
            e.change_mac(|m| {
                push(&mut m.health.cpu, cpu);
                push(&mut m.health.memory, if total > 0 { used as f32 / total as f32 * 100.0 } else { 0.0 });
                if gpu >= 0 {
                    push(&mut m.health.gpu, gpu as f32);
                }
                m.health.memory_total = total;
                if size > 0 {
                    m.health.disk_free = free;
                    m.health.disk_total = size;
                }
                m.health.idle = quiet;
            });
            if tick.is_multiple_of(30) {
                let list = scan(&places(), &known);
                known = list.iter().map(|s| (s.path.clone(), s.clone())).collect();
                let live = e.live();
                let ports: Vec<u16> = live.listening.iter().filter(|(_, l)| !l.only_here && !l.udp).map(|(_, l)| l.port).collect();
                let recent: Vec<String> = live
                    .by_app
                    .iter()
                    .filter(|(_, h)| h.iter().rev().take(60).any(|v| *v > 0))
                    .filter_map(|(id, _)| live.apps.get(id).map(|a| a.name.clone()))
                    .collect();
                let (services, ard) = sharing();
                let remote = remote(&ports, &recent, &services, ard);
                let apps: Vec<crate::apps::AppInfo> = live.apps.values().cloned().collect();
                let judged = e.store.lock().ok().map(|s| {
                    let (startup, mut notes) = judge_startup(&s, list, at);
                    notes.extend(judge_remote(&s, &remote, at));
                    notes.extend(judge_signers(&s, &apps, at));
                    let names: HashMap<String, String> = apps.iter().map(|a| (a.id.clone(), a.name.clone())).collect();
                    notes.extend(judge_online(&s, &names, at));
                    (startup, notes)
                });
                if let Some((startup, notes)) = judged {
                    e.change_mac(|m| {
                        m.startup = startup;
                        m.remote = remote;
                        m.checked = at;
                    });
                    for n in notes {
                        e.notice(n);
                    }
                }
            }
            tick += 1;
            drop(e);
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{AppClass, AppInfo, Signer};

    fn item(path: &str, program: &str, scope: Scope) -> Startup {
        Startup { path: path.into(), label: "com.example.helper".into(), program: program.into(), scope, stamp: 1, first: 0 }
    }

    #[test]
    fn reads_what_a_startup_file_runs() {
        let v: serde_json::Value = serde_json::from_str(r#"{"Label":"com.example.sync","ProgramArguments":["/Applications/Example Sync.app/Contents/MacOS/agent","--quiet"],"RunAtLoad":true}"#).unwrap();
        let s = startup_from(Path::new("/Library/LaunchAgents/com.example.sync.plist"), &v, Scope::Everyone, 5).unwrap();
        assert_eq!(s.program, "/Applications/Example Sync.app/Contents/MacOS/agent");
        assert_eq!(startup_name(&s), "Example Sync");
        let off: serde_json::Value = serde_json::from_str(r#"{"Label":"x","Program":"/usr/local/bin/x","Disabled":true}"#).unwrap();
        assert!(startup_from(Path::new("/x.plist"), &off, Scope::You, 0).is_none());
    }

    #[test]
    fn scanning_a_folder_finds_new_files_and_reuses_unchanged_ones() {
        let dir = std::env::temp_dir().join(format!("trmbl-startup-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("com.example.a.plist"), r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>com.example.a</string><key>Program</key><string>/opt/example/a</string></dict></plist>"#).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let found = scan(&[(dir.clone(), Scope::You)], &HashMap::new());
        assert_eq!(found.iter().map(|s| (s.label.as_str(), s.program.as_str())).collect::<Vec<_>>(), vec![("com.example.a", "/opt/example/a")]);
        let mut known: HashMap<String, Startup> = found.iter().map(|s| (s.path.clone(), s.clone())).collect();
        known.values_mut().for_each(|s| s.program = "/cached".into());
        assert_eq!(scan(&[(dir.clone(), Scope::You)], &known)[0].program, "/cached");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_first_scan_is_quiet_and_new_items_are_noticed() {
        let store = crate::store::tests::temp();
        let (_, notes) = judge_startup(&store, vec![item("/Library/LaunchAgents/a.plist", "/opt/a", Scope::Everyone)], 100);
        assert!(notes.is_empty());
        let (list, notes) = judge_startup(&store, vec![item("/Library/LaunchAgents/a.plist", "/opt/a", Scope::Everyone), item("/Library/LaunchDaemons/b.plist", "/opt/b", Scope::System)], 200);
        assert_eq!(notes.iter().map(|n| (n.level, n.title.as_str())).collect::<Vec<_>>(), vec![(Level::Look, "b now starts with your Mac")]);
        assert_eq!((list[0].first, list[1].first), (0, 200));
        let (_, notes) = judge_startup(&store, vec![item("/Library/LaunchAgents/a.plist", "/opt/evil", Scope::Everyone)], 300);
        assert_eq!(notes[0].title, "evil now starts something different");
        let (_, notes) = judge_startup(&store, vec![], 400);
        assert!(notes.is_empty());
        assert!(store.watched::<Startup>("startup").unwrap().is_empty());
    }

    #[test]
    fn remote_control_is_noticed_when_it_turns_on() {
        let store = crate::store::tests::temp();
        assert!(judge_remote(&store, &remote(&[], &[], &[], false), 100).is_empty());
        let services = switched_on("\tdisabled services = {\n\t\t\"com.openssh.sshd\" => disabled\n\t\t\"com.apple.screensharing\" => enabled\n\t}");
        assert_eq!(services, vec!["com.apple.screensharing"]);
        let on = remote(&[443], &["AnyDesk".to_string()], &services, false);
        assert_eq!(on.iter().filter(|r| r.on).map(|r| r.name).collect::<Vec<_>>(), vec!["Screen Sharing", "AnyDesk"]);
        let notes = judge_remote(&store, &on, 200);
        assert_eq!(notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), vec!["Screen Sharing turned on", "AnyDesk turned on"]);
        assert!(judge_remote(&store, &on, 300).is_empty());
    }

    #[test]
    fn a_new_signer_on_the_same_app_is_high_risk() {
        let store = crate::store::tests::temp();
        let app = |signer: Signer| AppInfo { id: "x".into(), name: "Example".into(), class: AppClass::App, path: "/Applications/Example.app".into(), bundle_id: None, via: None, signer, agent: None };
        assert!(judge_signers(&store, &[app(Signer::Team("AAAA".into()))], 100).is_empty());
        assert!(judge_signers(&store, &[app(Signer::Team("AAAA".into()))], 150).is_empty());
        let notes = judge_signers(&store, &[app(Signer::Team("BBBB".into()))], 200);
        assert_eq!(notes.iter().map(|n| (n.level, n.title.as_str())).collect::<Vec<_>>(), vec![(Level::High, "Example is signed by someone else now")]);
    }

    #[test]
    fn an_app_reaching_the_internet_for_the_first_time_is_noted_once() {
        use crate::store::{Amount, Bucket};
        fn send(store: &mut Store, app: &str, hour: i64, lan: bool) {
            let b = Bucket { hour, app: app.into(), process: String::new(), company: String::new(), host: String::new(), likely: String::new(), address: String::new(), port: 443, udp: false, kind: crate::kinds::Kind::Web, basis: crate::kinds::Basis::Name, wire: crate::kinds::Wire::Tls, lan };
            store.add_traffic(&HashMap::from([(b, Amount { sent: 10, received: 10, connections: 1 })]), &HashMap::new(), &[]).unwrap();
        }
        let mut store = crate::store::tests::temp();
        let names: HashMap<String, String> = [("/Applications/Example.app".to_string(), "Example".to_string())].into();
        send(&mut store, "/usr/bin/old", 1, false);
        assert!(judge_online(&store, &names, 100).is_empty());
        send(&mut store, "/Applications/Example.app", 2, false);
        send(&mut store, "/Applications/Printer.app", 2, true);
        let notes = judge_online(&store, &names, 200);
        assert_eq!(notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), vec!["Example used the internet for the first time"]);
        assert!(judge_online(&store, &names, 300).is_empty());
    }

    #[test]
    fn readers_return_sane_numbers() {
        let (b1, t1) = cpu_ticks().unwrap();
        assert!(t1 >= b1 && t1 > 0);
        let (used, total) = memory().unwrap();
        assert!(used > 0 && used < total);
        let (free, size) = disk();
        assert!(free > 0 && free < size);
        assert_eq!(share((150, 400), (100, 200)), 25.0);
        let mut l = VecDeque::new();
        for i in 0..(KEEP + 5) {
            push(&mut l, i as f32);
        }
        assert_eq!(l.len(), KEEP);
    }
}
