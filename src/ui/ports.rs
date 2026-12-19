use super::parts::{bytes, card, chip, count, heading, named, section, small, soft, title, tone};
use super::{chart, Page, Shell};
use crate::kinds::{Basis, Wire};
use crate::ledger::{Direction, Door, DoorSum, Port};
use crate::ports::{Group, Unit};
use gpui::prelude::*;
use gpui::{div, px, AnyElement, Context, Div, FontWeight, SharedString, Stateful};
use gpui_component::{Icon, Sizable};
use std::collections::VecDeque;

const SPAN: usize = 90;

pub fn rate(n: u64) -> String {
    format!("{}/s", bytes(n as i64))
}

fn tail(line: &VecDeque<u64>) -> Vec<f64> {
    line.iter().skip(line.len().saturating_sub(SPAN)).map(|v| *v as f64).collect()
}

fn icon(port: &Port) -> Icon {
    let r = &port.reading;
    let file = match r.group {
        Group::Network if r.name.contains("Wi-Fi") => "wifi",
        Group::Network => "cable",
        Group::Sound if r.out.is_none() => "mic",
        Group::Sound if r.name.contains("eadphone") || r.name.starts_with("Bluetooth") => "headphones",
        Group::Sound => "speaker",
        Group::Storage if r.name.starts_with("SD") => "card",
        Group::Storage => "disk",
        Group::Camera => "camera",
        Group::Socket if r.name.starts_with("MagSafe") => "power",
        Group::Socket if r.name.starts_with("HDMI") => "screen",
        Group::Socket if r.name.starts_with("SD") => "card",
        Group::Socket => "socket",
        Group::Software => "cable",
    };
    Icon::empty().path(format!("ports/{file}.svg"))
}

pub fn evidence(door: &Door) -> String {
    match (door.basis, door.wire) {
        (Basis::Seen, _) => "Seen in its packets".into(),
        (basis, Wire::Unseen) => basis.label().into(),
        (basis, wire) => format!("{}. Packets: {}", basis.label(), wire.label()),
    }
}

impl Shell {
    fn hardware(&self) -> Vec<Port> {
        self.live.ports.iter().filter(|p| p.reading.group != Group::Software).cloned().collect()
    }

    fn way(&self, label: &'static str, now: u64, units: u64, unit: Unit, color: gpui::Hsla) -> Div {
        let p = self.p;
        div()
            .flex()
            .flex_col()
            .min_w(px(112.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().w(px(10.)).h(px(2.)).rounded(px(1.)).bg(color))
                    .child(small(label, &p)),
            )
            .child(div().text_size(px(19.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).child(rate(now)))
            .child(small(format!("{} {}/s", grouped(units), unit.label()), &p))
    }

    fn port_card(&self, port: &Port, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        let r = &port.reading;
        let unit = r.unit.unwrap_or(Unit::Packets);
        let id = r.id.clone();
        let users: Vec<String> = port.in_apps.iter().chain(port.out_apps.iter()).fold(vec![], |mut v, a| {
            if !v.contains(a) {
                v.push(a.clone());
            }
            v
        });
        let state = match (r.on, port.moving()) {
            (_, true) => chip("Moving data", p.on_accent, p.accent),
            (true, false) => chip("Quiet", p.soft, p.hover),
            (false, false) => chip("Not in use", p.soft, p.hover),
        };
        let name = r.id.clone();
        card(&p)
            .id(SharedString::from(r.id.clone()))
            .debug_selector(move || name)
            .w_full()
            .min_w_0()
            .p(px(16.))
            .gap(px(10.))
            .cursor_pointer()
            .hover(move |s| s.border_color(p.accent.opacity(0.6)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(port).text_color(if port.moving() { p.accent } else { p.soft }))
                    .child(div().flex_1().min_w_0().child(heading(r.name.clone())).child(small(r.detail.clone(), &p)))
                    .child(state),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(18.))
                    .when(r.into.is_some(), |d| d.child(self.way("Coming in", port.now_in(), port.in_units, unit, chart::in_color(&p))))
                    .when(r.out.is_some(), |d| d.child(self.way("Going out", port.now_out(), port.out_units, unit, p.accent)))
                    .child(div().flex_1().min_w(px(80.)).child(chart::pair(
                        if r.into.is_some() { tail(&port.in_rate) } else { vec![] },
                        if r.out.is_some() { tail(&port.out_rate) } else { vec![] },
                        64.,
                        self.still,
                        &p,
                    ))),
            )
            .when(r.group == Group::Network && port.open_in + port.open_out > 0, |d| {
                d.child(small(
                    format!(
                        "{} coming in, {} going out",
                        count(port.open_in, "connection", "connections"),
                        count(port.open_out, "connection", "connections")
                    ),
                    &p,
                ))
            })
            .when(!users.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(12.))
                        .gap_y(px(4.))
                        .text_size(px(12.))
                        .child(small("Used by", &p))
                        .children(users.iter().take(4).map(|a| self.app_named(a, 14.))),
                )
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                s.port = Some(id.clone());
                cx.notify();
            }))
    }

    pub fn ports_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let all = self.hardware();
        let moving: Vec<&Port> = all.iter().filter(|x| x.moving()).collect();
        let network = |f: fn(&Port) -> u64| all.iter().filter(|x| x.reading.group == Group::Network).map(f).sum::<u64>();
        let (into, out) = (network(Port::now_in), network(Port::now_out));
        let (open_in, open_out) = (self.live.open_in.back().copied().unwrap_or(0), self.live.open_out.back().copied().unwrap_or(0));
        let used = |x: &&Port| x.reading.on || x.total_in.bytes + x.total_out.bytes > 0;
        let shown = |group: Group| -> Vec<Port> {
            let mut list: Vec<Port> = all.iter().filter(|x| x.reading.group == group && x.reading.unit.is_some()).filter(used).cloned().collect();
            if group == Group::Network {
                list.retain(|x| x.reading.into.is_some_and(|w| w.units > 0) || x.reading.out.is_some_and(|w| w.units > 0));
            }
            if group == Group::Storage {
                list.retain(|x| x.reading.on);
            }
            list
        };
        let sound: Vec<Port> = all.iter().filter(|x| x.reading.group == Group::Sound).cloned().collect();
        let idle: Vec<Port> = all
            .iter()
            .filter(|x| x.reading.group == Group::Network && x.reading.into.is_none_or(|w| w.units == 0) && x.reading.out.is_none_or(|w| w.units == 0))
            .chain(all.iter().filter(|x| x.reading.group == Group::Socket))
            .chain(all.iter().filter(|x| x.reading.group == Group::Storage && !x.reading.on))
            .cloned()
            .collect();
        let grid = |list: Vec<Port>, s: &Self, cx: &mut Context<Self>| -> AnyElement {
            div().flex().flex_col().gap(px(12.)).children(list.iter().map(|x| s.port_card(x, cx).into_any_element()).collect::<Vec<_>>()).into_any_element()
        };
        let (nets, disks) = (shown(Group::Network), shown(Group::Storage));
        let (net_grid, sound_grid, disk_grid) = (grid(nets, self, cx), grid(sound.clone(), self, cx), grid(disks, self, cx));
        let outside: Vec<_> = self.live.listening.iter().filter(|(_, l)| !l.only_here && !l.udp).cloned().collect();
        div()
            .flex()
            .flex_col()
            .child(title(match moving.len() {
                0 => "Every port is quiet right now".to_string(),
                1 => "1 port is moving data right now".to_string(),
                n => format!("{n} ports are moving data right now"),
            }))
            .child(soft(format!("Over the network, {} is going out and {} is coming in.", rate(out), rate(into)), &p).mt(px(6.)))
            .child(self.connections_card(open_in, open_out))
            .child(section("Network").child(net_grid))
            .when(!sound.is_empty(), |d| {
                d.child(
                    section("Sound")
                        .child(sound_grid)
                        .child(small("While an app has a sound port open, it moves the same number of samples every second, loud or quiet, so these lines are flat. trmbl counts them; it never listens and never records.", &p)),
                )
            })
            .child(section("Disks and cards").child(disk_grid))
            .child(self.cameras(&all))
            .child(section("Plugged in").child(card(&p).children(idle.iter().enumerate().map(|(i, x)| {
                let detail = if x.reading.group == Group::Network { "No data has passed through it".to_string() } else if x.reading.group == Group::Storage { "Empty".to_string() } else { x.reading.detail.clone() };
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(icon(x).small().text_color(if x.reading.on && x.reading.group != Group::Network { p.accent } else { p.soft }))
                    .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(x.reading.name.clone()))
                    .child(small(detail, &p))
            }))).child(small("macOS keeps no byte count for a camera, a display or a bare USB-C port, so trmbl shows none.", &p)))
            .child(section(match outside.len() {
                0 => "Nothing is waiting for connections from your network".to_string(),
                n => format!("{} let others connect to this Mac", count(n, "open door", "open doors")),
            })
            .when(!outside.is_empty(), |d| d.child(card(&p).children(outside.iter().enumerate().map(|(i, (app, l))| {
                let used: (i64, i64, usize) = self
                    .live
                    .doors
                    .iter()
                    .filter(|(d, _)| d.direction == Direction::In && d.port == l.port && !d.udp)
                    .fold((0, 0, 0), |a, (_, s)| (a.0 + s.received, a.1 + s.sent, a.2 + s.open));
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(self.app_named(app, 20.).flex_1())
                    .child(small(format!("port {}", l.port), &p).w(px(80.)).flex_none())
                    .child(small(
                        match used {
                            (0, 0, 0) => "Nobody has connected".to_string(),
                            (i, o, n) => format!("{} now, {} in, {} out", count(n, "connection", "connections"), bytes(i), bytes(o)),
                        },
                        &p,
                    ))
            })))))
    }

    fn cameras(&self, all: &[Port]) -> Div {
        let p = self.p;
        let list: Vec<&Port> = all.iter().filter(|x| x.reading.group == Group::Camera).collect();
        section("Camera").child(match list.is_empty() {
            true => super::parts::empty("No camera is connected.", &p).into_any_element(),
            false => card(&p)
                .children(list.into_iter().enumerate().map(|(i, x)| {
                    let on = x.reading.on;
                    let lasted = x.since.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                    let state = match on {
                        true => format!("On for {}", super::pages::span(lasted)),
                        false => "Off".to_string(),
                    };
                    let spells: Vec<String> = x
                        .spells
                        .iter()
                        .rev()
                        .take(6)
                        .map(|(a, b)| match b {
                            Some(b) => format!("{} for {}", super::pages::clock(*a), super::pages::span((b - a).max(0) as u64)),
                            None => format!("{}, still on", super::pages::clock(*a)),
                        })
                        .collect();
                    div()
                        .px(px(16.))
                        .py(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.line))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(icon(x).text_color(if on { p.accent } else { p.soft }))
                                .child(div().flex_1().min_w_0().child(heading(x.reading.name.clone())))
                                .child(if on { chip(state, p.on_accent, p.accent) } else { chip(state, p.soft, p.hover) }),
                        )
                        .child(small(
                            match spells.is_empty() {
                                true => "Not switched on while trmbl was open.".to_string(),
                                false => format!("Switched on: {}", spells.join(" · ")),
                            },
                            &p,
                        ))
                }))
                .child(div().px(px(16.)).pb(px(12.)).child(small("Checked every second. macOS does not say which app is using a camera or count its bytes, and trmbl never looks through it.", &p)))
                .into_any_element(),
        })
    }

    fn connections_card(&self, open_in: u64, open_out: u64) -> Div {
        let p = self.p;
        let number = |label: &'static str, n: u64, color: gpui::Hsla| {
            div()
                .flex()
                .flex_col()
                .min_w(px(150.))
                .child(div().flex().items_center().gap(px(6.)).child(div().w(px(10.)).h(px(2.)).rounded(px(1.)).bg(color)).child(small(label, &p)))
                .child(div().text_size(px(30.)).line_height(px(38.)).font_weight(FontWeight::SEMIBOLD).child(grouped(n)))
        };
        card(&p)
            .mt(px(20.))
            .p(px(16.))
            .flex_row()
            .items_end()
            .gap(px(18.))
            .child(number("Connections coming in", open_in, chart::in_color(&p)))
            .child(number("Connections going out", open_out, p.accent))
            .child(div().flex_1().min_w_0().child(chart::pair(tail(&self.live.open_in), tail(&self.live.open_out), 78., self.still, &p)))
    }

    pub fn port_page(&mut self, id: String, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let Some(port) = self.live.ports.iter().find(|x| x.reading.id == id).cloned() else {
            return div().child(self.back("Ports", Page::Ports, cx)).child(soft("This port is gone. It was unplugged or turned off.", &p).mt(px(12.)));
        };
        let r = &port.reading;
        let unit = r.unit.unwrap_or(Unit::Packets);
        let link = r.id.strip_prefix("link:").unwrap_or_default().to_string();
        let doors: Vec<(Door, DoorSum)> = self.live.doors.iter().filter(|(d, _)| !link.is_empty() && d.link == link).take(80).cloned().collect();
        let total = |label: &'static str, bytes_moved: u64, units: u64| {
            div().flex().flex_col().min_w(px(150.)).child(small(label, &p)).child(heading(bytes(bytes_moved as i64))).child(small(format!("{} {}", grouped(units), unit.label()), &p))
        };
        let note = match r.group {
            Group::Network => "Exact counts from the network adapter itself, as macOS reports them.",
            Group::Sound => "Samples sent to or taken from this port at the speed the sound hardware runs. While an app has it open, the hardware moves the same number every second, loud or quiet, so this line stays flat. trmbl never listens and never records.",
            Group::Storage => "Exact counts from the disk driver.",
            _ => "",
        };
        let check = (r.group == Group::Network && port.total_in.units + port.total_out.units >= 20).then(|| {
            format!("{} {}", settled("In", port.total_in, port.seen_received), settled("Out", port.total_out, port.seen_sent))
        });
        div()
            .flex()
            .flex_col()
            .child(self.back("Ports", Page::Ports, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(icon(&port).large().text_color(if port.moving() { p.accent } else { p.soft }))
                    .child(div().child(title(r.name.clone())).child(small(r.detail.clone(), &p))),
            )
            .child(
                card(&p)
                    .mt(px(18.))
                    .p(px(16.))
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .gap(px(24.))
                            .when(r.into.is_some(), |d| d.child(self.way("Coming in", port.now_in(), port.in_units, unit, chart::in_color(&p))))
                            .when(r.out.is_some(), |d| d.child(self.way("Going out", port.now_out(), port.out_units, unit, p.accent)))
                            .child(div().flex_1())
                            .when(r.into.is_some(), |d| d.child(total("In since trmbl opened", port.total_in.bytes, port.total_in.units)))
                            .when(r.out.is_some(), |d| d.child(total("Out since trmbl opened", port.total_out.bytes, port.total_out.units))),
                    )
                    .child(chart::pair(
                        if r.into.is_some() { port.in_rate.iter().map(|v| *v as f64).collect() } else { vec![] },
                        if r.out.is_some() { port.out_rate.iter().map(|v| *v as f64).collect() } else { vec![] },
                        180.,
                        self.still,
                        &p,
                    ))
                    .child(small(note, &p))
                    .children(check.map(|c| small(c, &p))),
            )
            .children([("Sending to it now", &port.out_apps), ("Taking from it now", &port.in_apps)].into_iter().filter(|(_, l)| !l.is_empty()).map(|(name, list)| {
                section(name).child(card(&p).p(px(16.)).gap(px(8.)).children(list.iter().map(|a| self.app_named(a, 20.))))
            }))
            .when(!link.is_empty(), |d| {
                d.child(section("What moves through it, door by door").child(match doors.is_empty() {
                    true => super::parts::empty("No connections through this port yet.", &p).into_any_element(),
                    false => card(&p).children(doors.iter().enumerate().map(|(i, (d, s))| self.door_row(i, d, s, cx))).into_any_element(),
                }))
            })
    }

    fn door_row(&self, i: usize, d: &Door, s: &DoorSum, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        let (fore, back) = tone(d.kind.sensitivity(), &p);
        let app = d.app.clone();
        let side = match d.direction {
            Direction::In => chart::in_color(&p),
            Direction::Out => p.accent,
            Direction::Both => p.soft,
        };
        div()
            .id(("door", i))
            .px(px(16.))
            .py(px(11.))
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .when(i > 0, |x| x.border_t_1().border_color(p.line))
            .hover(move |x| x.bg(p.hover))
            .child(
                div()
                    .w(px(92.))
                    .flex_none()
                    .child(div().flex().items_center().gap(px(6.)).child(div().w(px(10.)).h(px(2.)).rounded(px(1.)).bg(side)).child(div().font_weight(FontWeight::MEDIUM).child(format!("{} {}", if d.udp { "UDP" } else { "TCP" }, d.port))))
                    .child(small(d.direction.label(), &p)),
            )
            .child(div().w(px(150.)).flex_none().child(named(self.icon(&d.app, 18.), self.app_name(&d.app))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(3.))
                    .child(chip(d.kind.label(), fore, back))
                    .child(small(evidence(d), &p)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(div().font_weight(FontWeight::MEDIUM).child(format!("{} in, {} out", bytes(s.received), bytes(s.sent))))
                    .child(small(if s.open > 0 { format!("{} open now", s.open) } else { "Closed".to_string() }, &p)),
            )
            .on_click(cx.listener(move |x, _, _, cx| x.open_app(app.clone(), cx)))
    }
}

fn settled(side: &str, total: crate::ports::Way, seen: i64) -> String {
    let seen = (seen.max(0) as u64).min(total.bytes);
    let rest = total.bytes - seen;
    let each = rest / total.units.max(1);
    let tied = bytes(seen as i64);
    match (28..=90).contains(&each) {
        true => format!("{side}: {tied} tied to apps, plus {} of address labels, {each} bytes on each packet. Nothing is missing.", bytes(rest as i64)),
        false if each < 28 => format!("{side}: {tied} tied to apps."),
        false => format!("{side}: {tied} tied to apps. {} is address labels and traffic macOS does not tie to an app.", bytes(rest as i64)),
    }
}

pub fn grouped(n: u64) -> String {
    let text = n.to_string();
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i > 0 && (text.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_nothing_is_missing_only_when_the_rest_is_the_size_of_packet_labels() {
        let way = |bytes, units| crate::ports::Way { bytes, units };
        assert!(settled("In", way(166_148, 859), 109_225).ends_with("66 bytes on each packet. Nothing is missing."));
        assert!(settled("In", way(900_000, 859), 109_225).contains("does not tie to an app"));
        assert_eq!(settled("In", way(1_000, 10), 1_000), "In: 1.0 KB tied to apps.");
    }

    #[test]
    fn numbers_are_grouped_for_reading() {
        assert_eq!([0, 999, 1000, 48_000, 1_234_567].map(grouped), ["0", "999", "1,000", "48,000", "1,234,567"]);
    }
}
