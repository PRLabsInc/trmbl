mod about;
mod bar;
mod blocking;
mod fixing;
mod chart;
mod map;
mod pages;
mod ports;
mod parts;
mod setup;
mod theme;
mod watch;

use crate::apps::{AppClass, AppInfo};
use crate::engine::{now, Engine};
use crate::ledger::{Going, Live, ReadRequest, Reading};
use crate::risk::{self, Level, Server};
use crate::store::{Amount, Bucket, Finding, Send};
use gpui::prelude::*;
use gpui::{ClipboardItem, Div, Stateful, 
    actions, div, point, px, size, AnyElement, App, Application, Bounds, Context, Entity, FocusHandle, FontWeight, KeyBinding, Menu,
    MenuItem, Render, SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, IconName, Root, Sizable};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use theme::Palette;

actions!(trmbl, [Quit, CloseWindow, ShowNow, ShowPorts, ShowApps, ShowCompanies, ShowServers, ShowRisky, ShowSends, ShowContents, ShowSettings, ShowAbout, Hide]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Now,
    Ports,
    Apps,
    Agents,
    Installs,
    Companies,
    Servers,
    Network,
    Mac,
    Risky,
    Sends,
    Blocked,
    Contents,
    Settings,
    About,
}

impl Page {
    const ALL: [Page; 15] = [
        Page::Now, Page::Ports, Page::Apps, Page::Agents, Page::Installs, Page::Companies, Page::Servers, Page::Network, Page::Mac, Page::Risky, Page::Sends, Page::Blocked, Page::Contents, Page::Settings, Page::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Page::Now => "Right now",
            Page::Ports => "Ports",
            Page::Apps => "Apps",
            Page::Agents => "AI agents",
            Page::Installs => "Installs",
            Page::Companies => "Companies",
            Page::Servers => "Servers",
            Page::Network => "Your network",
            Page::Mac => "This Mac",
            Page::Risky => "Worth a look",
            Page::Sends => "Every send",
            Page::Blocked => "Firewall",
            Page::Contents => "Look inside",
            Page::Settings => "Settings",
            Page::About => "About",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Page::Now => IconName::LayoutDashboard,
            Page::Ports => IconName::ChartPie,
            Page::Apps => IconName::GalleryVerticalEnd,
            Page::Agents => IconName::Bot,
            Page::Installs => IconName::Inbox,
            Page::Companies => IconName::Building2,
            Page::Servers => IconName::Globe,
            Page::Network => IconName::Map,
            Page::Mac => IconName::Inspector,
            Page::Risky => IconName::TriangleAlert,
            Page::Sends => IconName::ArrowUp,
            Page::Blocked => IconName::CircleX,
            Page::Contents => IconName::Eye,
            Page::Settings => IconName::Settings,
            Page::About => IconName::Info,
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Page::ALL.into_iter().find(|p| format!("{p:?}").eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Plain,
    Trackers,
    NoOwner,
    Hops,
    New,
}

impl Filter {
    const ALL: [Filter; 6] = [Filter::All, Filter::Plain, Filter::Trackers, Filter::NoOwner, Filter::Hops, Filter::New];

    fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Plain => "Not encrypted",
            Filter::Trackers => "Trackers and ads",
            Filter::NoOwner => "No listed owner",
            Filter::Hops => "VPN, proxy or Tor",
            Filter::New => "New today",
        }
    }

    fn keeps(self, s: &Server) -> bool {
        use crate::kinds::Kind;
        match self {
            Filter::All => true,
            Filter::Plain => s.open(),
            Filter::Trackers => s.kinds.contains(&Kind::Ads) || s.kinds.contains(&Kind::Analytics),
            Filter::NoOwner => s.network.is_none() && !s.addresses.is_empty(),
            Filter::Hops => s.hop.as_ref().is_some_and(|h| h.0 != crate::vpn::Hop::Rented),
            Filter::New => s.reasons.iter().any(|r| r.title == "New today"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Watch {
    App { id: String, path: String, name: String },
    Browser(&'static str),
    Terminal,
}

#[derive(Default, Clone)]
struct Loaded {
    traffic: Vec<(Bucket, Amount)>,
    pulses: Vec<(i64, String, i64)>,
    findings: Vec<Finding>,
    sends: Vec<Send>,
    servers: Vec<Server>,
    plan: crate::usage::Plan,
    month: crate::usage::Month,
    away: Option<crate::usage::Away>,
    days: Vec<(i64, i64)>,
    agent_counts: Vec<(i64, crate::agents::Seen, i64)>,
    lists: crate::blocks::Cover,
    installs: Vec<crate::installs::Install>,
    agent_hours: Vec<(i64, String, i64)>,
    spans: Vec<(i64, i64)>,
}

fn load(engine: &Engine, range: Range, apps: &HashMap<String, AppInfo>, names_on: bool) -> Loaded {
    let Ok(store) = engine.store.lock() else { return Loaded::default() };
    let at = now();
    let since = range.since(at);
    let until = range.until();
    let traffic = store.traffic_in(since / 3600, if until == i64::MAX { until } else { until / 3600 }).unwrap_or_default();
    let mut pulses = store.pulses_since(since.max(at - 7 * 86400) / 60).unwrap_or_default();
    pulses.retain(|p| p.0 * 60 < until);
    let findings = store.findings().unwrap_or_default();
    let sends = store.sends_in(since, until, 20_000).unwrap_or_default();
    let tz = jiff::tz::TimeZone::system();
    let mut days: Vec<(i64, i64)> = vec![];
    for (hour, sent, _) in store.used_by_day((pages::midnight(at, &tz) - 29 * 86400) / 3600).unwrap_or_default() {
        let day = pages::midnight(hour * 3600, &tz);
        match days.last_mut() {
            Some(last) if last.0 == day => last.1 += sent,
            _ => days.push((day, sent)),
        }
    }
    let agents_from = (since / 3600).min(at / 3600 - 23);
    let agents_until = if until == i64::MAX { until } else { until / 3600 };
    let agent_counts = store.agent_counts_in(agents_from, agents_until).unwrap_or_default();
    let agent_hours = store.connections_by_hour(agents_from, agents_until).unwrap_or_default();
    let spans = store.spans().unwrap_or_default();
    let first = store.first_seen().unwrap_or_default();
    let okay = store.okayed().unwrap_or_default();
    let plan = crate::usage::plan(&store);
    let month = if plan.gb > 0 { crate::usage::month(&store, &plan, at) } else { Default::default() };
    let away = crate::usage::last_away(&store, at);
    let lists = store.list_cover().unwrap_or_default();
    let installs = store.installs_in(agents_from * 3600, until).unwrap_or_default();
    drop(store);
    #[allow(unused_mut)]
    let mut servers = risk::servers(&risk::Evidence {
        traffic: &traffic, sends: &sends, findings: &findings, apps, first: &first, okay: &okay, names_on, now: at,
    });
    #[cfg(debug_assertions)]
    if crate::demo::on() {
        crate::demo::places(&mut servers);
    }
    Loaded { traffic, pulses, findings, sends, servers, plan, month, away, days, agent_counts, agent_hours, spans, lists, installs }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Hour,
    Today,
    Week,
    All,
    Day(i64),
}

impl Range {
    const ALL: [Range; 4] = [Range::Hour, Range::Today, Range::Week, Range::All];

    fn label(self) -> &'static str {
        match self {
            Range::Hour => "This hour",
            Range::Today => "Today",
            Range::Week => "7 days",
            Range::All => "All",
            Range::Day(_) => "That day",
        }
    }

    fn phrase(self) -> String {
        match self {
            Range::Hour => "this hour".into(),
            Range::Today => "today".into(),
            Range::Week => "in the last 7 days".into(),
            Range::All => "since trmbl started watching".into(),
            Range::Day(start) => format!("on {}", pages::day_name(start)),
        }
    }

    fn until(self) -> i64 {
        match self {
            Range::Day(start) => start + 86400,
            _ => i64::MAX,
        }
    }

    fn since(self, now: i64) -> i64 {
        match self {
            Range::Hour => now - now % 3600,
            Range::Today => pages::midnight(now, &jiff::tz::TimeZone::system()),
            Range::Week => now - 7 * 86400,
            Range::All => 0,
            Range::Day(start) => start,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Traffic,
    Everything,
}

struct Seen {
    going: Going,
    at: i64,
}

struct Fields {
    search: Entity<InputState>,
    profile: Entity<InputState>,
}

pub struct Shell {
    engine: Arc<Engine>,
    page: Page,
    range: Range,
    app: Option<String>,
    agent: Option<String>,
    company: Option<String>,
    server: Option<String>,
    request: Option<usize>,
    filter: Filter,
    country: Option<&'static str>,
    map_hover: Option<&'static str>,
    map_city: Option<String>,
    hits: HashMap<String, (std::time::Instant, std::time::Instant)>,
    map_at: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    ask: Option<Watch>,
    queued: Option<Watch>,
    port: Option<String>,
    setup: bool,
    update: crate::update::State,
    updating: bool,
    beats: u64,
    auto_update: bool,
    asked_stage: Option<u64>,
    checking: Option<u64>,
    seen_fetch: u64,
    installed: Option<crate::update::Outcome>,
    confirm: Option<Confirm>,
    blocks: crate::blocks::Blocks,
    block_ask: Option<crate::blocks::Block>,
    block_note: Option<String>,
    fix_ask: Option<String>,
    fix_note: Option<(String, String)>,
    live: Live,
    seen: Vec<Seen>,
    data: Loaded,
    requests: Vec<ReadRequest>,
    loading: bool,
    keep_days: i64,
    tell: crate::notify::Tell,
    tell_ok: Option<bool>,
    exported: Option<String>,
    loaded: Option<(u64, Range)>,
    notice: Option<SharedString>,
    copied: Option<(&'static str, u64)>,
    fields: Fields,
    focus: FocusHandle,
    forced: Option<bool>,
    proof: bool,
    slots: chart::Slots,
    hover: Option<f32>,
    plot: std::rc::Rc<std::cell::Cell<Bounds<gpui::Pixels>>>,
    awake: bool,
    peek: bool,
    still: bool,
    p: Palette,
}

impl Shell {
    fn new(engine: Arc<Engine>, launch: &Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |hint: &str| {
            let hint = hint.to_string();
            cx.new(|cx| InputState::new(window, cx).placeholder(hint))
        };
        let fields = Fields {
            search: field("Find"),
            profile: field("Name, like Work"),
        };
        cx.subscribe(&fields.search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1000)).await;
            if this.update(cx, |shell: &mut Shell, cx| shell.beat(cx)).is_err() {
                return;
            }
        })
        .detach();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(66)).await;
            let alive = this.update(cx, |s: &mut Shell, cx| {
                let glowing = matches!(s.page, Page::Sends | Page::Servers) && s.glowing();
                if (matches!(s.page, Page::Now | Page::Ports) || glowing) && s.awake && !s.still {
                    cx.notify();
                }
            });
            if alive.is_err() {
                return;
            }
        })
        .detach();
        let proof = engine.sealed && crate::engine::sealed_for_real();
        let mut shell = Self {
            live: engine.live(),
            engine,
            page: launch.page,
            range: Range::Today,
            app: launch.app.clone(),
            agent: launch.agent.clone(),
            company: launch.company.clone(),
            server: launch.server.clone(),
            request: None,
            filter: Filter::All,
            country: None,
            map_hover: None,
            map_city: None,
            hits: HashMap::new(),
            map_at: Default::default(),
            ask: None,
            queued: None,
            port: launch.port.clone(),
            setup: launch.setup,
            update: crate::update::check(),
            updating: false,
            beats: 0,
            auto_update: true,
            asked_stage: None,
            checking: None,
            seen_fetch: 0,
            installed: {
                let last = crate::update::outcome();
                if last.as_ref().is_some_and(|o| o.ok) {
                    crate::update::forget_outcome();
                }
                last
            },
            confirm: None,
            blocks: Default::default(),
            block_ask: None,
            block_note: None,
            fix_ask: None,
            fix_note: None,
            seen: vec![],
            data: Loaded::default(),
            requests: vec![],
            loading: false,
            keep_days: 30,
            tell: crate::notify::Tell::All,
            tell_ok: None,
            exported: None,
            loaded: None,
            notice: None,
            copied: None,
            fields,
            focus: cx.focus_handle(),
            forced: launch.dark,
            proof,
            slots: Default::default(),
            hover: None,
            plot: Default::default(),
            awake: true,
            peek: launch.peek,
            still: unsafe { oh_reduce_motion() } != 0,
            p: theme::palette(false),
        };
        shell.reload();
        shell.reload_private();
        if !launch.peek {
            let done = shell.engine.store.lock().ok().and_then(|s| s.note::<bool>("setup_done")).unwrap_or(false) || crate::relay::allowed_already();
            shell.setup = !done;
        }
        shell
    }

    fn beat(&mut self, cx: &mut Context<Self>) {
        self.live = self.engine.live();
        self.beats += 1;
        self.note_hits();
        if self.auto_update && self.beats % 14_400 == 5 {
            self.engine.fetch_updates();
        }
        if self.live.fetched != self.seen_fetch {
            self.seen_fetch = self.live.fetched;
            self.checking = None;
            self.update = crate::update::check();
        }
        if self.checking.is_some_and(|began| self.beats > began + 60) {
            self.checking = None;
        }
        if self.beats.is_multiple_of(30) && !self.updating {
            self.update = crate::update::check();
        }
        if let crate::update::State::Ready(r) = &self.update {
            if self.auto_update && self.asked_stage != Some(r.build) {
                self.asked_stage = Some(r.build);
                self.engine.stage();
            }
        }
        if self.updating {
            match self.live.closing {
                Some(true) => cx.quit(),
                Some(false) => {
                    self.updating = false;
                    self.update = crate::update::check();
                }
                None => {}
            }
        }
        self.slots.update(&self.live.by_app);
        let at = now();
        for going in self.live.going.clone() {
            match self.seen.iter_mut().find(|s| s.going.app == going.app && s.going.server == going.server && s.going.kind == going.kind) {
                Some(s) => *s = Seen { going, at },
                None => self.seen.push(Seen { going, at }),
            }
        }
        for s in self.seen.iter_mut().filter(|s| s.at < at) {
            s.going.rate = 0;
        }
        self.seen.retain(|s| at - s.at < 20);
        self.requests = self.engine.requests();
        if let (Reading::On { port, spki, .. }, Some(watch)) = (self.live.reading.clone(), self.queued.clone()) {
            self.queued = None;
            self.start_watch(&watch, port, &spki);
        }
        let every = match self.range {
            Range::Hour | Range::Today => 1,
            Range::Week | Range::All | Range::Day(_) => 15,
        };
        let version = self.engine.version();
        if !self.loading && self.loaded.is_none_or(|(seen, range)| range != self.range || version >= seen + every) {
            self.loading = true;
            let (engine, range, apps, names_on) = (self.engine.clone(), self.range, self.live.apps.clone(), self.names_on());
            let work = cx.background_spawn(async move { load(&engine, range, &apps, names_on) });
            cx.spawn(async move |this, cx| {
                let data = work.await;
                let _ = this.update(cx, |s, cx| {
                    s.loading = false;
                    if s.range == range {
                        s.data = data;
                        s.loaded = Some((version, range));
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn names_on(&self) -> bool {
        self.live.names == crate::ledger::Names::On
    }

    fn reload(&mut self) {
        self.data = load(&self.engine, self.range, &self.live.apps, self.names_on());
        self.loaded = Some((self.engine.version(), self.range));
    }

    fn watch(&mut self, watch: Watch, cx: &mut Context<Self>) {
        self.ask = None;
        match self.live.reading.clone() {
            Reading::On { port, spki, .. } => self.start_watch(&watch, port, &spki),
            _ => {
                self.queued = Some(watch);
                self.engine.start_reading();
                self.live = self.engine.live();
            }
        }
        cx.notify();
    }

    fn start_watch(&mut self, watch: &Watch, port: u16, spki: &str) {
        match watch {
            Watch::App { path, id, .. } => self.engine.open_app(path, id, port, spki, false),
            Watch::Browser(name) => self.engine.open_app(&format!("/Applications/{name}.app"), "", port, spki, true),
            Watch::Terminal => self.engine.open_terminal(port),
        }
    }

    fn reload_private(&mut self) {
        let Ok(store) = self.engine.store.lock() else { return };
        self.keep_days = store.note("keep_days").unwrap_or(30);
        self.tell = crate::notify::Tell::from_name(&store.note::<String>("notify").unwrap_or_default());
        self.auto_update = store.note("auto_update").unwrap_or(true);
        self.blocks = store.note("blocks").unwrap_or_default();
    }

    pub fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.update, crate::update::State::Ready(_)) || self.updating {
            return;
        }
        crate::update::forget_outcome();
        self.installed = None;
        self.updating = true;
        self.engine.update();
        cx.notify();
    }

    fn copy(&mut self, key: &'static str, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let n = self.copied.map_or(0, |(_, n)| n + 1);
        self.copied = Some((key, n));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |s, cx| {
                if s.copied.is_some_and(|(_, m)| m == n) {
                    s.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn copy_button(&self, key: &'static str, label: &'static str, icon: Icon, text: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let done = self.copied.is_some_and(|(k, _)| k == key);
        parts::secondary_icon(key, if done { Icon::new(IconName::Check) } else { icon }, if done { "Copied" } else { label }, &self.p)
            .when(done, |d| d.text_color(self.p.accent).border_color(self.p.accent))
            .on_click(cx.listener(move |s, _, _, cx| s.copy(key, text.clone(), cx)))
    }

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.app = None;
        self.agent = None;
        self.company = None;
        self.server = None;
        self.request = None;
        self.ask = None;
        self.port = None;
        self.confirm = None;
        self.block_ask = None;
        self.notice = None;
        if page == Page::Settings && !cfg!(test) {
            self.tell_ok = crate::notify::allowed();
        }
        cx.notify();
    }

    fn open_app(&mut self, id: String, cx: &mut Context<Self>) {
        self.page = Page::Apps;
        self.app = Some(id);
        cx.notify();
    }

    fn open_agent(&mut self, id: String, cx: &mut Context<Self>) {
        self.page = Page::Agents;
        self.agent = Some(id);
        cx.notify();
    }

    fn open_server(&mut self, name: String, cx: &mut Context<Self>) {
        if self.page != Page::Risky {
            self.page = Page::Servers;
        }
        self.server = Some(name);
        cx.notify();
    }

    fn open_company(&mut self, name: String, cx: &mut Context<Self>) {
        self.page = Page::Companies;
        self.company = Some(name);
        cx.notify();
    }

    fn info(&self, id: &str) -> Option<&AppInfo> {
        self.live.apps.get(id)
    }

    fn app_name(&self, id: &str) -> String {
        match self.info(id) {
            Some(a) if a.class == AppClass::System => {
                system_name(&a.name).map(|n| format!("{n} ({})", a.name)).unwrap_or_else(|| a.name.clone())
            }
            Some(a) => a.name.clone(),
            None if id.is_empty() => "A program that has closed".into(),
            None => id.rsplit('/').next().unwrap_or(id).to_string(),
        }
    }

    fn outside(&self) -> impl Iterator<Item = &(Bucket, Amount)> {
        self.data.traffic.iter().filter(|(b, _)| !b.lan && b.kind != crate::kinds::Kind::Vpn)
    }

    fn sent_by_app(&self) -> Vec<(String, Amount)> {
        let mut map: HashMap<&str, Amount> = HashMap::new();
        for (b, a) in self.outside() {
            *map.entry(&b.app).or_default() += *a;
        }
        let mut out: Vec<(String, Amount)> = map.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        out.sort_by(|a, b| b.1.sent.cmp(&a.1.sent).then(a.0.cmp(&b.0)));
        out
    }

    fn series(&self, app: Option<&str>) -> Vec<f64> {
        let end = now().min(self.range.until()) / 60;
        let start = self.range.since(now()).max(now() - 7 * 86400) / 60;
        let first = self.data.pulses.first().map(|p| p.0).unwrap_or(end);
        let start = start.max(first.min(end - 9));
        let points = 72.min((end - start + 1).max(2)) as usize;
        let mut out = vec![0.0; points];
        for (minute, id, sent) in &self.data.pulses {
            if app.is_some_and(|a| a != id) || *minute < start {
                continue;
            }
            let slot = ((*minute - start) as f64 / (end - start + 1) as f64 * points as f64) as usize;
            out[slot.min(points - 1)] += *sent as f64;
        }
        out
    }

    fn typed(&self, field: &Entity<InputState>, cx: &App) -> String {
        field.read(cx).value().trim().to_string()
    }

    fn standouts(&self) -> impl Iterator<Item = &Server> {
        self.data.servers.iter().filter(|s| !s.okay && s.level() <= Level::Look)
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let item = |page: Page, cx: &mut Context<Self>| {
            let on = self.page == page;
            let badge = match page {
                Page::Risky => self.standouts().count() + self.stand_out_notices(),
                Page::About => usize::from(matches!(self.update, crate::update::State::Ready(_)) || self.installed.as_ref().is_some_and(|o| !o.ok)),
                _ => 0,
            };
            div()
                .id(page.label())
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(px(13.))
                .when(on, |d| d.bg(p.tint).text_color(p.accent).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.hover(move |s| s.bg(p.hover)))
                .child(match page {
                    Page::Ports => Icon::empty().path("ports/cable.svg"),
                    Page::Network => Icon::empty().path("watch/router.svg"),
                    Page::Mac => Icon::empty().path("watch/laptop.svg"),
                    _ => Icon::new(page.icon()),
                }.small().text_color(if on { p.accent } else { p.soft }))
                .child(div().flex_1().child(page.label()))
                .when(badge > 0, |d| d.child(parts::chip(badge.to_string(), p.warn, p.warn_tint)))
                .on_click(cx.listener(move |s, _, _, cx| s.go(page, cx)))
        };
        let up = self.live.history.iter().rev().take(5).sum::<u64>() / 5;
        div()
            .w(px(212.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(p.line)
            .bg(p.side)
            .pt(px(48.))
            .px(px(10.))
            .pb(px(14.))
            .gap(px(2.))
            .children([Page::Now, Page::Ports, Page::Apps, Page::Agents, Page::Installs, Page::Companies, Page::Servers, Page::Network, Page::Mac, Page::Risky, Page::Sends, Page::Blocked, Page::Contents].map(|x| item(x, cx).into_any_element()))
            .child(div().flex_1())
            .child(
                div()
                    .px(px(10.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(5.))
                            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(format!("{}/s", parts::bytes(up as i64))))
                            .child(parts::small("leaving now", &p)),
                    )
                    .child(parts::line_chart(
                        self.live.history.iter().rev().take(60).rev().map(|v| *v as f64).collect(),
                        p.accent,
                        gpui::transparent_black(),
                        28.,
                        true,
                    )),
            )
            .when(matches!(self.update, crate::update::State::Ready(_)) && !self.updating, |d| {
                d.child(div().px(px(10.)).pb(px(8.)).flex().child(parts::primary("restart-update", "Restart to update", &p).on_click(cx.listener(|s, _, _, cx| s.restart_to_update(cx)))))
            })
            .child(item(Page::Settings, cx))
            .child(item(Page::About, cx))
    }

    fn page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            Page::Now => self.now_page(cx).into_any_element(),
            Page::Ports => match self.port.clone() {
                Some(id) => self.port_page(id, cx).into_any_element(),
                None => self.ports_page(cx).into_any_element(),
            },
            Page::Apps => match self.app.clone() {
                Some(id) => self.app_page(id, cx).into_any_element(),
                None => self.apps_page(cx).into_any_element(),
            },
            Page::Installs => self.installs_page(cx).into_any_element(),
            Page::Agents => match self.agent.clone() {
                Some(id) => self.agent_page(id, cx).into_any_element(),
                None => self.agents_page(cx).into_any_element(),
            },
            Page::Companies => match self.company.clone() {
                Some(name) => self.company_page(name, cx).into_any_element(),
                None => self.companies_page(cx).into_any_element(),
            },
            Page::Servers | Page::Risky => match self.server.clone() {
                Some(name) => self.server_page(name, cx).into_any_element(),
                None if self.page == Page::Servers => self.servers_page(cx).into_any_element(),
                None => self.risky_page(cx).into_any_element(),
            },
            Page::Network => self.network_page(cx).into_any_element(),
            Page::Mac => self.mac_page(cx).into_any_element(),
            Page::Sends => self.sends_page(cx).into_any_element(),
            Page::Blocked => self.blocked_page(cx).into_any_element(),
            Page::Contents => match self.request.and_then(|i| self.requests.get(i).cloned()) {
                Some(r) => self.request_page(r, cx).into_any_element(),
                None => self.contents_page(cx).into_any_element(),
            },
            Page::Settings => self.settings_page(cx).into_any_element(),
            Page::About => self.about_page(cx).into_any_element(),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.p = theme::apply(self.forced, cx);
        self.awake = window.is_window_active() || self.peek;
        let p = self.p;
        let scroll_id: SharedString = format!("{:?}{:?}{:?}{:?}{:?}{:?}", self.page, self.app, self.company, self.server, self.request, self.port).into();
        let setup = self.needs_setup();
        let content = match setup {
            true => self.setup_page(cx).into_any_element(),
            false => self.page(cx),
        };
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, _: &ShowNow, _, cx| s.go(Page::Now, cx)))
            .on_action(cx.listener(|s, _: &ShowPorts, _, cx| s.go(Page::Ports, cx)))
            .on_action(cx.listener(|s, _: &ShowApps, _, cx| s.go(Page::Apps, cx)))
            .on_action(cx.listener(|s, _: &ShowCompanies, _, cx| s.go(Page::Companies, cx)))
            .on_action(cx.listener(|s, _: &ShowContents, _, cx| s.go(Page::Contents, cx)))
            .on_action(cx.listener(|s, _: &ShowServers, _, cx| s.go(Page::Servers, cx)))
            .on_action(cx.listener(|s, _: &ShowRisky, _, cx| s.go(Page::Risky, cx)))
            .on_action(cx.listener(|s, _: &ShowSends, _, cx| s.go(Page::Sends, cx)))
            .on_action(cx.listener(|s, _: &ShowAbout, _, cx| s.go(Page::About, cx)))
            .on_action(cx.listener(|s, _: &ShowSettings, _, cx| s.go(Page::Settings, cx)))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .size_full()
            .flex()
            .bg(p.back)
            .text_color(p.text)
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .when(!setup, |d| d.child(self.sidebar(cx)))
            .child(
                div().flex_1().min_w_0().h_full().child(
                    div()
                        .id(scroll_id)
                        .size_full()
                        .overflow_y_scroll()
                        .child(div().w_full().max_w(px(920.)).mx_auto().px(px(32.)).pt(px(40.)).pb(px(56.)).child(content)),
                ),
            )
    }
}

pub(super) fn system_name(process: &str) -> Option<&'static str> {
    static NAMES: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| serde_json::from_str(include_str!("../../data/system.json")).expect("system.json"))
        .get(process)
        .map(String::as_str)
}

extern "C" {
    fn oh_reduce_motion() -> i32;
}

#[derive(Clone)]
pub struct Launch {
    page: Page,
    app: Option<String>,
    agent: Option<String>,
    company: Option<String>,
    server: Option<String>,
    port: Option<String>,
    setup: bool,
    dark: Option<bool>,
    peek: bool,
    size: (f32, f32),
}

impl Launch {
    pub fn read() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        Self {
            page: value("--page").and_then(|n| Page::from_name(&n)).unwrap_or(Page::Now),
            app: value("--app"),
            agent: value("--agent"),
            company: value("--company"),
            server: value("--server"),
            port: value("--port"),
            setup: args.iter().any(|a| a == "--setup"),
            dark: value("--appearance").map(|a| a == "dark"),
            peek: args.iter().any(|a| a == "--peek"),
            size: value("--size")
                .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
                .unwrap_or((1120., 760.)),
        }
    }
}

fn open(engine: Arc<Engine>, launch: Arc<Launch>, cx: &mut App) {
    let area = size(px(launch.size.0), px(launch.size.1));
    let bounds = match (launch.peek, cx.primary_display()) {
        (true, Some(d)) => {
            let b = d.bounds();
            Bounds::new(point(b.origin.x + b.size.width - px(8.), b.origin.y + b.size.height - px(8.)), area)
        }
        _ => Bounds::centered(None, area, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("trmbl".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_min_size: (!launch.peek).then(|| size(px(1000.), px(600.))),
        focus: !launch.peek,
        kind: if launch.peek { gpui::WindowKind::PopUp } else { gpui::WindowKind::Normal },
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        let shell = cx.new(|cx| Shell::new(engine, &launch, window, cx));
        cx.set_global(bar::Main(shell.downgrade()));
        let focus = shell.read(cx).focus.clone();
        window.focus(&focus);
        cx.new(|cx| Root::new(shell, window, cx))
    });
    if let Err(e) = opened {
        eprintln!("Could not open the window: {e}");
    }
}

pub fn run(engine: Arc<Engine>) {
    let launch = Arc::new(Launch::read());
    let app = Application::new().with_assets(crate::logos::Assets);
    let (again, again_launch) = (engine.clone(), launch.clone());
    app.on_reopen(move |cx| {
        if cx.windows().is_empty() {
            open(again.clone(), again_launch.clone(), cx);
        }
        cx.activate(true);
    });
    let closing = engine.clone();
    app.run(move |cx| {
        cx.on_app_quit(move |_| {
            closing.close_names();
            closing.apply_on_quit();
            async {}
        })
        .detach();
        gpui_component::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("cmd-1", ShowNow, None),
            KeyBinding::new("cmd-2", ShowPorts, None),
            KeyBinding::new("cmd-3", ShowApps, None),
            KeyBinding::new("cmd-4", ShowCompanies, None),
            KeyBinding::new("cmd-5", ShowServers, None),
            KeyBinding::new("cmd-6", ShowRisky, None),
            KeyBinding::new("cmd-7", ShowSends, None),
            KeyBinding::new("cmd-8", ShowContents, None),
            KeyBinding::new("cmd-,", ShowSettings, None),
            KeyBinding::new("ctrl-cmd-i", ShowAbout, None),
        ]);
        cx.set_menus(vec![
            Menu {
                name: "trmbl".into(),
                items: vec![
                    MenuItem::action("About trmbl", ShowAbout),
                    MenuItem::action("Settings", ShowSettings),
                    MenuItem::separator(),
                    MenuItem::action("Hide trmbl", Hide),
                    MenuItem::action("Quit trmbl", Quit),
                ],
            },
            Menu {
                name: "View".into(),
                items: vec![
                    MenuItem::action("Right now", ShowNow),
                    MenuItem::action("Ports", ShowPorts),
                    MenuItem::action("Apps", ShowApps),
                    MenuItem::action("Companies", ShowCompanies),
                    MenuItem::action("Servers", ShowServers),
                    MenuItem::action("Worth a look", ShowRisky),
                    MenuItem::action("Every send", ShowSends),
                    MenuItem::action("Look inside", ShowContents),
                    MenuItem::separator(),
                    MenuItem::action("Close window", CloseWindow),
                ],
            },
        ]);
        let peek = launch.peek;
        let quit_after = std::env::args().skip_while(|a| a != "--quit-after").nth(1).and_then(|s| s.parse::<u64>().ok()).filter(|_| peek);
        if let Some(seconds) = quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        }
        let update_after = std::env::args().skip_while(|a| a != "--update-after").nth(1).and_then(|s| s.parse::<u64>().ok()).filter(|_| peek);
        if let Some(seconds) = update_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let _ = cx.update(|cx| {
                    if let Some(shell) = cx.try_global::<bar::Main>().and_then(|m| m.0.upgrade()) {
                        shell.update(cx, |s, cx| s.restart_to_update(cx));
                    }
                });
            })
            .detach();
        }
        if !peek || std::env::args().any(|a| a == "--bar") {
            bar::start(engine.clone(), launch.clone(), cx);
        }
        if peek || !crate::login::launched_at_login() {
            open(engine, launch, cx);
        }
        if !peek && !cx.windows().is_empty() {
            cx.activate(true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    fn launch(page: Page) -> Launch {
        Launch { page, app: None, agent: None, company: None, server: None, port: None, setup: false, dark: Some(true), peek: false, size: (1120., 760.) }
    }

    fn open<'a>(page: Page, cx: &'a mut TestAppContext) -> (Arc<Engine>, Entity<Shell>, &'a mut VisualTestContext) {
        cx.update(gpui_component::init);
        let engine = Engine::quiet();
        let (held, mut shell) = (engine.clone(), None);
        let window = cx.add_window(|window, cx| {
            let view = cx.new(|cx| Shell::new(held, &launch(page), window, cx));
            shell = Some(view.clone());
            Root::new(view, window, cx)
        });
        let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
        cx.run_until_parked();
        (engine, shell.unwrap(), cx)
    }

    fn click(name: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let at = cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name} on screen")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn setup_is_shown_once_and_can_be_skipped(cx: &mut TestAppContext) {
        let (engine, shell, cx) = open(Page::Now, cx);
        shell.update(cx, |s, cx| {
            assert!(!s.setup);
            s.setup = true;
            s.engine.store.lock().unwrap().set_note("setup_done", &false).unwrap();
            cx.notify();
        });
        click("setup-skip", cx);
        shell.read_with(cx, |s, _| assert!(!s.setup));
        assert_eq!(engine.store.lock().unwrap().note::<bool>("setup_done"), Some(true));
    }

    #[gpui::test]
    fn a_port_opens_and_shows_what_moves_through_it(cx: &mut TestAppContext) {
        use crate::ports::{Group, Reading as PortReading, Unit, Way};
        let (_, shell, cx) = open(Page::Ports, cx);
        shell.update(cx, |s, cx| {
            let reading = |n: u64| PortReading {
                id: "link:en0".into(),
                name: "Wi-Fi".into(),
                detail: "en0".into(),
                group: Group::Network,
                on: true,
                unit: Some(Unit::Packets),
                into: Some(Way { bytes: n, units: n }),
                out: Some(Way { bytes: n, units: n }),
                in_users: vec![],
                out_users: vec![],
                at: n as f64,
            };
            let mut ledger = crate::ledger::Ledger::new(crate::apps::Resolver::new(std::env::temp_dir()), Default::default());
            ledger.ports(vec![reading(1)]);
            ledger.ports(vec![reading(900)]);
            s.live.ports = ledger.live.ports.clone();
            cx.notify();
        });
        click("link:en0", cx);
        shell.read_with(cx, |s, _| assert_eq!(s.port.as_deref(), Some("link:en0")));
    }

    fn s_note(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<bool> {
        shell.read_with(cx, |s, _| s.engine.store.lock().unwrap().note::<bool>("auto_update"))
    }

    #[gpui::test]
    fn about_checks_again_and_offers_a_ready_update(cx: &mut TestAppContext) {
        let (_, shell, cx) = open(Page::About, cx);
        shell.update(cx, |s, cx| {
            s.update = crate::update::State::Latest;
            cx.notify();
        });
        click("check-update", cx);
        shell.read_with(cx, |s, _| assert!(s.checking.is_some()));
        shell.update(cx, |s, cx| {
            s.live.fetched = 1;
            s.live.fetch_note = "No connection".into();
            s.checking = None;
            cx.notify();
        });
        shell.update(cx, |s, cx| {
            s.update = crate::update::State::Ready(crate::update::Release { version: "9.0.0".into(), build: 900, notes: "One\nTwo".into(), archive: "a.zip".into(), size: 1, sha256: String::new() });
            cx.notify();
        });
        click("install-update", cx);
        shell.read_with(cx, |s, _| assert!(s.updating));
        shell.update(cx, |s, cx| {
            s.engine.update();
            s.updating = false;
            cx.notify();
        });
        click("auto-update", cx);
        shell.read_with(cx, |s, _| assert!(!s.auto_update));
        assert_eq!(s_note(&shell, cx), Some(false));
        click("copy-about", cx);
        shell.read_with(cx, |s, _| assert_eq!(s.notice.clone(), Some("Copied".into())));
    }

    #[gpui::test]
    fn erasing_asks_first(cx: &mut TestAppContext) {
        let (engine, _, cx) = open(Page::Settings, cx);
        cx.simulate_resize(gpui::size(px(1120.), px(2600.)));
        let keep = |e: &Engine| e.store.lock().unwrap().okayed().unwrap().len();
        engine.store.lock().unwrap().set_okay("a.sample.test", true).unwrap();
        click("erase-all", cx);
        click("erase-no", cx);
        assert_eq!(keep(&engine), 1);
        click("erase-all", cx);
        click("erase-yes", cx);
        assert_eq!(keep(&engine), 0);
    }

    fn fill(store: &mut crate::store::Store) {
        use crate::kinds::{Basis, Kind, Wire};
        let at = now();
        let rows = [
            ("com.google.antigravity", "language_server", "Google", "", "daily-cloudcode-pa.googleapis.com", "172.217.112.4", 443, Kind::Ai, Wire::Unseen, 48_200),
            ("com.google.antigravity", "Antigravity Helper", "Google", "fonts.gstatic.com", "", "142.250.1.94", 443, Kind::Web, Wire::Quic, 900),
            ("com.google.Chrome", "Google Chrome Helper", "Google", "www.google-analytics.com", "", "142.250.1.97", 443, Kind::Analytics, Wire::Tls, 12_400),
            ("com.google.Chrome", "Google Chrome Helper", "GitHub", "github.com", "", "140.82.112.3", 443, Kind::Code, Wire::Tls, 33_000),
            ("com.google.Chrome", "Google Chrome Helper", "sample.test", "plain.sample.test", "", "93.184.216.34", 80, Kind::Browser, Wire::Plain, 5_100),
            ("/private/tmp/uploader", "uploader", "webhook.site", "webhook.site", "", "178.63.67.106", 443, Kind::Web, Wire::Tls, 740_000),
            ("com.tinyspeck.slackmacgap", "Slack Helper", "Amazon Web Services", "", "", "3.6.10.1", 443, Kind::Messages, Wire::Unseen, 8_000),
            ("com.anthropic.claude-code", "claude", "Anthropic", "api.anthropic.com", "", "160.79.104.10", 443, Kind::Ai, Wire::Tls, 210_000),
            ("/usr/bin/curl", "curl", "Hetzner", "", "", "5.9.0.1", 9443, Kind::Encrypted, Wire::Other, 2_000),
        ];
        let mut traffic = HashMap::new();
        let mut sends = vec![];
        for (i, (app, process, company, host, likely, address, port, kind, wire, sent)) in rows.into_iter().enumerate() {
            let b = Bucket {
                hour: at / 3600,
                app: app.into(),
                process: process.into(),
                company: company.into(),
                host: host.into(),
                likely: likely.into(),
                address: address.into(),
                port,
                udp: wire == Wire::Quic,
                kind,
                basis: Basis::Name,
                wire,
                lan: false,
            };
            traffic.insert(b, Amount { sent, received: sent / 3, connections: 2 });
            for k in 0..12i64 {
                sends.push(Send {
                    at: at - k * 60 - i as i64,
                    app: app.into(),
                    process: process.into(),
                    company: company.into(),
                    host: host.into(),
                    likely: likely.into(),
                    address: address.into(),
                    port,
                    udp: false,
                    kind,
                    basis: Basis::Name,
                    wire,
                    sent: sent / 12,
                    received: 10,
                });
            }
        }
        sends.sort_by_key(|s| s.at);
        let pulses = (0..30).map(|m| ((at / 60 - m, "com.google.Chrome".to_string()), 4000 + (m * 7919) % 9000)).collect();
        store.add_traffic(&traffic, &pulses, &sends).unwrap();
        use crate::apps::{AppInfo, Signer};
        for (id, name, class, path, signer) in [
            ("com.google.antigravity", "Antigravity", AppClass::App, "/Applications/Antigravity.app", Signer::Team("Google LLC".into())),
            ("com.google.Chrome", "Google Chrome", AppClass::App, "/Applications/Google Chrome.app", Signer::Team("Google LLC".into())),
            ("/private/tmp/uploader", "uploader", AppClass::Tool, "/private/tmp/uploader", Signer::Unsigned),
            ("com.tinyspeck.slackmacgap", "Slack", AppClass::App, "/Applications/Slack.app", Signer::Team("Slack Technologies".into())),
            ("com.anthropic.claude-code", "Claude Code", AppClass::App, "/x/claude.app", Signer::Team("Anthropic PBC".into())),
            ("/usr/bin/curl", "curl", AppClass::System, "/usr/bin/curl", Signer::Apple),
        ] {
            let app = AppInfo { id: id.into(), name: name.into(), class, path: path.into(), bundle_id: Some(id.into()), via: None, signer, agent: None };
            store.save_app(&app).unwrap();
        }
    }

    #[gpui::test]
    fn risky_servers_can_be_opened_and_marked_as_known(cx: &mut TestAppContext) {
        let (engine, shell, cx) = open(Page::Risky, cx);
        fill(&mut engine.store.lock().unwrap());
        shell.update(cx, |s, cx| {
            s.live.apps = s.engine.store.lock().unwrap().apps().unwrap();
            s.reload();
            assert!(s.standouts().any(|x| x.name == "webhook.site" && x.level() == Level::High));
            assert!(s.standouts().any(|x| x.name == "plain.sample.test" && x.level() == Level::High));
            assert!(s.standouts().all(|x| x.name != "api.anthropic.com"));
            cx.notify();
        });
        click("risky-webhook.site", cx);
        shell.read_with(cx, |s, _| assert_eq!(s.server.as_deref(), Some("webhook.site")));
        click("okay", cx);
        shell.read_with(cx, |s, _| assert!(s.standouts().all(|x| x.name != "webhook.site")));
    }

    #[gpui::test]
    fn the_not_encrypted_filter_shows_only_those(cx: &mut TestAppContext) {
        let (engine, shell, cx) = open(Page::Servers, cx);
        fill(&mut engine.store.lock().unwrap());
        shell.update(cx, |s, cx| {
            s.reload();
            cx.notify();
        });
        click("filter-Not encrypted", cx);
        shell.read_with(cx, |s, _| {
            let left: Vec<&str> = s.data.servers.iter().filter(|x| s.filter.keeps(x)).map(|x| x.name.as_str()).collect();
            assert_eq!(left, vec!["plain.sample.test"]);
        });
    }

    #[gpui::test]
    fn watching_an_app_asks_before_closing_it(cx: &mut TestAppContext) {
        let (_, shell, cx) = open(Page::Contents, cx);
        shell.update(cx, |s, cx| {
            s.ask = Some(Watch::App { id: "x".into(), path: "/x.app".into(), name: "Sample".into() });
            cx.notify();
        });
        click("watch-no", cx);
        shell.read_with(cx, |s, _| assert!(s.ask.is_none() && s.queued.is_none()));
    }

    #[test]
    #[ignore]
    fn fills_a_sample_folder() {
        let mut store = crate::store::Store::open(&crate::store::data_dir()).unwrap();
        fill(&mut store);
    }

    #[gpui::test]
    fn picking_an_earlier_day_shows_only_that_day(cx: &mut TestAppContext) {
        let (engine, shell, cx) = open(Page::Now, cx);
        let tz = jiff::tz::TimeZone::system();
        let day = pages::midnight(pages::midnight(now(), &tz) - 3 * 86400 + 3600, &tz);
        {
            let mut store = engine.store.lock().unwrap();
            fill(&mut store);
            let mut sends = store.sends_since(0, 100).unwrap();
            let rows: HashMap<Bucket, Amount> = store
                .traffic_since(0)
                .unwrap()
                .into_iter()
                .map(|(mut b, a)| {
                    b.hour = (day + 5 * 3600) / 3600;
                    (b, a)
                })
                .collect();
            for x in &mut sends {
                x.at = day + 5 * 3600;
            }
            store.add_traffic(&rows, &HashMap::new(), &sends).unwrap();
        }
        shell.update(cx, |s, cx| {
            s.reload();
            cx.notify();
        });
        cx.simulate_resize(gpui::size(px(1120.), px(2600.)));
        click(Box::leak(format!("day-{day}").into_boxed_str()), cx);
        shell.read_with(cx, |s, _| {
            assert_eq!(s.range, Range::Day(day));
            assert!(!s.data.traffic.is_empty() && !s.data.sends.is_empty());
            assert!(s.data.traffic.iter().all(|(b, _)| b.hour * 3600 >= day && b.hour * 3600 < day + 86400));
            assert!(s.data.sends.iter().all(|x| x.at >= day && x.at < day + 86400));
        });
    }

    #[gpui::test]
    fn a_notice_can_be_marked_as_known_and_leaves_the_badge(cx: &mut TestAppContext) {
        let (engine, shell, cx) = open(Page::Network, cx);
        engine.notice(crate::notices::Notice::new("net:test", crate::notices::Area::Network, Level::Look, "Your Mac looks up names somewhere new", "x", "y", now()));
        shell.update(cx, |s, cx| {
            s.live = s.engine.live();
            assert_eq!(s.stand_out_notices(), 1);
            cx.notify();
        });
        click("okay-net:test", cx);
        shell.read_with(cx, |s, _| assert_eq!(s.stand_out_notices(), 0));
        assert!(engine.store.lock().unwrap().notices().unwrap()[0].okay);
    }

    #[gpui::test]
    fn every_page_draws(cx: &mut TestAppContext) {
        let (_, shell, cx) = open(Page::Now, cx);
        for page in Page::ALL {
            shell.update(cx, |s, cx| s.go(page, cx));
            cx.run_until_parked();
            shell.read_with(cx, |s, _| assert_eq!(s.page, page));
        }
    }
}
