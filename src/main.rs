mod agents;
mod installs;
mod apps;
mod blocks;
mod fixes;
mod capture;
mod cities;
mod classify;
#[cfg(debug_assertions)]
mod demo;
mod engine;
mod geo;
mod inspect;
mod kinds;
mod ledger;
mod login;
mod owners;
mod ports;
mod logos;
mod mac;
mod macwatch;
mod netwatch;
mod notices;
mod notify;
mod risk;
mod relay;
mod store;
mod ui;
mod tor;
mod update;
mod usage;
mod vault;
mod vpn;


pub fn version() -> String {
    format!("{} (build {})", env!("CARGO_PKG_VERSION"), env!("TRMBL_BUILD"))
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match mode.as_str() {
        "--relay" => relay::run(),
        "--watch" => watch(),
        "--finish-update" => update::finish(),
        #[cfg(debug_assertions)]
        "--publish" => update::publish(),
        #[cfg(debug_assertions)]
        "--make-key" => update::make_key(),
        "--version" => println!("trmbl {}", version()),
        _ => app(),
    }
}

fn app() {
    if !engine::claim_app() {
        eprintln!("trmbl could not set up its window.");
        std::process::exit(1);
    }
    let dir = store::data_dir();
    if let Err(e) = store::prepare_dir(&dir) {
        engine::alert("trmbl could not start", &format!("It cannot use {}. {e}", dir.display()));
        std::process::exit(1);
    }
    let Some(_lock) = only_one(&dir) else {
        eprintln!("trmbl is already running.");
        return;
    };
    let (helper, reports) = match engine::Helper::spawn() {
        Ok(pair) => pair,
        Err(e) => {
            engine::alert("trmbl could not start", &format!("Its helper did not open. {e}"));
            std::process::exit(1);
        }
    };
    let sealed = engine::seal();
    match engine::Engine::start(helper, reports, sealed) {
        Ok(engine) => ui::run(engine),
        Err(e) => {
            engine::alert("trmbl could not start", &e.to_string());
            std::process::exit(1);
        }
    }
}

fn only_one(dir: &std::path::Path) -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("running.lock")).ok()?;
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(file)
}

fn watch() {
    let seconds: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(10);
    let (helper, reports) = engine::Helper::spawn().expect("helper");
    let sealed = engine::seal();
    println!("sealed: {sealed}, blocked by macOS: {}", engine::sealed_for_real());
    let engine = engine::Engine::start(helper, reports, sealed).expect("engine");
    if std::env::args().any(|a| a == "--read") {
        engine.start_reading();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        println!("{:?}", engine.live().reading);
    }
    std::thread::sleep(std::time::Duration::from_secs(seconds));
    let live = engine.live();
    let rows = engine.store.lock().unwrap().traffic_since(0).unwrap();
    let mut rows: Vec<_> = rows.into_iter().filter(|(b, _)| !b.lan).collect();
    rows.sort_by_key(|(_, a)| std::cmp::Reverse(a.sent));
    for (b, a) in rows.iter().take(40) {
        let app = live.apps.get(&b.app).map(|x| format!("{} [{}]{}", x.name, x.class.id(), x.via.as_ref().map(|v| format!(" via {v}")).unwrap_or_default())).unwrap_or(b.app.clone());
        println!("{:<44} {:>9}  {:<28} {:<24} {}", app, a.sent, b.kind.label(), format!("{} {} {}:{} {}", b.company, b.server(), b.address, b.port, b.process), b.basis.id());
    }
    for f in engine.store.lock().unwrap().findings().unwrap() {
        println!("FOUND {} {} {} {} in {} yours={} x{}", f.app, f.host, f.company, f.what, f.place, f.yours, f.times);
    }
    for port in live.ports.iter().filter(|p| p.total_in.bytes + p.total_out.bytes > 0) {
        println!("PORT {:<28} raw in {} out {} in {:>10} ({} units) out {:>10} ({} units) tied to apps: in {} out {}", port.reading.name, port.reading.into.unwrap_or_default().bytes, port.reading.out.unwrap_or_default().bytes, port.total_in.bytes, port.total_in.units, port.total_out.bytes, port.total_out.units, port.seen_received, port.seen_sent);
    }
    let loose = live.doors.iter().filter(|(d, _)| d.link.is_empty()).fold((0, 0), |a, (_, s)| (a.0 + s.received, a.1 + s.sent));
    println!("DOORS {} with no port named: in {} out {}", live.doors.len(), loose.0, loose.1);
    println!("own internet bytes: {}", live.own_internet_sent);
    std::process::exit(0);
}
