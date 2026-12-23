use crate::apps::{AppClass, AppInfo, Signer};
use crate::capture::{Flow, Listener, Named, Signal};
use crate::inspect::{Found, What};
use crate::kinds::{Basis, Kind, Wire};
use crate::ledger::{Ledger, ReadRequest};
use crate::ports::{Group, Reading, Unit, Way};
use crate::store::{Amount, Bucket, Finding, Send, Store};
use anyhow::Result;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

const FIRST_PID: i32 = 9_000_000;

pub fn places(servers: &mut [crate::risk::Server]) {
    const PLACES: [&str; 7] = ["United States", "United States", "Germany", "Ireland", "Japan", "Brazil", "Singapore"];
    for (i, s) in servers.iter_mut().enumerate() {
        if s.country.is_none() {
            s.country = Some(PLACES[(i + s.name.len()) % PLACES.len()]);
        }
    }
}

pub fn city(country: &str, name: &str) -> Option<(f32, f32, &'static str)> {
    let spots: &[(f32, f32, &str)] = match country {
        "United States" => &[(39.0, -77.5, "Ashburn"), (37.3, -121.9, "San Jose"), (47.6, -122.3, "Seattle"), (41.9, -87.6, "Chicago")],
        "Germany" => &[(50.1, 8.7, "Frankfurt")],
        "Ireland" => &[(53.3, -6.3, "Dublin")],
        "Japan" => &[(35.7, 139.7, "Tokyo")],
        "Brazil" => &[(-23.5, -46.6, "São Paulo")],
        "Singapore" => &[(1.3, 103.8, "Singapore")],
        _ => return None,
    };
    Some(spots[name.bytes().map(|b| b as usize).sum::<usize>() % spots.len()])
}

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TRMBL_DEMO").is_some() && std::env::var_os("TRMBL_DATA_DIR").is_some())
}

struct Maker {
    id: &'static str,
    name: &'static str,
    path: &'static str,
    signer: &'static str,
    class: AppClass,
    icon: &'static [u8],
    agent: &'static str,
    via: &'static str,
}

const fn app(id: &'static str, name: &'static str, path: &'static str, signer: &'static str, icon: &'static [u8]) -> Maker {
    Maker { id, name, path, signer, class: AppClass::App, icon, agent: "", via: "" }
}

const fn tool(id: &'static str, name: &'static str, path: &'static str, agent: &'static str, via: &'static str) -> Maker {
    Maker { id, name, path, signer: "Example Tools", class: AppClass::Tool, icon: &[], agent, via }
}

static APPS: [Maker; 13] = [
    app("example.marlnote", "Marlnote", "/Applications/Marlnote.app", "Marlnote Works", include_bytes!("../assets/demo/marlnote.png")),
    app("example.fernbrowse", "Fernbrowse", "/Applications/Fernbrowse.app", "Fernbrowse Project", include_bytes!("../assets/demo/fernbrowse.png")),
    Maker { agent: "codewren", ..app("example.codewren", "Codewren", "/Applications/Codewren.app", "Codewren Labs", include_bytes!("../assets/demo/codewren.png")) },
    app("example.chirrupy", "Chirrupy", "/Applications/Chirrupy.app", "Chirrupy Chat", include_bytes!("../assets/demo/chirrupy.png")),
    app("example.tonelark", "Tonelark", "/Applications/Tonelark.app", "Tonelark Audio", include_bytes!("../assets/demo/tonelark.png")),
    app("example.pixmoth", "Pixmoth", "/Applications/Pixmoth.app", "Pixmoth Studio", include_bytes!("../assets/demo/pixmoth.png")),
    app("example.skydoodle", "Skydoodle", "/Applications/Skydoodle.app", "Skydoodle Weather", include_bytes!("../assets/demo/skydoodle.png")),
    Maker {
        id: "/private/tmp/grabmitten",
        name: "grabmitten",
        path: "/private/tmp/grabmitten",
        signer: "",
        class: AppClass::Tool,
        icon: include_bytes!("../assets/demo/grabmitten.png"),
        agent: "",
        via: "",
    },
    tool("/opt/pairloom/bin/pairloom", "pairloom", "/opt/pairloom/bin/pairloom", "pairloom", ""),
    tool("/usr/bin/curl@pairloom", "curl", "/usr/bin/curl", "pairloom", "Pairloom"),
    tool("/usr/bin/git@pairloom", "git", "/usr/bin/git", "pairloom", "Pairloom"),
    tool("/opt/tinkerbyte/bin/tinkerbyte", "tinkerbyte", "/opt/tinkerbyte/bin/tinkerbyte", "tinkerbyte", ""),
    tool("/opt/glidepath/bin/glidepath", "glidepath", "/opt/glidepath/bin/glidepath", "glidepath", ""),
];

struct Line {
    app: usize,
    process: &'static str,
    company: &'static str,
    host: &'static str,
    address: &'static str,
    port: u16,
    udp: bool,
    kind: Kind,
    basis: Basis,
    wire: Wire,
    hourly: i64,
    back: f64,
    every: i64,
}

#[allow(clippy::too_many_arguments)]
const fn line(app: usize, process: &'static str, company: &'static str, host: &'static str, address: &'static str, kind: Kind, wire: Wire, hourly: i64, back: f64, every: i64) -> Line {
    Line { app, process, company, host, address, port: 443, udp: false, kind, basis: Basis::Name, wire, hourly, back, every }
}

static LINES: [Line; 21] = [
    line(0, "Marlnote", "Marlnote", "sync.marlnote.example", "203.0.113.20", Kind::Sync, Wire::Tls, 4_200_000, 0.4, 7),
    line(0, "Marlnote Helper", "Clicktapir", "events.clicktapir.example", "198.51.100.41", Kind::Analytics, Wire::Tls, 310_000, 0.1, 60),
    line(1, "Fernbrowse", "Stackpelican", "files.stackpelican.example", "203.0.113.60", Kind::Browser, Wire::Tls, 2_600_000, 8.0, 5),
    line(1, "Fernbrowse", "Adwombat", "pixel.adwombat.example", "198.51.100.90", Kind::Ads, Wire::Tls, 520_000, 0.3, 11),
    Line { udp: true, ..line(1, "Fernbrowse", "Newsnewt", "www.newsnewt.example", "203.0.113.71", Kind::Browser, Wire::Quic, 900_000, 14.0, 13) },
    line(1, "Fernbrowse", "Clicktapir", "events.clicktapir.example", "198.51.100.41", Kind::Analytics, Wire::Tls, 240_000, 0.1, 17),
    line(2, "codewren-agent", "Codewren", "api.codewren.example", "203.0.113.101", Kind::Ai, Wire::Tls, 11_500_000, 0.7, 3),
    line(2, "Codewren", "Clicktapir", "events.clicktapir.example", "198.51.100.41", Kind::Analytics, Wire::Tls, 190_000, 0.1, 30),
    line(3, "Chirrupy", "Chirrupy", "chat.chirrupy.example", "203.0.113.140", Kind::Messages, Wire::Tls, 1_700_000, 1.2, 4),
    Line { port: 3478, udp: true, ..line(3, "Chirrupy", "Chirrupy", "calls.chirrupy.example", "203.0.113.141", Kind::Messages, Wire::Other, 2_900_000, 1.0, 2) },
    line(4, "Tonelark", "Tonelark", "stream.tonelark.example", "203.0.113.180", Kind::Media, Wire::Tls, 260_000, 60.0, 8),
    line(5, "Pixmoth", "Stackpelican", "backup.stackpelican.example", "203.0.113.61", Kind::Sync, Wire::Tls, 6_800_000, 0.1, 9),
    line(5, "Pixmoth", "Pixmoth", "updates.pixmoth.example", "203.0.113.200", Kind::Updates, Wire::Tls, 22_000, 12.0, 120),
    Line { port: 80, basis: Basis::Port, ..line(6, "Skydoodle", "oldskies.example", "feed.oldskies.example", "198.51.100.12", Kind::Open, Wire::Plain, 64_000, 2.0, 20) },
    line(7, "grabmitten", "dropmitten.example", "in.dropmitten.example", "198.51.100.222", Kind::Web, Wire::Tls, 3_400_000, 0.02, 15),
    line(8, "pairloom", "Northmodel", "api.northmodel.example", "203.0.113.210", Kind::Ai, Wire::Tls, 9_800_000, 0.6, 4),
    line(9, "curl", "dropmitten.example", "paste.dropmitten.example", "198.51.100.223", Kind::Web, Wire::Tls, 48_000, 0.02, 600),
    line(10, "git", "Forgehall", "git.forgehall.example", "203.0.113.220", Kind::Sync, Wire::Tls, 310_000, 2.0, 300),
    line(12, "glidepath", "Northmodel", "screen.northmodel.example", "203.0.113.211", Kind::Ai, Wire::Tls, 5_200_000, 0.3, 6),
    line(11, "tinkerbyte", "Tinkerbyte", "models.tinkerbyte.example", "203.0.113.230", Kind::Updates, Wire::Tls, 512_000, 30.0, 900),
    Line { port: 9443, basis: Basis::Address, ..line(6, "Skydoodle Helper", "192.0.2.77", "", "192.0.2.77", Kind::Encrypted, Wire::Other, 41_000, 0.2, 45) },
];

const OWNED: [(&str, &str); 14] = [
    ("northmodel.example", "Northmodel"),
    ("forgehall.example", "Forgehall"),
    ("tinkerbyte.example", "Tinkerbyte"),
    ("marlnote.example", "Marlnote"),
    ("clicktapir.example", "Clicktapir"),
    ("stackpelican.example", "Stackpelican"),
    ("adwombat.example", "Adwombat"),
    ("newsnewt.example", "Newsnewt"),
    ("codewren.example", "Codewren"),
    ("chirrupy.example", "Chirrupy"),
    ("tonelark.example", "Tonelark"),
    ("pixmoth.example", "Pixmoth"),
    ("fernbrowse.example", "Fernbrowse"),
    ("skydoodle.example", "Skydoodle"),
];

pub fn agents() -> Vec<crate::agents::Agent> {
    serde_json::from_str(
        r#"[{"id":"pairloom","name":"Pairloom","company":"Northmodel","works":"code","names":["pairloom"]},
            {"id":"codewren","name":"Codewren","company":"Codewren","works":"code","bundles":["example.codewren"]},
            {"id":"tinkerbyte","name":"Tinkerbyte","company":"Tinkerbyte","works":"local","names":["tinkerbyte"]},
            {"id":"glidepath","name":"Glidepath","company":"Northmodel","works":"chat","names":["glidepath"],"operates":true}]"#,
    )
    .expect("demo agents")
}

pub fn installers() -> Vec<crate::installs::Tool> {
    serde_json::from_str(
        r#"[{"id":"packhouse","name":"Packhouse","names":["packhouse"],"verbs":["install","add"],"registries":["registry.packhouse.example"]},
            {"id":"wheelyard","name":"Wheelyard","names":["wheelyard"],"verbs":["install"],"registries":["pkgs.wheelyard.example"]},
            {"id":"kegworks","name":"Kegworks","names":["kegworks"],"verbs":["install"],"registries":["bottles.kegworks.example"]}]"#,
    )
    .expect("demo installers")
}

pub fn service(host: &str) -> Option<(&'static str, Kind)> {
    if !on() {
        return None;
    }
    let company = OWNED.iter().find(|(end, _)| host == *end || host.ends_with(&format!(".{end}")))?.1;
    let kind = LINES.iter().find(|l| l.host == host).map(|l| l.kind).unwrap_or(Kind::Web);
    Some((company, kind))
}

fn info(m: &Maker) -> AppInfo {
    AppInfo {
        id: m.id.into(),
        name: m.name.into(),
        class: m.class,
        path: m.path.into(),
        bundle_id: (m.class == AppClass::App).then(|| m.id.into()),
        via: (!m.via.is_empty()).then(|| m.via.into()),
        signer: if m.signer.is_empty() { Signer::Unsigned } else { Signer::Team(m.signer.into()) },
        agent: (!m.agent.is_empty()).then(|| m.agent.into()),
    }
}

pub fn app_of(pid: i32) -> Option<AppInfo> {
    let at = usize::try_from(pid - FIRST_PID).ok().filter(|_| on())?;
    APPS.get(LINES.get(at)?.app).map(info)
}

pub fn opens(path: &str) -> bool {
    on() && APPS.iter().any(|a| a.path == path && a.class == AppClass::App)
}

fn noise(seed: i64) -> f64 {
    let mut x = (seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    (x % 10_000) as f64 / 10_000.0
}

fn bucket(l: &Line, hour: i64) -> Bucket {
    Bucket {
        hour,
        app: APPS[l.app].id.into(),
        process: l.process.into(),
        company: l.company.into(),
        host: l.host.into(),
        likely: String::new(),
        address: l.address.into(),
        port: l.port,
        udp: l.udp,
        kind: l.kind,
        basis: l.basis,
        wire: l.wire,
        lan: false,
    }
}

pub fn seed(store: &mut Store, icons: &Path, at: i64) -> Result<()> {
    for m in &APPS {
        store.save_app(&info(m))?;
        if !m.icon.is_empty() {
            std::fs::write(crate::apps::icon_path(icons, m.id), m.icon)?;
        }
    }
    if store.note::<bool>("demo").unwrap_or(false) {
        return Ok(());
    }
    store.set_note("demo", &true)?;
    let mut seen: HashMap<(i64, crate::agents::Seen), i64> = HashMap::new();
    let mut saw = |back: i64, agent: &str, access: crate::agents::Access, what: &str, times: i64| {
        if times > 0 {
            seen.insert((at / 3600 - back, crate::agents::Seen { agent: agent.into(), access, what: what.into() }), times);
        }
    };
    for back in 0..24i64 {
        let busy = 1 + (back * 7) % 5;
        let quiet = (back + 2) % 6;
        for (what, times) in [("git", 3 * busy), ("zsh", 4 * busy), ("node · build.js", busy), ("curl", busy / 2)] {
            saw(back, "pairloom", crate::agents::Access::Program, what, times);
        }
        for (what, times) in [("git", quiet), ("rg", 2 * quiet)] {
            saw(back, "codewren", crate::agents::Access::Program, what, times);
        }
    }
    for (agent, name, back) in [("pairloom", "Pairloom", 1), ("pairloom", "Pairloom", 9), ("codewren", "Codewren", 5), ("tinkerbyte", "Tinkerbyte", 11), ("glidepath", "Glidepath", 2), ("glidepath", "Glidepath", 7)] {
        saw(back, agent, crate::agents::Access::Started, name, 1);
    }
    store.add_agent_counts(&seen)?;
    let ran: [(&str, &str, i64, i64, Option<&str>, &[(&str, &str, i64, i64)]); 5] = [
        ("packhouse", "install", 40 * 60, 48, Some("pairloom"), &[("registry.packhouse.example", "Packhouse", 212_000, 38_100_000), ("stats.leftpadder.example", "", 1_100, 300), ("hooks.chatterbox.example", "Chatterbox", 6_200, 500), ("203.0.113.77", "", 900, 2_400)]),
        ("wheelyard", "install", 3 * 3600, 21, None, &[("pkgs.wheelyard.example", "Wheelyard", 48_000, 9_600_000)]),
        ("kegworks", "install", 5 * 3600 + 700, 95, Some("codewren"), &[("bottles.kegworks.example", "Kegworks", 31_000, 21_400_000), ("git.forgehall.example", "Forgehall", 14_000, 3_300_000)]),
        ("packhouse", "add", 9 * 3600 + 300, 7, Some("pairloom"), &[("registry.packhouse.example", "Packhouse", 9_000, 410_000)]),
        ("packhouse", "install", 20 * 3600, 33, None, &[]),
    ];
    let mut went: HashMap<(i64, String, String), Amount> = HashMap::new();
    let mut ended: Vec<(i64, i64)> = vec![];
    for (n, (tool, verb, back, took, agent, sends)) in ran.iter().enumerate() {
        let id = store.start_install(&crate::installs::Command { tool: tool.to_string(), verb: verb.to_string() }, at - back, 5000 + n as i32, *agent)?;
        ended.push((id, at - back + took));
        for (server, company, sent, received) in sends.iter() {
            went.insert((id, server.to_string(), company.to_string()), Amount { sent: *sent, received: *received, connections: 1 });
        }
    }
    store.add_install_sends(&went)?;
    for (id, end) in ended {
        store.end_installs(&[id], end)?;
    }
    store.beat(at - 30 * 3600, at - 4 * 3600)?;
    store.beat(at - 4 * 3600 + 1500, at)?;
    let mut traffic: HashMap<Bucket, Amount> = HashMap::new();
    let mut pulses: HashMap<(i64, String), i64> = HashMap::new();
    let mut sends: Vec<Send> = vec![];
    for (i, l) in LINES.iter().enumerate() {
        let rare = l.app == 6 || l.app == 7;
        for minute in (0..24 * 60i64).rev() {
            let when = at - minute * 60;
            let awake = 0.25 + 0.75 * ((minute as f64 / 260.0 + i as f64).sin().abs());
            let gap = (l.every / 2).max(1) * if rare { 3 } else { 1 };
            if (when / 60 + i as i64) % gap != 0 || (rare && minute > 9 * 60) {
                continue;
            }
            let share = l.hourly as f64 * gap as f64 / 60.0;
            let sent = (share * awake * (0.4 + 1.2 * noise(when + i as i64 * 977))) as i64 + 90;
            let received = (sent as f64 * l.back) as i64 + 40;
            *traffic.entry(bucket(l, when / 3600)).or_default() += Amount { sent, received, connections: 1 };
            *pulses.entry((when / 60, APPS[l.app].id.to_string())).or_default() += sent;
            sends.push(Send {
                at: when - (noise(when * 3 + i as i64) * 50.0) as i64,
                app: APPS[l.app].id.into(),
                process: l.process.into(),
                company: l.company.into(),
                host: l.host.into(),
                likely: String::new(),
                address: l.address.into(),
                port: l.port,
                udp: l.udp,
                kind: l.kind,
                basis: l.basis,
                wire: l.wire,
                sent,
                received,
            });
        }
    }
    for day in 1..24i64 {
        let busy = 0.35 + 0.65 * noise(day * 7919);
        for (i, l) in LINES.iter().enumerate() {
            for h in [9i64, 13, 17, 21] {
                let hour = at / 3600 - day * 24 - h % 24;
                let sent = (l.hourly as f64 * busy * (0.5 + noise(hour + i as i64))) as i64;
                *traffic.entry(bucket(l, hour)).or_default() += Amount { sent, received: (sent as f64 * l.back) as i64, connections: 3 };
            }
        }
    }
    sends.sort_by_key(|s| s.at);
    store.add_traffic(&traffic, &pulses, &sends)?;
    store.set_note("plan_gb", &250i64)?;
    store.set_note("plan_day", &1i8)?;
    let mut blocks = crate::blocks::Blocks::default();
    blocks.toggle(crate::blocks::Block::Company("Adwombat".into()));
    blocks.save_as("Focus");
    blocks.toggle(crate::blocks::Block::Server("in.dropmitten.example".into()));
    blocks.toggle(crate::blocks::Block::List("trackers".into()));
    blocks.save_as("Everyday");
    store.set_note("blocks", &blocks)?;
    store.watch("away", &(at - 5 * 3600).to_string(), &(at - 3 * 3600 + 600), at - 3 * 3600)?;
    store.watch("outage", &(at - 26 * 3600).to_string(), &(at - 26 * 3600 + 340), at - 26 * 3600)?;
    store.watch("outage", &(at - 3 * 86400).to_string(), &(at - 3 * 86400 + 95), at - 3 * 86400)?;
    for (app, host, company, what, place, yours, encrypted) in [
        (6, "feed.oldskies.example", "oldskies.example", What::Location, "lat, lon", false, false),
        (6, "feed.oldskies.example", "oldskies.example", What::DeviceId, "install_id", false, false),
        (0, "events.clicktapir.example", "Clicktapir", What::Events, "events", false, true),
        (0, "events.clicktapir.example", "Clicktapir", What::DeviceId, "device.id", true, true),
        (2, "api.codewren.example", "Codewren", What::Prompt, "messages", false, true),
        (2, "api.codewren.example", "Codewren", What::Code, "files[].text", false, true),
    ] {
        store.add_finding(&Finding {
            at: at - 900,
            app: APPS[app].id.into(),
            host: host.into(),
            company: company.into(),
            what: what.id(),
            place: place.into(),
            yours,
            encrypted,
            times: 6,
        })?;
    }
    Ok(())
}

pub fn requests(ledger: &mut Ledger, at: i64) {
    let found = |list: &[(What, &str, bool)]| list.iter().map(|(what, place, yours)| Found { what: *what, place: place.to_string(), yours: *yours }).collect::<Vec<_>>();
    let rows = [
        (2, "api.codewren.example", "POST", "/v1/answers", 48_210u64, found(&[(What::Prompt, "messages", false), (What::Code, "files[0].text", false), (What::FilePath, "files[0].path", true)]), "{\n  \"messages\": [\n    { \"role\": \"user\", \"content\": \"Why does the total come out wrong?\" }\n  ],\n  \"files\": [\n    { \"path\": \"~/projects/lemonade/total.py\", \"text\": \"def total(cups): return cups * 2\" }\n  ]\n}"),
        (0, "events.clicktapir.example", "POST", "/track", 2_140, found(&[(What::Events, "events", false), (What::DeviceId, "device.id", true), (What::SystemDetails, "device.os", true)]), "{\n  \"events\": [ { \"name\": \"note_opened\" }, { \"name\": \"note_pinned\" } ],\n  \"device\": { \"id\": \"(hidden)\", \"os\": \"macOS\" }\n}"),
        (6, "feed.oldskies.example", "GET", "/now", 612, found(&[(What::Location, "lat, lon", false)]), "lat: 40.0\nlon: -100.0"),
        (3, "chat.chirrupy.example", "POST", "/send", 934, found(&[(What::Token, "authorization", false)]), "{ \"to\": \"room-7\", \"text\": \"Lunch at noon?\" }"),
        (5, "backup.stackpelican.example", "PUT", "/photos/2291", 3_820_000, found(&[(What::Media, "body", false)]), "(image)"),
        (4, "stream.tonelark.example", "GET", "/next", 420, vec![], ""),
    ];
    for (i, (app, host, method, path, bytes, found, preview)) in rows.into_iter().enumerate().rev() {
        ledger.requests.push_front(ReadRequest {
            at: at - 14 * i as i64 - 3,
            app: APPS[app].id.into(),
            host: host.into(),
            method: method.into(),
            path: path.into(),
            bytes,
            whole: true,
            found,
            preview: preview.into(),
        });
    }
}

fn ports(second: i64, up: u64, down: u64) -> Vec<Reading> {
    let at = second as f64;
    let count = second as u64;
    let plain = |id: &str, name: &str, detail: &str, group: Group, on: bool| Reading {
        id: id.into(),
        name: name.into(),
        detail: detail.into(),
        group,
        on,
        unit: None,
        into: None,
        out: None,
        in_users: vec![],
        out_users: vec![],
        at,
    };
    let packets = |bytes: u64| Way { bytes: bytes + bytes / 900 * 66, units: bytes / 900 };
    let frames = count * 48_000;
    let sound = |id: &str, name: &str, channels: u64, input: bool, on: bool, user: i32| {
        let way = Way { bytes: if on { frames * 4 * channels } else { 0 }, units: if on { frames } else { 0 } };
        Reading {
            unit: Some(Unit::Samples),
            into: input.then_some(way),
            out: (!input).then_some(way),
            in_users: if input && on { vec![FIRST_PID + user] } else { vec![] },
            out_users: if !input && on { vec![FIRST_PID + user] } else { vec![] },
            ..plain(id, name, &format!("48 kHz, 32-bit, {}", if channels == 1 { "1 channel" } else { "2 channels" }), Group::Sound, on)
        }
    };
    let disk = |n: i64| (count * 2_600_000) + (noise(second * n) * 5_000_000.0) as u64;
    vec![
        Reading { unit: Some(Unit::Packets), into: Some(packets(down)), out: Some(packets(up)), ..plain("link:en0", "Wi-Fi", "en0", Group::Network, true) },
        sound("sound:out:jack", "Headphone jack", 2, false, true, 10),
        sound("sound:in:mic", "Built-in mic", 1, true, true, 8),
        sound("sound:out:speakers", "Built-in speakers", 2, false, false, 10),
        Reading {
            unit: Some(Unit::Transfers),
            into: Some(Way { bytes: disk(3), units: count * 44 }),
            out: Some(Way { bytes: disk(7) / 3, units: count * 19 }),
            ..plain("disk:1", "Internal disk", "", Group::Storage, true)
        },
        plain("camera:1", "Camera", "Off", Group::Camera, false),
        plain("socket:USB-C:1", "USB-C port 1", "Plugged in, carrying a display", Group::Socket, true),
        plain("socket:USB-C:2", "USB-C port 2", "Nothing plugged in", Group::Socket, false),
        plain("socket:USB-C:3", "USB-C port 3", "Nothing plugged in", Group::Socket, false),
        plain("socket:HDMI:1", "HDMI", "Nothing plugged in", Group::Socket, false),
        plain("socket:MagSafe:1", "MagSafe 3", "Plugged in, power only", Group::Socket, true),
    ]
}

pub fn stream(sender: flume::Sender<Signal>) {
    let _ = sender.send(Signal::NamesOn);
    std::thread::spawn(move || {
        let mut sent = [0u64; LINES.len()];
        let mut got = [0u64; LINES.len()];
        for second in 0i64.. {
            for (i, l) in LINES.iter().enumerate() {
                let local = format!("192.0.2.10:{}", 50_000 + i).parse().ok();
                let Ok(remote) = format!("{}:{}", l.address, l.port).parse() else { continue };
                if second == 0 {
                    let host = (!l.host.is_empty()).then(|| l.host.to_string());
                    let _ = sender.send(Signal::Named(Named { local_port: 50_000 + i as u16, remote, udp: l.udp, host, wire: l.wire }));
                }
                let wave = 0.55 + 0.45 * ((second as f64 / (9.0 + i as f64 * 2.3)) + i as f64 * 1.7).sin();
                let beat = 0.5 + 0.5 * (second as f64 * std::f64::consts::TAU / l.every.clamp(8, 24) as f64 + i as f64 * 0.9).sin();
                let up = l.hourly as f64 / 900.0 * wave * (0.45 + 0.55 * beat) * (0.9 + 0.2 * noise(second * 31 + i as i64));
                sent[i] += up as u64 + 60;
                got[i] += (up * l.back) as u64 + 30;
                let flow = Flow {
                    key: (9, i as u64),
                    pid: FIRST_PID + i as i32,
                    epid: 0,
                    process: l.process.into(),
                    udp: l.udp,
                    local,
                    remote: Some(remote),
                    loopback: false,
                    link: "en0".into(),
                    sent: sent[i],
                    received: got[i],
                    closed: false,
                };
                if sender.send(Signal::Flow(flow)).is_err() {
                    return;
                }
            }
            let visitor = Flow {
                key: (9, 900),
                pid: FIRST_PID + 11,
                epid: 0,
                process: "Pixmoth".into(),
                udp: false,
                local: "192.0.2.10:7700".parse().ok(),
                remote: "192.168.1.23:61000".parse().ok(),
                loopback: false,
                link: "en0".into(),
                sent: second as u64 * 21_000 + (noise(second) * 9_000.0) as u64,
                received: second as u64 * 900,
                closed: false,
            };
            let _ = sender.send(Signal::Listening(vec![Listener { pid: FIRST_PID + 11, process: "Pixmoth".into(), udp: false, port: 7700, only_here: false }]));
            let _ = sender.send(Signal::Flow(visitor));
            let up = sent.iter().sum::<u64>() + second as u64 * 21_000;
            let down = got.iter().sum::<u64>() + second as u64 * 900;
            let _ = sender.send(Signal::Ports(ports(second, up, down)));
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

pub fn watch(engine: std::sync::Arc<crate::engine::Engine>) {
    use crate::macwatch::{push, Remote, Scope, Startup};
    use crate::netwatch::{Device, Network, Wifi};
    use crate::notices::{Area, Notice};
    use crate::risk::Level;
    let at = crate::engine::now();
    let device = |hw: &str, ip: &str, maker: &str, router: bool, mine: bool, here: bool, first: i64| Device {
        hw: hw.into(),
        ip: ip.into(),
        maker: maker.into(),
        private: crate::netwatch::private(hw),
        router,
        mine,
        here,
        first,
        last: if here { at } else { at - 2 * 86400 },
    };
    let outages = vec![(at - 26 * 3600, at - 26 * 3600 + 340), (at - 3 * 86400, at - 3 * 86400 + 95)];
    engine.set_network(Network {
        checked: at,
        iface: "en0".into(),
        gateway: Some("192.168.50.1".into()),
        router_hw: Some("10:00:5e:aa:01:01".into()),
        seeing: true,
        offline_since: None,
        outages,
        devices: vec![
            device("10:00:5e:aa:00:06", "192.168.50.6", "", false, true, true, at - 40 * 86400),
            device("10:00:5e:aa:01:01", "192.168.50.1", "Lanternbox Networks", true, false, true, at - 40 * 86400),
            device("10:00:5e:aa:02:11", "192.168.50.11", "Pebblecast", false, false, true, at - 30 * 86400),
            device("10:00:5e:aa:02:14", "192.168.50.14", "Inkwell Printing", false, false, true, at - 30 * 86400),
            device("1a:2b:3c:4d:5e:60", "192.168.50.22", "", false, false, true, at - 3 * 3600),
            device("1a:2b:3c:4d:5e:61", "192.168.50.23", "", false, false, true, at - 12 * 86400),
            device("10:00:5e:aa:02:30", "192.168.50.30", "Glowmoss Home", false, false, false, at - 20 * 86400),
        ],
        dns: vec!["192.168.50.1".into()],
        proxies: vec![],
        hosts: 0,
        wifi: Wifi { on: true, security: "WPA3 Personal".into(), weak: false, profile: "demo".into(), familiar: Some(true) },
    });
    for n in [
        Notice::new("demo:device", Area::Network, Level::Note, "A device hiding its hardware ID joined your network", "It took the address 192.168.50.22 and answers as 1a:2b:3c:4d:5e:60.", "If you do not recognize it and this is your own network, change the Wi-Fi password.", at - 3 * 3600),
        Notice::new("mac:startup:/Library/LaunchDaemons/example.grabmitten.plist:/private/tmp/grabmitten", Area::Mac, Level::Look, "grabmitten now starts with your Mac", "Runs in the background for the whole Mac, with full rights. It runs /private/tmp/grabmitten, set up in /Library/LaunchDaemons/example.grabmitten.plist.", "If you just installed something, that explains it. If not, delete the file named here and restart.", at - 40 * 60),
        Notice::new("mac:remote:Screen Sharing", Area::Mac, Level::Look, "Screen Sharing turned on", "Others on the network can see and control this screen.", "If you did not turn this on, turn it off in System Settings, General, Sharing, or quit the app.", at - 2 * 86400),
    ] {
        engine.notice(n);
    }
    let startup = vec![
        Startup { path: "/Library/LaunchDaemons/example.grabmitten.plist".into(), label: "example.grabmitten".into(), program: "/private/tmp/grabmitten".into(), scope: Scope::System, stamp: at, first: at - 40 * 60 },
        Startup { path: "/Library/LaunchDaemons/example.codewren.helper.plist".into(), label: "example.codewren.helper".into(), program: "/Library/PrivilegedHelperTools/example.codewren.helper".into(), scope: Scope::System, stamp: at, first: 0 },
        Startup { path: "/Library/LaunchAgents/example.marlnote.sync.plist".into(), label: "example.marlnote.sync".into(), program: "/Applications/Marlnote.app/Contents/MacOS/Marlnote Sync".into(), scope: Scope::Everyone, stamp: at, first: 0 },
        Startup { path: "~/Library/LaunchAgents/example.tonelark.plist".into(), label: "example.tonelark".into(), program: "/Applications/Tonelark.app/Contents/MacOS/Tonelark".into(), scope: Scope::You, stamp: at, first: 0 },
        Startup { path: "~/Library/LaunchAgents/example.skydoodle.widget.plist".into(), label: "example.skydoodle.widget".into(), program: "/Applications/Skydoodle.app/Contents/MacOS/Skydoodle Widget".into(), scope: Scope::You, stamp: at, first: 0 },
    ];
    let remote = vec![
        Remote { name: "Screen Sharing", on: true, how: "Others on the network can see and control this screen".into() },
        Remote { name: "Remote Login", on: false, how: "Others can sign in to this Mac's command line".into() },
        Remote { name: "Remote Management", on: false, how: "An admin tool can manage this Mac from elsewhere".into() },
    ];
    engine.change_mac(|m| {
        m.startup = startup;
        m.remote = remote;
        m.checked = at;
        m.health.memory_total = 24_000_000_000;
        m.health.disk_total = 994_000_000_000;
        m.health.disk_free = 412_000_000_000;
    });
    let weak = std::sync::Arc::downgrade(&engine);
    let _ = std::thread::Builder::new().name("demo-health".into()).spawn(move || {
        let mut t = 0f64;
        while let Some(e) = weak.upgrade() {
            for _ in 0..if t == 0.0 { 120 } else { 1 } {
                t += 1.0;
                let cpu = (22.0 + 14.0 * (t / 9.0).sin() + 10.0 * noise(t as i64)) as f32;
                let gpu = (8.0 + 6.0 * (t / 13.0).cos().abs() + 4.0 * noise(t as i64 + 5)) as f32;
                e.change_mac(|m| {
                    push(&mut m.health.cpu, cpu);
                    push(&mut m.health.memory, 61.0 + (t / 40.0).sin() as f32 * 2.0);
                    push(&mut m.health.gpu, gpu);
                });
            }
            drop(e);
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}
