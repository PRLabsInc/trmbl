use super::parts::bytes;
use super::{Launch, Shell};
use crate::engine::Engine;
use crate::ledger::Live;
use crate::ports::Group;
use gpui::{App, Global, WeakEntity};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, OnceLock};

const ICON: &[u8] = include_bytes!("../../packaging/bar.png");
const QUIT: i32 = 4;
const WORTH: i32 = 100;
const APPS: usize = 5;

pub struct Main(pub WeakEntity<Shell>);

impl Global for Main {}

extern "C" {
    fn oh_bar_start(png: *const u8, len: usize, callback: extern "C" fn(i32));
    fn oh_bar_set(rows: *const std::os::raw::c_char);
    #[cfg(debug_assertions)]
    fn oh_bar_show();
}

fn actions() -> &'static (flume::Sender<i32>, flume::Receiver<i32>) {
    static ACTIONS: OnceLock<(flume::Sender<i32>, flume::Receiver<i32>)> = OnceLock::new();
    ACTIONS.get_or_init(flume::unbounded)
}

extern "C" fn picked(action: i32) {
    let _ = actions().0.send(action);
}

extern "C" fn tapped(_: i32) {
    let _ = actions().0.send(WORTH);
}

fn head(name: &str) -> Value {
    json!({"head": true, "name": name})
}

fn rate(n: u64) -> String {
    match n {
        0 => String::new(),
        n => bytes(n as i64),
    }
}

fn line(name: &str, icon: String, into: u64, out: u64) -> Value {
    json!({"name": name, "icon": icon, "in": rate(into), "out": rate(out)})
}

fn named(live: &Live, id: &str) -> String {
    match live.apps.get(id) {
        Some(a) if a.class == crate::apps::AppClass::System => super::system_name(&a.name).map(str::to_string).unwrap_or_else(|| a.name.clone()),
        Some(a) => a.name.clone(),
        None => id.rsplit('/').next().unwrap_or(id).to_string(),
    }
}

fn picture(live: &Live, icons: &Path, id: &str) -> String {
    use crate::apps::AppClass;
    let special = live.apps.get(id).and_then(|a| match a.class {
        AppClass::App => crate::logos::app(a.bundle_id.as_deref(), true),
        AppClass::System => crate::logos::company("Apple", true),
        AppClass::Tool => crate::logos::tool(&a.name, true),
    });
    if let Some(asset) = special {
        let file = icons.join(format!("bar-{}", asset.replace('/', "-")));
        if !file.exists() {
            if let Ok(Some(bytes)) = gpui::AssetSource::load(&crate::logos::Assets, &asset) {
                let _ = std::fs::write(&file, &bytes);
            }
        }
        if file.exists() {
            return file.display().to_string();
        }
    }
    let file = crate::apps::icon_path(icons, id);
    if file.exists() { file.display().to_string() } else { String::new() }
}

fn tail(line: &std::collections::VecDeque<u64>) -> Vec<u64> {
    line.iter().skip(line.len().saturating_sub(60)).copied().collect()
}

pub fn state(live: &Live, icons: &Path, order: &mut Vec<String>) -> Value {
    let total = |id: &str| live.app_rates.get(id).map(|l| l.iter().map(|(i, o)| i + o).sum::<u64>()).unwrap_or(0);
    order.retain(|id| total(id) > 0);
    let mut others: Vec<&String> = live.app_rates.keys().filter(|id| !order.contains(id) && total(id) > 0).collect();
    others.sort_by(|a, b| total(b).cmp(&total(a)).then(a.cmp(b)));
    for id in others {
        if order.len() < APPS {
            order.push(id.clone());
            continue;
        }
        if let Some(least) = order.iter_mut().min_by_key(|o| total(o)).filter(|o| total(id) > 3 * total(o)) {
            *least = id.clone();
        }
    }
    let mut rows = vec![head("Apps")];
    if order.is_empty() {
        rows.push(line("No app is moving data", String::new(), 0, 0));
    }
    for id in order.iter() {
        let (into, out) = live.app_rates.get(id).map(|l| recent(l.iter().copied())).unwrap_or_default();
        rows.push(line(&named(live, id), picture(live, icons, id), into, out));
    }
    for _ in order.len().max(1)..APPS {
        rows.push(line("", String::new(), 0, 0));
    }
    rows.push(head("Ports"));
    let network: Vec<&crate::ledger::Port> = live.ports.iter().filter(|p| p.reading.group == Group::Network).collect();
    for p in live.ports.iter().filter(|p| p.reading.unit.is_some()) {
        let keep = match p.reading.group {
            Group::Network => p.moving() || p.reading.name == "Wi-Fi" && network.iter().all(|n| !n.moving()),
            Group::Sound => p.reading.on,
            Group::Storage => p.reading.on && p.moving(),
            _ => false,
        };
        if keep {
            rows.push(line(&p.reading.name, String::new(), mean(&p.in_rate), mean(&p.out_rate)));
        }
    }
    let into: Vec<u64> = live.ports.iter().filter(|p| p.reading.group == Group::Network).fold(vec![], |acc, p| add(acc, &tail(&p.in_rate)));
    let out: Vec<u64> = live.ports.iter().filter(|p| p.reading.group == Group::Network).fold(vec![], |acc, p| add(acc, &tail(&p.out_rate)));
    let top = into.iter().chain(out.iter()).copied().max().unwrap_or(0);
    json!({
        "in": format!("{}/s", bytes(mean(&into) as i64)),
        "out": format!("{}/s", bytes(mean(&out) as i64)),
        "in_line": into, "out_line": out, "top": top,
        "rows": rows,
    })
}

fn mean<'a>(line: impl IntoIterator<Item = &'a u64, IntoIter: DoubleEndedIterator>) -> u64 {
    let last: Vec<u64> = line.into_iter().rev().take(3).copied().collect();
    last.iter().sum::<u64>() / last.len().max(1) as u64
}

fn recent(line: impl DoubleEndedIterator<Item = (u64, u64)>) -> (u64, u64) {
    let last: Vec<(u64, u64)> = line.rev().take(3).collect();
    let n = last.len().max(1) as u64;
    (last.iter().map(|x| x.0).sum::<u64>() / n, last.iter().map(|x| x.1).sum::<u64>() / n)
}

fn add(mut acc: Vec<u64>, line: &[u64]) -> Vec<u64> {
    if acc.len() < line.len() {
        let mut grown = vec![0; line.len() - acc.len()];
        grown.extend(acc);
        acc = grown;
    }
    let shift = acc.len() - line.len();
    for (i, v) in line.iter().enumerate() {
        acc[shift + i] += v;
    }
    acc
}

pub fn start(engine: Arc<Engine>, launch: Arc<Launch>, cx: &mut App) {
    crate::cities::warm();
    unsafe { oh_bar_start(ICON.as_ptr(), ICON.len(), picked) };
    #[cfg(debug_assertions)]
    let quiet = crate::demo::on();
    #[cfg(not(debug_assertions))]
    let quiet = false;
    if !quiet {
        crate::notify::start(Arc::downgrade(&engine), tapped);
    }
    let watched = engine.clone();
    cx.spawn(async move |cx| {
        let mut order = vec![];
        let icons = watched.dir.join("icons");
        loop {
            let live = watched.live();
            let text = state(&live, &icons, &mut order).to_string();
            #[cfg(debug_assertions)]
            if let Ok(file) = std::env::var("TRMBL_BAR_DUMP") {
                let _ = std::fs::write(file, &text);
            }
            if let Ok(text) = std::ffi::CString::new(text) {
                unsafe { oh_bar_set(text.as_ptr()) };
            }
            cx.background_executor().timer(std::time::Duration::from_millis(1000)).await;
        }
    })
    .detach();
    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--bar-open") {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(8)).await;
            unsafe { oh_bar_show() };
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        while let Ok(action) = actions().1.recv_async().await {
            let (engine, launch) = (engine.clone(), launch.clone());
            let _ = cx.update(|cx| act(action, engine, launch, cx));
        }
    })
    .detach();
}

fn act(action: i32, engine: Arc<Engine>, launch: Arc<Launch>, cx: &mut App) {
    if action == QUIT {
        cx.quit();
        return;
    }
    let shown = cx.try_global::<Main>().is_some_and(|m| m.0.upgrade().is_some()) && !cx.windows().is_empty();
    if !shown {
        super::open(engine, launch, cx);
    }
    if action == WORTH {
        if let Some(shell) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) {
            shell.update(cx, |s, cx| s.go(super::Page::Risky, cx));
        }
    }
    cx.activate(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn the_panel_keeps_its_size_and_order_while_numbers_change() {
        let mut live = Live::default();
        let mut order = vec![];
        let icons = std::env::temp_dir();
        let count = |v: &Value| v["rows"].as_array().unwrap().len();
        let empty = state(&live, &icons, &mut order);
        assert_eq!(empty["rows"][1]["name"], "No app is moving data");
        for i in 0..9u64 {
            live.app_rates.insert(format!("app{i}"), VecDeque::from(vec![(i * 10, 5)]));
        }
        let first = state(&live, &icons, &mut order);
        assert_eq!(count(&first), count(&empty));
        assert_eq!((first["rows"][1]["name"].as_str(), first["rows"][1]["in"].as_str()), (Some("app8"), Some("80 B")));
        assert_eq!((mean(&[1, 3, 6, 9]), recent([(1, 1), (4, 2), (7, 3), (10, 4)].into_iter())), (6, (7, 3)));
        let held = order.clone();
        live.app_rates.insert("app3".into(), VecDeque::from(vec![(99, 5)]));
        state(&live, &icons, &mut order);
        assert_eq!(order, held);
        live.app_rates.insert("app0".into(), VecDeque::from(vec![(9000, 0)]));
        let later = state(&live, &icons, &mut order);
        assert!(order.contains(&"app0".to_string()) && order.len() == APPS);
        let row = later["rows"].as_array().unwrap().iter().find(|r| r["name"] == "app0").unwrap();
        assert_eq!((row["in"].as_str(), row["out"].as_str()), (Some("9.0 KB"), Some("")));
        assert_eq!(add(vec![1, 2], &[5, 5, 5]), vec![5, 6, 7]);
    }
}
