use super::pages::when;
use super::parts::{body, bytes, card, chip, count, line_chart, meter, section, small, soft, title};
use super::Shell;
use crate::macwatch::{startup_name, Scope, Startup};
use crate::netwatch::Device;
use crate::notices::{Area, Notice};
use crate::risk::Level;
use gpui::prelude::*;
use gpui::{div, img, px, AnyElement, Context, Div, FontWeight, SharedString, Stateful};
use gpui_component::{Icon, Sizable};

pub fn glyph(name: &str, edge: f32, color: gpui::Hsla) -> AnyElement {
    div().size(px(edge)).flex_none().flex().items_center().justify_center().text_color(color).child(Icon::empty().path(format!("watch/{name}.svg")).with_size(gpui_component::Size::Size(px(edge * 0.8)))).into_any_element()
}

fn kind_of(d: &Device) -> &'static str {
    let m = d.maker.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if d.mine {
        "laptop"
    } else if d.router {
        "router"
    } else if d.private {
        "phone"
    } else if has(&["hewlett", "hp ", "canon", "epson", "brother", "lexmark", "xerox", "kyocera", "ricoh"]) {
        "printer"
    } else if has(&["roku", "vizio", "tcl", "hisense", "lg electronics", "samsung electronics", "sony", "panasonic", "sharp"]) {
        "tv"
    } else if has(&["sonos", "bose", "amazon", "google", "harman"]) {
        "speaker"
    } else if has(&["raspberry", "espressif", "tuya", "shelly", "particle", "arduino", "texas instruments", "silicon labs"]) {
        "chip"
    } else if has(&["netgear", "tp-link", "ubiquiti", "eero", "arris", "linksys", "asus", "cisco", "juniper", "mikrotik", "aruba", "ruckus"]) {
        "router"
    } else {
        "device"
    }
}

impl Shell {
    fn device_mark(&self, d: &Device, edge: f32) -> AnyElement {
        let p = self.p;
        match (d.mine, crate::logos::company(&d.maker, p.dark)) {
            (false, Some(path)) if !d.router => div()
                .size(px(edge))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(img(path).size(px(edge * 0.72)))
                .into_any_element(),
            _ => glyph(kind_of(d), edge, if d.mine || d.router { p.accent } else { p.soft }),
        }
    }

    fn facts(&self, rows: Vec<(&'static str, String)>) -> Div {
        let p = self.p;
        card(&p).children(rows.into_iter().filter(|r| !r.1.is_empty()).enumerate().map(|(i, (k, v))| {
            div()
                .px(px(16.))
                .py(px(9.))
                .flex()
                .gap(px(16.))
                .when(i > 0, |d| d.border_t_1().border_color(p.line))
                .child(div().w(px(150.)).flex_none().text_color(p.soft).child(k))
                .child(div().flex_1().min_w_0().child(v))
        }))
    }

    pub fn notice_chip(&self, level: Level) -> Div {
        let p = self.p;
        let (fore, back) = match level {
            Level::High => (p.bad, p.bad_tint),
            Level::Look => (p.warn, p.warn_tint),
            Level::Note => (p.accent, p.tint),
            Level::Clear => (p.good, p.good.opacity(0.13)),
        };
        chip(level.label(), fore, back)
    }

    pub fn notice_row(&self, i: usize, n: &Notice, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        let key = n.key.clone();
        let okay = n.okay;
        let id = format!("notice-{}", n.key);
        let button = format!("okay-{}", n.key);
        let selector = button.clone();
        let icon = match n.area {
            Area::Network => "router",
            Area::Mac => "shield",
        };
        let seen = if n.first == n.last { when(n.first) } else { format!("First {}, last {}", when(n.first), when(n.last)) };
        div()
            .id(SharedString::from(id))
            .px(px(16.))
            .py(px(13.))
            .flex()
            .items_start()
            .gap(px(12.))
            .when(i > 0, |d| d.border_t_1().border_color(p.line))
            .child(div().pt(px(1.)).child(glyph(icon, 22., if okay { p.soft } else { p.text })))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child(n.title.clone())).when(!okay, |d| d.child(self.notice_chip(n.level))))
                    .child(body(n.detail.clone()).text_size(px(12.5)))
                    .when(!n.todo.is_empty() && !okay, |d| d.child(soft(n.todo.clone(), &p).text_size(px(12.5))))
                    .child(small(seen, &p))
                    .when(!okay, |d| d.children(self.fix_part(n, cx))),
            )
            .child(
                div()
                    .id(SharedString::from(button))
                    .debug_selector(move || selector)
                    .flex_none()
                    .h(px(26.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.line)
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(if okay { "Show it again" } else { "I know about this" })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.engine.okay_notice(&key, !okay);
                        s.live = s.engine.live();
                        cx.notify();
                    })),
            )
    }

    pub fn notices_of(&self, area: Area) -> (Vec<Notice>, Vec<Notice>) {
        self.live.notices.iter().filter(|n| n.area == area).cloned().partition(|n| !n.okay)
    }

    pub fn stand_out_notices(&self) -> usize {
        self.live.notices.iter().filter(|n| n.stands_out()).count()
    }

    pub fn notice_card(&self, list: &[Notice], cx: &mut Context<Self>) -> Div {
        let p = self.p;
        card(&p).children(list.iter().take(60).enumerate().map(|(i, n)| self.notice_row(i, n, cx).into_any_element()))
    }

    fn device_row(&self, i: usize, d: &Device) -> Div {
        let p = self.p;
        let today = crate::engine::now() - d.first < 86400 && !d.mine && !d.router;
        let mut tags: Vec<Div> = vec![];
        if d.router {
            tags.push(chip("Router", p.accent, p.tint));
        }
        if d.mine {
            tags.push(chip("You", p.accent, p.tint));
        }
        if d.private && !d.mine {
            tags.push(chip("Private address", p.soft, p.hover));
        }
        if today {
            tags.push(chip("New today", p.warn, p.warn_tint));
        }
        let seen = if d.here { format!("{} · {}", d.ip, d.hw) } else { format!("{} · last here {}", d.ip, when(d.last)) };
        div()
            .px(px(16.))
            .py(px(11.))
            .flex()
            .items_center()
            .gap(px(12.))
            .when(i > 0, |x| x.border_t_1().border_color(p.line))
            .when(!d.here, |x| x.opacity(0.6))
            .child(self.device_mark(d, 28.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child(d.name())).children(tags))
                    .child(small(seen, &p)),
            )
            .child(small(if d.mine || d.router { String::new() } else { format!("First seen {}", when(d.first)) }, &p).flex_none())
    }

    fn devices_card(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let old = self.live.helper_old;
        let allowed = crate::relay::allowed_already();
        let text = match (old, allowed) {
            (true, _) => "trmbl's helper needs a small update to list them. It asks for your password once.",
            (false, false) => "macOS keeps the list of devices private. Allow trmbl's helper once, the same one that shows server names, and every device on this network shows up here.",
            (false, true) => "They show up here within a few seconds.",
        };
        card(&p)
            .p(px(16.))
            .flex_row()
            .items_center()
            .gap(px(16.))
            .child(glyph("device", 28., p.soft))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).child(super::parts::heading("See every device on this network")).child(soft(text, &p)))
            .when(old, |d| {
                d.child(super::parts::primary("update-helper-net", "Update it", &p).on_click(cx.listener(|s, _, _, cx| {
                    s.engine.allow();
                    s.live = s.engine.live();
                    cx.notify();
                })))
            })
            .when(!old && !allowed, |d| {
                d.child(super::parts::primary("setup-net", "Set up", &p).on_click(cx.listener(|s, _, _, cx| {
                    s.setup = true;
                    cx.notify();
                })))
            })
    }

    pub fn network_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let net = self.live.network.clone();
        let (open, known) = self.notices_of(Area::Network);
        let here: Vec<&Device> = net.devices.iter().filter(|d| d.here).collect();
        let away: Vec<&Device> = net.devices.iter().filter(|d| !d.here).collect();
        let others = here.iter().filter(|d| !d.mine && !d.router).count();
        let flagged = open.iter().filter(|n| n.level <= Level::Look).count();
        let head = match (net.gateway.is_some(), net.seeing, others) {
            (false, ..) if net.checked > 0 => "Your Mac is not on a network".to_string(),
            (false, ..) => "Looking at your network".to_string(),
            _ if flagged > 0 => format!("{} on your network", count(flagged, "thing changed", "things changed")),
            (true, false, _) => "Your connection looks normal".to_string(),
            (true, true, 0) => "Only your Mac and the router are here".to_string(),
            (true, true, n) => format!("{} on your network with you", count(n, "other device is", "other devices are")),
        };
        let wifi = match (net.wifi.on, net.wifi.weak) {
            (false, _) => "Not on Wi-Fi".to_string(),
            (true, false) => format!("{}, which is strong", net.wifi.security),
            (true, true) if net.wifi.security == "None" => "No password at all".to_string(),
            (true, true) => format!("{}, which is old and easy to break", net.wifi.security),
        };
        let router = match (&net.gateway, &net.router_hw) {
            (Some(ip), Some(hw)) => {
                let made = crate::netwatch::maker(hw);
                if made.is_empty() { format!("{ip}, answers as {hw}") } else { format!("{ip}, made by {made}, answers as {hw}") }
            }
            (Some(ip), None) => ip.clone(),
            _ => String::new(),
        };
        let internet = match net.offline_since {
            Some(t) => format!("Offline since {}", when(t)),
            None if net.gateway.is_some() => "Connected".to_string(),
            None => String::new(),
        };
        let same = match (net.wifi.on, net.wifi.familiar) {
            (true, Some(true)) => "The same router as every time before".to_string(),
            (true, Some(false)) => "A router your Mac has not met on this Wi-Fi before".to_string(),
            (true, None) if !net.wifi.profile.is_empty() => "First time trmbl has seen it, so this is now the one to match".to_string(),
            _ => String::new(),
        };
        let mut facts = vec![
            ("Internet", internet),
            ("Router", router),
            ("Wi-Fi protection", wifi),
            ("Looks names up at", if net.dns.is_empty() { "Nothing set".into() } else { net.dns.join(", ") }),
            ("Proxy", if net.proxies.is_empty() { "None, traffic goes straight out".into() } else { net.proxies.join("; ") }),
            ("Hosts file", if net.hosts == 0 { "Untouched".into() } else { format!("{} added", count(net.hosts, "line", "lines")) }),
        ];
        if !same.is_empty() {
            facts.insert(3, ("Is it the real one", same));
        }
        div()
            .flex()
            .flex_col()
            .child(title(head))
            .child(soft("trmbl reads the list your Mac already keeps of devices it has heard on this network. It never knocks on them, so they cannot tell it is looking.", &p).mt(px(6.)))
            .when(!open.is_empty(), |d| d.child(section("What changed").child(self.notice_card(&open, cx))))
            .child(section("Your connection").child(self.facts(facts)))
            .when(!net.seeing && net.gateway.is_some(), |d| d.child(section("Devices").child(self.devices_card(cx))))
            .when(net.seeing, |d| {
                d.child(section(format!("Here now · {}", here.len())).child(if here.is_empty() {
                    super::parts::empty("No devices heard yet. Devices show up once your Mac exchanges anything with them.", &p)
                } else {
                    card(&p).children(here.iter().enumerate().map(|(i, d)| self.device_row(i, d)))
                }))
            })
            .when(!away.is_empty(), |d| d.child(section(format!("Seen here before · {}", away.len())).child(card(&p).children(away.iter().take(80).enumerate().map(|(i, d)| self.device_row(i, d))))))
            .when(!net.outages.is_empty(), |d| {
                d.child(section(format!("Times the connection dropped · {}", net.outages.len())).child(card(&p).children(net.outages.iter().enumerate().map(|(i, (from, to))| {
                    div()
                        .px(px(16.))
                        .py(px(10.))
                        .flex()
                        .gap(px(16.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.line))
                        .child(div().flex_1().child(when(*from)))
                        .child(small(format!("Offline for {}", super::pages::span((to - from).max(0) as u64)), &p))
                }))))
            })
            .when(!known.is_empty(), |d| d.child(section("Ones you said you know").child(self.notice_card(&known, cx))))
            .child(div().mt(px(14.)).child(small(if net.checked > 0 { format!("Checked {}. trmbl looks again every 15 seconds.", when(net.checked)) } else { String::new() }, &p)))
    }

    fn gauge(&self, name: &'static str, list: &std::collections::VecDeque<f32>, note: String) -> Div {
        let p = self.p;
        let now = list.iter().rev().take(3).sum::<f32>() / list.len().clamp(1, 3) as f32;
        let color = if now >= 90.0 { p.bad } else if now >= 70.0 { p.warn } else { p.accent };
        div()
            .flex_1()
            .min_w_0()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(small(name, &p))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(if list.is_empty() { "…".to_string() } else { format!("{now:.0}%") }))
                    .child(small(note, &p)),
            )
            .child(line_chart(list.iter().map(|v| *v as f64).collect(), color, p.line.opacity(0.5), 44., true))
    }

    fn startup_row(&self, i: usize, s: &Startup) -> Div {
        let p = self.p;
        let fresh = s.first > 0 && crate::engine::now() - s.first < 7 * 86400;
        div()
            .px(px(16.))
            .py(px(11.))
            .flex()
            .items_center()
            .gap(px(12.))
            .when(i > 0, |d| d.border_t_1().border_color(p.line))
            .child(glyph("startup", 22., p.soft))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child(startup_name(s))).when(fresh, |d| d.child(chip("New this week", p.warn, p.warn_tint))))
                    .child(small(if s.program.is_empty() { s.path.clone() } else { s.program.clone() }, &p).overflow_hidden().text_ellipsis().whitespace_nowrap()),
            )
    }

    pub fn mac_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let m = self.live.mac.clone();
        let (open, known) = self.notices_of(Area::Mac);
        let flagged = open.iter().filter(|n| n.level <= Level::Look).count();
        let controlled: Vec<&crate::macwatch::Remote> = m.remote.iter().filter(|r| r.on).collect();
        let head = match (flagged, controlled.len()) {
            (0, 0) if m.checked == 0 => "Looking over this Mac".to_string(),
            (0, 0) => "Nothing changed on this Mac".to_string(),
            (0, n) => format!("{} can control this Mac", count(n, "thing", "things")),
            (n, _) => format!("{} changed on this Mac", count(n, "thing", "things")),
        };
        let h = &m.health;
        let gb = |b: u64| bytes(b as i64);
        let disk_used = h.disk_total.saturating_sub(h.disk_free);
        let groups: Vec<(Scope, Vec<Startup>)> = [Scope::System, Scope::Everyone, Scope::You]
            .into_iter()
            .map(|sc| (sc, m.startup.iter().filter(|s| s.scope == sc).cloned().collect::<Vec<_>>()))
            .filter(|(_, l)| !l.is_empty())
            .collect();
        div()
            .flex()
            .flex_col()
            .child(title(head))
            .child(soft("trmbl keeps an eye on what starts with your Mac, who can reach in and control it, and whether an app's maker changes. It changes nothing on its own; a fix runs only when you pick it.", &p).mt(px(6.)))
            .when(!open.is_empty(), |d| d.child(section("What changed").child(self.notice_card(&open, cx))))
            .child(
                section("How hard it is working").child(
                    card(&p)
                        .child(
                            div()
                                .flex()
                                .child(self.gauge("Processor", &h.cpu, "busy".into()))
                                .child(div().w(px(1.)).bg(p.line))
                                .child(self.gauge("Memory", &h.memory, format!("of {}", gb(h.memory_total))))
                                .child(div().w(px(1.)).bg(p.line))
                                .child(self.gauge("Graphics", &h.gpu, "busy".into())),
                        )
                        .child(
                            div()
                                .border_t_1()
                                .border_color(p.line)
                                .px(px(16.))
                                .py(px(12.))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(div().flex().justify_between().child(small("Disk", &p)).child(small(if h.disk_total > 0 { format!("{} free of {}", gb(h.disk_free), gb(h.disk_total)) } else { String::new() }, &p)))
                                .child(meter(if h.disk_total > 0 { disk_used as f32 / h.disk_total as f32 } else { 0.0 }, if h.disk_total > 0 && h.disk_free * 10 < h.disk_total { p.warn } else { p.accent }, &p)),
                        ),
                ),
            )
            .child(section("Who can control this Mac").child(card(&p).children(m.remote.iter().enumerate().map(|(i, r)| {
                div()
                    .px(px(16.))
                    .py(px(11.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(glyph("remote", 22., if r.on { p.warn } else { p.soft }))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).child(div().font_weight(FontWeight::MEDIUM).child(r.name)).child(small(r.how.clone(), &p)))
                    .child(if r.on { chip("On", p.warn, p.warn_tint) } else { chip("Off", p.soft, p.hover) })
            }))))
            .child(section(format!("Starts with your Mac · {}", m.startup.len())).child(if groups.is_empty() {
                super::parts::empty(if m.checked == 0 { "Reading the startup folders." } else { "Nothing extra starts with this Mac." }, &p)
            } else {
                div().flex().flex_col().gap(px(14.)).children(groups.into_iter().map(|(sc, list)| {
                    div().flex().flex_col().gap(px(8.)).child(small(sc.label(), &p)).child(card(&p).children(list.iter().enumerate().map(|(i, s)| self.startup_row(i, s))))
                }))
            }))
            .when(!known.is_empty(), |d| d.child(section("Ones you said you know").child(self.notice_card(&known, cx))))
            .child(div().mt(px(14.)).child(small("Apps that only add themselves under System Settings, General, Login Items are not listed here; macOS keeps that list to itself.", &p)))
    }

    pub fn tell_settings(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let picks: Vec<_> = crate::notify::Tell::ALL
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let on = self.tell == t;
                let b = if on { super::parts::primary(("tell", i as u64), t.label(), &p) } else { super::parts::secondary(("tell", i as u64), t.label(), &p) };
                b.on_click(cx.listener(move |s, _, _, cx| {
                    if let Ok(store) = s.engine.store.lock() {
                        let _ = store.set_note("notify", &t.name().to_string());
                    }
                    s.tell = t;
                    cx.notify();
                }))
            })
            .collect();
        let state = match (self.tell, self.tell_ok) {
            (crate::notify::Tell::Off, _) => "trmbl will not send Mac notifications. Everything still shows on Worth a look.",
            (_, Some(false)) => "Your Mac has notifications from trmbl turned off. Turn them on in System Settings, Notifications, trmbl.",
            (_, Some(true)) => "Notifications are on. Click one to open Worth a look.",
            (_, None) => "Your Mac asks once whether trmbl may send notifications, the first time there is something to tell you.",
        };
        section("Mac notifications")
            .child(soft("When trmbl finds something new, such as a device joining your network or a new item that starts with your Mac, it tells you with a notification. Each one stays on Worth a look too.", &p))
            .child(div().flex().flex_wrap().gap(px(8.)).children(picks))
            .child(small(state, &p))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .when(self.tell != crate::notify::Tell::Off, |d| {
                        d.child(super::parts::secondary("tell-test", "Send a test", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.engine.say(crate::notices::Notice::new(
                                format!("test:{}", crate::engine::now()),
                                crate::notices::Area::Mac,
                                Level::Note,
                                "trmbl can reach you",
                                "This is how trmbl tells you about something new. Click it to open Worth a look.",
                                "",
                                crate::engine::now(),
                            ));
                            cx.notify();
                        })))
                    })
                    .when(self.tell_ok == Some(false), |d| {
                        d.child(super::parts::secondary("tell-open", "Open Notifications settings", &p).on_click(cx.listener(|_, _, _, _| {
                            let _ = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=si.prlabs.trmbl").spawn();
                        })))
                    }),
            )
    }

    pub fn plan_settings(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let plan = self.data.plan.clone();
        let pick = |id: &'static str, value: i64, text: String, on: bool, day: bool, cx: &mut Context<Self>| {
            let b = if on { super::parts::primary((id, value as u64), text, &p) } else { super::parts::secondary((id, value as u64), text, &p) };
            b.on_click(cx.listener(move |s, _, _, cx| {
                if let Ok(store) = s.engine.store.lock() {
                    let _ = if day { store.set_note("plan_day", &(value as i8)) } else { store.set_note("plan_gb", &value) };
                }
                s.reload();
                cx.notify();
            }))
        };
        let sizes: Vec<_> = [0i64, 50, 100, 250, 500, 1000]
            .into_iter()
            .map(|gb| pick("plan", gb, match gb { 0 => "None".to_string(), 1000 => "1 TB".to_string(), g => format!("{g} GB") }, plan.gb == gb, false, cx))
            .collect();
        let days: Vec<_> = [1i64, 5, 10, 15, 20, 25].into_iter().map(|d| pick("plan-day", d, format!("{}", ordinal(d)), plan.day as i64 == d, true, cx)).collect();
        section("Monthly data plan")
            .child(soft("If your internet plan has a cap, trmbl shows how much of it this Mac has used on Right now. It counts what leaves and arrives over the internet, not your home network.", &p))
            .child(div().flex().flex_wrap().gap(px(8.)).children(sizes))
            .when(plan.gb > 0, |d| d.child(small("The month starts on the", &p)).child(div().flex().flex_wrap().gap(px(8.)).children(days)))
    }

    pub fn plan_card(&self) -> Option<Div> {
        let p = self.p;
        let plan = &self.data.plan;
        if plan.gb <= 0 {
            return None;
        }
        let cap = plan.gb * 1_000_000_000;
        let m = &self.data.month;
        let share = m.used as f32 / cap as f32;
        let color = if share >= 1.0 { p.bad } else if share >= 0.8 { p.warn } else { p.accent };
        let left = (m.resets - crate::engine::now()).max(0) / 86400;
        let line = if share >= 1.0 {
            format!("Over your plan by {}. It resets in {}.", bytes(m.used - cap), count(left as usize, "day", "days"))
        } else {
            format!("{} left. It resets in {}. Counted while trmbl is running.", bytes(cap - m.used), count(left as usize, "day", "days"))
        };
        Some(
            card(&p)
                .mt(px(12.))
                .p(px(16.))
                .gap(px(10.))
                .child(div().flex().items_baseline().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child(format!("{} of {} used this month", bytes(m.used), bytes(cap)))).child(div().flex_1()).child(small(line, &p)))
                .child(meter(share.min(1.0), color, &p)),
        )
    }

    pub fn away_card(&self) -> Option<Div> {
        let p = self.p;
        let a = self.data.away.as_ref()?;
        let gone = super::pages::span((a.to - a.from).max(0) as u64);
        let head = if a.sent == 0 {
            format!("While you were away for {gone}, nothing left this Mac")
        } else {
            format!("While you were away for {gone}, {} sent {}", count(a.apps.len(), "app", "apps"), bytes(a.sent))
        };
        Some(
            card(&p)
                .mt(px(12.))
                .p(px(16.))
                .gap(px(10.))
                .child(div().flex().items_center().gap(px(8.)).child(glyph("gauge", 20., p.accent)).child(div().font_weight(FontWeight::MEDIUM).child(head)).child(div().flex_1()).child(small(format!("{} to {}", super::pages::hour_minute(a.from), super::pages::hour_minute(a.to)), &p)))
                .when(!a.apps.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap(px(14.)).children(a.apps.iter().take(6).map(|(id, sent)| {
                        div().flex().items_center().gap(px(6.)).child(self.icon(id, 18.)).child(body(self.app_name(id))).child(small(bytes(*sent), &p))
                    })))
                }),
        )
    }

    pub fn look_back(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        if self.data.days.len() < 2 {
            return None;
        }
        let tz = jiff::tz::TimeZone::system();
        let today = super::pages::midnight(crate::engine::now(), &tz);
        let mut days: Vec<(i64, i64)> = vec![];
        let mut at = super::pages::midnight(self.data.days[0].0, &tz);
        while at <= today && days.len() < 31 {
            days.push((at, self.data.days.iter().find(|d| d.0 == at).map(|d| d.1).unwrap_or(0)));
            at = super::pages::midnight(at + 30 * 3600, &tz);
        }
        let peak = days.iter().map(|d| d.1).max().unwrap_or(0).max(1) as f32;
        let picked = match self.range {
            super::Range::Day(s) => Some(s),
            super::Range::Today => Some(today),
            _ => None,
        };
        let bars: Vec<AnyElement> = days
            .iter()
            .map(|(start, sent)| {
                let (start, sent) = (*start, *sent);
                let on = picked == Some(start);
                let tall = (sent as f32 / peak * 64.0).max(if sent > 0 { 3.0 } else { 1.0 });
                let selector = format!("day-{start}");
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .flex_1()
                    .h(px(70.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .cursor_pointer()
                    .rounded(px(3.))
                    .hover(move |s| s.bg(p.hover))
                    .child(div().mx(px(2.)).h(px(tall)).rounded_t(px(2.)).bg(if on { p.accent } else { p.accent.opacity(0.35) }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.range = if start == today { super::Range::Today } else { super::Range::Day(start) };
                        s.reload();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let first = days.first().map(|d| super::pages::day_name(d.0)).unwrap_or_default();
        Some(
            card(&p)
                .mt(px(12.))
                .p(px(16.))
                .gap(px(10.))
                .child(div().flex().items_baseline().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child("Go back to any day")).child(div().flex_1()).child(small("Pick a day to see what was sent that day", &p)))
                .child(div().flex().items_end().children(bars))
                .child(div().flex().justify_between().child(small(first, &p)).child(small("Today", &p))),
        )
    }
}

fn ordinal(n: i64) -> String {
    let tail = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("{n}{tail}")
}
