use super::parts::{self, body, bytes, card, chip, count, filter_chip, heading, line_chart, mark, meter, named, primary, secondary, section, small, soft, title, tone};
use super::{chart, Filter, Page, Range, Shell, Watch};
use crate::blocks::Block;
use crate::apps::{self, AppClass, AppInfo};
use crate::inspect::What;
use crate::kinds::{Basis, Kind, Wire};
use crate::ledger::{Names, ReadRequest, Reading};
use crate::logos;
use crate::risk::{Level, Server};
use crate::store::{Amount, Bucket, Finding, Send};
use jiff::tz::TimeZone;
use jiff::Timestamp;
use gpui::prelude::*;
use gpui::{div, px, AnyElement, Context, Div, FontWeight, SharedString, Stateful};
use gpui_component::input::Input;
use gpui_component::{Icon, IconName, Sizable};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

mod agents;
mod installs;
#[cfg(test)]
mod tests;

pub fn clock(at: i64) -> String {
    clock_in(at, Timestamp::now(), &TimeZone::system())
}

pub fn span(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} min", seconds / 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

pub fn when(at: i64) -> String {
    when_in(at, Timestamp::now(), &TimeZone::system())
}

fn local(at: i64, now: Timestamp, tz: &TimeZone) -> Option<(jiff::ZonedDateTime, bool)> {
    let t = Timestamp::from_second(at).ok()?.to_zoned_datetime(tz.clone());
    let today = t.date() == now.to_zoned_datetime(tz.clone()).date();
    Some((t, today))
}

fn clock_in(at: i64, now: Timestamp, tz: &TimeZone) -> String {
    match local(at, now, tz) {
        Some((t, true)) => t.strftime("%-I:%M:%S %p").to_string(),
        Some((t, false)) => t.strftime("%b %-d %-I:%M %p").to_string(),
        None => String::new(),
    }
}

fn when_in(at: i64, now: Timestamp, tz: &TimeZone) -> String {
    match local(at, now, tz) {
        Some((t, true)) => format!("today at {}", t.strftime("%-I:%M %p")),
        Some((t, false)) => t.strftime("%b %-d, %-I:%M %p").to_string(),
        None => String::new(),
    }
}

pub fn hour_minute(at: i64) -> String {
    Timestamp::from_second(at).map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%-I:%M %p").to_string()).unwrap_or_default()
}

pub fn day_name(at: i64) -> String {
    Timestamp::from_second(at).map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%A, %b %-d").to_string()).unwrap_or_default()
}

pub fn midnight(now: i64, tz: &TimeZone) -> i64 {
    Timestamp::from_second(now)
        .ok()
        .and_then(|t| t.to_zoned_datetime(tz.clone()).start_of_day().ok())
        .map_or(now - 86400, |t| t.timestamp().as_second())
}

fn fallback_icon(app: Option<&AppInfo>) -> IconName {
    match app.map(|a| a.class) {
        Some(AppClass::System) => IconName::Settings2,
        Some(AppClass::Tool) => IconName::SquareTerminal,
        _ => IconName::Frame,
    }
}

fn join(names: &[String], most: usize) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n if n <= most => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
        n => format!("{} and {} more", names[..most].join(", "), n - most),
    }
}

fn stayed(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".local")
        || host.parse().is_ok_and(|ip| crate::classify::reach_of(ip) != crate::classify::Reach::Internet)
}

struct Summed {
    kind: Kind,
    bases: HashSet<Basis>,
    amount: Amount,
    companies: BTreeSet<String>,
}

impl Shell {
    pub fn icon(&self, id: &str, edge: f32) -> AnyElement {
        let dark = self.p.dark;
        let info = self.info(id);
        let special = info.and_then(|a| match a.class {
            AppClass::App => logos::app(a.bundle_id.as_deref(), dark),
            AppClass::System => logos::tool(&a.name, dark).filter(|_| a.name == "curl").or_else(|| logos::company("Apple", dark)),
            AppClass::Tool => logos::tool(&a.name, dark),
        });
        match special {
            Some(path) => div()
                .size(px(edge))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(gpui::img(path).size(px(edge * 0.8)))
                .into_any_element(),
            None => parts::app_icon(parts::icon_file(&self.engine.dir, id), fallback_icon(info), edge, &self.p),
        }
    }

    fn company_logo(&self, name: &str, edge: f32) -> AnyElement {
        mark(logos::company(name, self.p.dark), IconName::Building2, edge, &self.p)
    }

    fn server_logo(&self, server: &str, company: &str, edge: f32) -> AnyElement {
        mark(logos::server(server, company, self.p.dark), IconName::Globe, edge, &self.p)
    }

    fn company_named(&self, name: &str, edge: f32) -> Div {
        named(self.company_logo(name, edge), name.to_string())
    }

    pub fn app_named(&self, id: &str, edge: f32) -> Div {
        named(self.icon(id, edge), self.app_name(id))
    }

    fn level_chip(&self, level: Level) -> Div {
        let p = self.p;
        let (fore, back) = match level {
            Level::High => (p.bad, p.bad_tint),
            Level::Look => (p.warn, p.warn_tint),
            Level::Note => (p.accent, p.tint),
            Level::Clear => (p.good, p.good.opacity(0.13)),
        };
        chip(level.label(), fore, back)
    }

    fn wire_chip(&self, wire: Wire, port: u16) -> Option<Div> {
        let p = self.p;
        match wire {
            Wire::Plain => Some(chip("Not encrypted", p.bad, p.bad_tint)),
            Wire::OldTls => Some(chip("Outdated encryption", p.warn, p.warn_tint)),
            Wire::Unseen if crate::risk::plain_port(port).is_some() => Some(chip("Probably not encrypted", p.warn, p.warn_tint)),
            _ => None,
        }
    }

    fn kinds_of(&self, pick: impl Fn(&Bucket) -> bool) -> Vec<Summed> {
        let mut map: HashMap<Kind, Summed> = HashMap::new();
        for (b, a) in self.outside().filter(|(b, _)| pick(b)) {
            let s = map.entry(b.kind).or_insert_with(|| Summed {
                kind: b.kind,
                bases: HashSet::new(),
                amount: Amount::default(),
                companies: BTreeSet::new(),
            });
            s.amount += *a;
            s.bases.insert(b.basis);
            s.companies.insert(b.company.clone());
        }
        let mut out: Vec<Summed> = map.into_values().collect();
        out.sort_by(|a, b| b.amount.sent.cmp(&a.amount.sent).then(a.kind.cmp(&b.kind)));
        out
    }

    fn ranges(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let pill = |on: bool, d: Stateful<Div>| {
            d.px(px(10.))
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .when(on, |d| d.bg(p.tint).text_color(p.accent).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.soft).hover(move |s| s.bg(p.hover)))
        };
        let day = match self.range {
            Range::Day(start) => Some(start),
            _ => None,
        };
        div()
            .flex()
            .flex_none()
            .rounded(px(8.))
            .border_1()
            .border_color(p.line)
            .p(px(2.))
            .children(Range::ALL.map(|r| {
                pill(self.range == r, div().id(r.label())).child(r.label()).on_click(cx.listener(move |s, _, _, cx| {
                    s.range = r;
                    s.reload();
                    cx.notify();
                }))
            }))
            .children(day.map(|start| pill(true, div().id("range-day")).child(day_name(start))))
    }

    fn names_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let (head, text, button): (&str, String, Option<&str>) = match &self.live.names {
            Names::On => return None,
            Names::Starting => ("Starting", "Server names show up in a few seconds.".into(), None),
            Names::Off => (
                "See every server's name",
                "Right now you see each server's address and owner. Allow trmbl once, and you also see names and the kind of data.".into(),
                Some("Set up"),
            ),
            Names::Asking => ("Waiting for your password", "Approve the macOS prompt.".into(), None),
            Names::Failed(why) => ("Server names are off", why.clone(), Some("Set up")),
        };
        Some(
            card(&p)
                .p(px(16.))
                .flex_row()
                .items_center()
                .gap(px(16.))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).child(heading(head)).child(soft(text, &p)))
                .children(button.map(|b| {
                    primary("to-setup", b, &p).on_click(cx.listener(|s, _, _, cx| {
                        s.setup = true;
                        cx.notify();
                    }))
                })),
        )
    }

    pub fn now_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let mut apps: HashMap<String, Vec<(String, String, Kind)>> = HashMap::new();
        for s in &self.seen {
            let list = apps.entry(s.going.app.clone()).or_default();
            let item = (s.going.server.clone(), s.going.company.clone(), s.going.kind);
            if !list.contains(&item) {
                list.push(item);
            }
        }
        let sending = apps.len();
        let totals: HashMap<String, i64> = self.sent_by_app().into_iter().map(|(k, a)| (k, a.sent)).collect();
        let mut biggest: Vec<&(Bucket, Amount)> = self.outside().filter(|(_, a)| a.sent > 0).collect();
        biggest.sort_by(|x, y| y.1.sent.cmp(&x.1.sent));
        for (b, _) in biggest {
            let list = apps.entry(b.app.clone()).or_default();
            let item = (b.server().to_string(), b.company.clone(), b.kind);
            if list.len() < 5 && !list.contains(&item) {
                list.push(item);
            }
        }
        let mut rows: Vec<_> = apps.into_iter().collect();
        let recent = |id: &str| self.live.by_app.get(id).map(|l| l.iter().rev().take(20).sum::<u64>()).unwrap_or(0);
        let total = |id: &str| totals.get(id).copied().unwrap_or(0);
        rows.sort_by(|a, b| recent(&b.0).cmp(&recent(&a.0)).then(total(&b.0).cmp(&total(&a.0))).then(a.0.cmp(&b.0)));
        rows.truncate(40);
        let all: i64 = totals.values().sum();
        let phrase = self.range.phrase();
        let head = match all {
            0 => format!("Nothing has left this Mac {phrase}"),
            _ => format!("{} sent {} {phrase}", count(totals.values().filter(|v| **v > 0).count(), "app", "apps"), bytes(all)),
        };
        let now = match sending {
            0 => "No app is sending right now.".to_string(),
            1 => "1 app is sending right now.".to_string(),
            n => format!("{n} apps are sending right now."),
        };
        let sub = match self.sent_by_app().into_iter().next() {
            Some((id, a)) if all > 0 => format!("{now} The most came from {}, with {}. Counted while trmbl is running.", self.app_name(&id), bytes(a.sent)),
            _ => now,
        };
        let sub = if self.live.tunnel.is_none() { format!("{sub} No VPN is on.") } else { sub };
        let sub = if self.live.tor_on { format!("{sub} Tor is on.") } else { sub };
        let past = self.series(None);
        let past_peak = past.iter().copied().fold(0.0, f64::max);
        let span = match self.live.history.len() {
            n if n < 60 => format!("Sent each second, last {n} seconds"),
            n => format!("Sent each second, last {}", count(n / 60, "minute", "minutes")),
        };
        let standouts = self.standouts().count();
        let plain = self.data.servers.iter().filter(|s| !s.okay && s.open()).count();
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_start().gap(px(16.)).child(div().flex_1().min_w_0().child(title(head))).child(self.ranges(cx)))
            .child(soft(sub, &p).mt(px(6.)))
            .child(
                self.live_chart(span, cx),
            )
            .children(self.away_card())
            .children(self.look_back(cx))
            .children(self.plan_card())
            .when(all > 0, |d| {
                d.child(
                    card(&p)
                        .mt(px(12.))
                        .p(px(16.))
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().font_weight(FontWeight::MEDIUM).child(format!("Sent {phrase}")))
                                .child(div().flex_1())
                                .child(small(format!("{} in all", bytes(all)), &p)),
                        )
                        .child(line_chart(past, p.accent, p.line.opacity(0.7), 90., false))
                        .when(past_peak <= 0.0, |d| d.child(small("The line fills in as trmbl keeps watching.", &p))),
                )
            })
            .when(standouts > 0, |d| {
                let detail = match plain {
                    0 => "See what stands out about them, and which app is talking to them.".to_string(),
                    n => format!("{} may not be using encryption.", count(n, "server", "servers")),
                };
                d.child(
                    card(&p)
                        .mt(px(12.))
                        .p(px(16.))
                        .flex_row()
                        .items_center()
                        .gap(px(14.))
                        .child(Icon::new(IconName::TriangleAlert).text_color(p.warn))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(heading(match standouts {
                                    1 => "1 server is worth a look".to_string(),
                                    n => format!("{n} servers are worth a look"),
                                }))
                                .child(soft(detail, &p)),
                        )
                        .child(primary("to-risky", "Look", &p).on_click(cx.listener(|s, _, _, cx| s.go(Page::Risky, cx)))),
                )
            })
            .children(self.vpn_card(cx).map(|c| c.mt(px(12.))))
            .children(self.tor_card(cx).map(|c| c.mt(px(12.))))
            .children(self.names_card(cx).map(|c| c.mt(px(12.))))
            .child(section(format!("Who sent what, and where, {phrase}")).child(if rows.is_empty() {
                parts::empty("When an app sends something, it shows up here within a second.", &p).into_any_element()
            } else {
                card(&p)
                    .children(rows.into_iter().enumerate().map(|(i, (id, list))| {
                        let rate = self.live.by_app.get(&id).map(|l| l.iter().rev().take(5).sum::<u64>() / 5).unwrap_or(0);
                        let open = id.clone();
                        let line = self.live.by_app.get(&id).map(|l| l.iter().rev().take(60).rev().map(|v| *v as f64).collect()).unwrap_or_default();
                        let more = list.len().saturating_sub(4);
                        div()
                            .id(SharedString::from(format!("now-{id}")))
                            .px(px(16.))
                            .py(px(12.))
                            .flex()
                            .items_start()
                            .gap(px(12.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.line))
                            .hover(move |s| s.bg(p.hover))
                            .child(self.icon(&id, 32.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(div().font_weight(FontWeight::MEDIUM).child(self.app_name(&id)))
                                    .children(list.iter().take(4).map(|(server, company, kind)| {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .min_w_0()
                                            .text_size(px(12.))
                                            .child(named(self.server_logo(server, company, 14.), self.server_label(server, company)).flex_1())
                                            .child(div().flex_none().text_color(p.soft).child(kind.label()))
                                    }))
                                    .when(more > 0, |d| d.child(small(format!("and {more} more"), &p))),
                            )
                            .child(div().w(px(84.)).flex_none().child(line_chart(line, p.accent, gpui::transparent_black(), 26., false)))
                            .child(
                                div()
                                    .w(px(88.))
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .child(div().font_weight(FontWeight::MEDIUM).child(format!("{}/s", bytes(rate as i64))))
                                    .child(small(format!("{} total", bytes(totals.get(&id).copied().unwrap_or(0))), &p)),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| s.open_app(open.clone(), cx)))
                    }))
                    .into_any_element()
            }))
    }

    fn live_chart(&self, span: String, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let len = self.live.history.len();
        let picked: Vec<(usize, String)> = self.slots.iter().map(|(i, id)| (i, id.clone())).collect();
        let shown = |id: &str| chart::smooth(&chart::fit(self.live.by_app.get(id).unwrap_or(&Default::default()), len));
        let mut series: Vec<(Option<String>, chart::Series)> = picked
            .iter()
            .map(|(slot, id)| (Some(id.clone()), chart::Series { color: chart::color(*slot, &p), points: shown(id) }))
            .collect();
        let total = chart::smooth(&self.live.history.iter().map(|v| *v as f64).collect::<Vec<_>>());
        let total_peak = total.iter().copied().fold(0.0, f64::max);
        let rest: Vec<f64> = (0..len).map(|i| (total[i] - series.iter().map(|s| s.1.points[i]).sum::<f64>()).max(0.0)).collect();
        if rest.iter().any(|v| *v >= 1.0) {
            series.push((None, chart::Series { color: p.soft, points: rest }));
        }
        let key = |id: &Option<String>, color: gpui::Hsla, value: f64, strong: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().w(px(12.)).h(px(2.)).rounded(px(1.)).bg(color))
                .child(match id {
                    Some(id) => self.app_named(id, 16.),
                    None => named(mark(None, IconName::Ellipsis, 14., &p), "Everything else"),
                })
                .child(div().text_color(if strong { p.text } else { p.soft }).font_weight(FontWeight::MEDIUM).child(format!("{}/s", bytes(value as i64))))
        };
        let tip = self.hover.filter(|_| len > 1).map(|x| {
            let i = (x * (len - 1) as f32).round() as usize;
            let ago = len - 1 - i;
            let mut rows: Vec<_> = series.iter().map(|(id, s)| (id.clone(), s.color, s.points[i])).collect();
            rows.sort_by(|a, b| b.2.total_cmp(&a.2));
            let side = if x > 0.6 { div().left(px(74.)) } else { div().right(px(16.)) };
            side.absolute()
                .top(px(4.))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(5.))
                .rounded(px(8.))
                .border_1()
                .border_color(p.line)
                .bg(p.card)
                .shadow_md()
                .child(small(if ago == 0 { "Now".to_string() } else { format!("{ago} seconds ago") }, &p))
                .children(rows.into_iter().map(|(id, c, v)| key(&id, c, v, true)))
        });
        let legend: Vec<Div> = series.iter().map(|(id, s)| key(id, s.color, s.points.last().copied().unwrap_or(0.0), false)).collect();
        let lines = series.into_iter().map(|(_, s)| s).collect();
        let plot = self.plot.clone();
        card(&p)
            .mt(px(20.))
            .p(px(16.))
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(7.)).rounded(px(4.)).bg(p.good))
                    .child(div().font_weight(FontWeight::MEDIUM).child("Live"))
                    .child(small(span, &p))
                    .child(div().flex_1())
                    .child(small(format!("Peak {}/s", bytes(total_peak as i64)), &p)),
            )
            .child(
                div()
                    .id("live-chart")
                    .relative()
                    .child(chart::live(lines, self.hover, self.still, self.plot.clone(), &p))
                    .children(tip)
                    .on_mouse_move(cx.listener(move |s, e: &gpui::MouseMoveEvent, _, cx| {
                        let b = plot.get();
                        let x = f32::from(e.position.x - b.origin.x) / (f32::from(b.size.width) - 14.0).max(1.0);
                        s.hover = (0.0..=1.02).contains(&x).then(|| x.clamp(0.0, 1.0));
                        cx.notify();
                    }))
                    .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                        if !inside {
                            s.hover = None;
                            cx.notify();
                        }
                    })),
            )
            .child(div().flex().flex_wrap().gap_x(px(18.)).gap_y(px(6.)).children(legend))
            .child(small("Each point averages 3 seconds. The scale is stretched near zero so small senders show.", &p))
    }

    fn tor_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        if !self.live.tor_on {
            return None;
        }
        let (into, out) = (self.live.tor_in.back().copied().unwrap_or(0), self.live.tor_out.back().copied().unwrap_or(0));
        let head = match self.live.tor_relays {
            0 => "Tor is on".to_string(),
            n => format!("Tor is on, through {} right now", count(n, "entry relay", "entry relays")),
        };
        let tail = |l: &std::collections::VecDeque<u64>| l.iter().skip(l.len().saturating_sub(90)).map(|v| *v as f64).collect::<Vec<_>>();
        Some(
            card(&p)
                .p(px(16.))
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(mark(logos::company("Tor", p.dark), IconName::EyeOff, 22., &p))
                        .child(div().flex_1().min_w_0().child(heading(head)).child(soft("Which sites it reaches cannot be seen here, and trmbl does not try.", &p)))
                        .child(secondary("tor-servers", "See the relays", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.go(Page::Servers, cx);
                            s.filter = Filter::Hops;
                        }))),
                )
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(18.))
                        .child(self.flow_rate("Coming in", into, chart::in_color(&p)))
                        .child(self.flow_rate("Going out", out, p.accent))
                        .child(div().flex_1().min_w_0().child(chart::pair(tail(&self.live.tor_in), tail(&self.live.tor_out), 60., self.still, &p))),
                )
                .children(self.live.tor.iter().map(|u| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(self.app_named(&u.app, 18.).flex_1())
                        .child(small(format!("{}/s in, {}/s out", bytes(u.in_rate as i64), bytes(u.out_rate as i64)), &p))
                })),
        )
    }

    fn flow_rate(&self, label: &'static str, now: u64, color: gpui::Hsla) -> Div {
        let p = self.p;
        div()
            .flex()
            .flex_col()
            .min_w(px(112.))
            .child(div().flex().items_center().gap(px(6.)).child(div().w(px(10.)).h(px(2.)).rounded(px(1.)).bg(color)).child(small(label, &p)))
            .child(div().text_size(px(19.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).child(format!("{}/s", bytes(now as i64))))
    }

    fn vpn_card(&self, _cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let mut carriers: HashMap<&str, (i64, &Bucket)> = HashMap::new();
        for (b, a) in self.data.traffic.iter().filter(|(b, _)| b.kind == Kind::Vpn && !b.lan) {
            let e = carriers.entry(b.app.as_str()).or_insert((0, b));
            e.0 += a.sent;
            e.1 = b;
        }
        let best = carriers.into_iter().max_by_key(|(_, (sent, _))| *sent);
        let tunnel = self.live.tunnel.as_ref()?;
        let (icon, head) = match &best {
            Some((id, _)) => (self.icon(id, 32.), format!("{} is carrying your traffic", self.app_name(id))),
            None => (mark(None, IconName::Globe, 26., &p), "A VPN is carrying your traffic".to_string()),
        };
        let to = match &best {
            Some((_, (_, b))) => {
                let country = self.data.servers.iter().find(|s| s.name == b.server()).and_then(|s| s.country);
                match country {
                    Some(c) => format!(" It goes first to {} in {} {c}.", b.server(), crate::owners::flag(c)),
                    None => format!(" It goes first to {}.", b.server()),
                }
            }
            None => String::new(),
        };
        Some(card(&p).p(px(16.)).flex_row().items_center().gap(px(14.)).child(icon).child(
            div().flex_1().min_w_0().child(heading(head)).child(soft(
                format!("Found because this Mac reaches the internet through {tunnel}.{to} Your network cannot see which servers you use, but the VPN company can."),
                &p,
            )),
        ))
    }

    fn server_label(&self, server: &str, company: &str) -> String {
        if server.parse::<std::net::IpAddr>().is_ok() && company != server {
            return format!("{company}, at {server}");
        }
        server.to_string()
    }

    pub fn apps_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let find = self.typed(&self.fields.search, cx).to_lowercase();
        let rows: Vec<(String, Amount)> = self
            .sent_by_app()
            .into_iter()
            .filter(|(id, a)| a.sent > 0 && (find.is_empty() || self.app_name(id).to_lowercase().contains(&find)))
            .collect();
        let most = rows.first().map(|r| r.1.sent).unwrap_or(1).max(1);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().child(title(format!("{} sent data out {}", count(rows.len(), "app", "apps"), self.range.phrase()))))
                    .child(self.ranges(cx)),
            )
            .child(div().mt(px(16.)).w(px(280.)).child(Input::new(&self.fields.search)))
            .child(div().mt(px(14.)).child(if rows.is_empty() {
                parts::empty("No app matches.", &p).into_any_element()
            } else {
                card(&p)
                    .children(rows.into_iter().enumerate().map(|(i, (id, amount))| {
                        let kinds = self.kinds_of(|b| b.app == id);
                        let companies: BTreeSet<String> = kinds.iter().flat_map(|k| k.companies.iter().cloned()).collect();
                        let found = self.data.findings.iter().filter(|f| f.app == id && f.yours && !stayed(&f.host)).count();
                        let open = id.clone();
                        div()
                            .id(SharedString::from(format!("app-{id}")))
                            .px(px(16.))
                            .py(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.line))
                            .hover(move |s| s.bg(p.hover))
                            .child(self.icon(&id, 32.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(div().font_weight(FontWeight::MEDIUM).child(self.app_name(&id)))
                                            .children(companies.iter().take(6).map(|c| self.company_logo(c, 14.)))
                                            .when(found > 0, |d| d.child(chip("Names this Mac", p.warn, p.warn_tint))),
                                    )
                                    .child(div().flex().flex_wrap().gap(px(5.)).children(kinds.iter().filter(|k| k.amount.sent > 0).take(3).map(|k| {
                                        let (fore, back) = tone(k.kind.sensitivity(), &p);
                                        chip(k.kind.label(), fore, back)
                                    }))),
                            )
                            .child(
                                div()
                                    .w(px(150.))
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .items_baseline()
                                            .child(div().font_weight(FontWeight::MEDIUM).child(bytes(amount.sent)))
                                            .child(small(count(companies.len(), "place", "places"), &p)),
                                    )
                                    .child(meter(amount.sent as f32 / most as f32, p.accent, &p)),
                            )
                            .child(Icon::new(IconName::ChevronRight).small().text_color(p.soft))
                            .on_click(cx.listener(move |s, _, _, cx| s.open_app(open.clone(), cx)))
                    }))
                    .into_any_element()
            }))
    }

    pub fn back(&self, text: &'static str, page: Page, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        div()
            .id("back")
            .debug_selector(|| "back".to_string())
            .flex()
            .items_center()
            .gap(px(4.))
            .mb(px(14.))
            .text_color(p.soft)
            .cursor_pointer()
            .hover(move |s| s.text_color(p.text))
            .child(Icon::new(IconName::ChevronLeft).small())
            .child(text)
            .on_click(cx.listener(move |s, _, _, cx| s.go(page, cx)))
    }

    pub fn back_to(&self, text: &'static str, page: Page, cx: &mut Context<Self>) -> AnyElement {
        self.back(text, page, cx).into_any_element()
    }

    pub fn app_page(&mut self, id: String, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let kinds = self.kinds_of(|b| b.app == id);
        let mut total = Amount::default();
        for k in &kinds {
            total += k.amount;
        }
        let info = self.info(&id).cloned();
        let about = match &info {
            Some(a) => match &a.via {
                Some(v) if *v != a.name => format!("{}, started from {v}. {}.", a.class.label(), a.signer.label()),
                _ => format!("{}. {}.", a.class.label(), a.signer.label()),
            },
            None => String::new(),
        };
        let servers: HashSet<&str> = self.outside().filter(|(b, a)| b.app == id && a.sent > 0).map(|(b, _)| b.server()).collect();
        let summary = format!(
            "Sent {} to {} {}, and received {}.",
            bytes(total.sent),
            count(servers.len(), "server", "servers"),
            self.range.phrase(),
            bytes(total.received)
        );
        let findings: Vec<Finding> = self.data.findings.iter().filter(|f| f.app == id).cloned().collect();
        let most = kinds.first().map(|k| k.amount.sent).unwrap_or(1).max(1);
        let watch = info.as_ref().filter(|a| a.class == AppClass::App && apps::can_watch(&a.path)).map(|a| Watch::App {
            id: a.bundle_id.clone().unwrap_or_default(),
            path: a.path.clone(),
            name: a.name.clone(),
        });
        let sends: Vec<Send> = self.data.sends.iter().filter(|s| s.app == id).take(60).cloned().collect();
        let local: i64 = self.data.traffic.iter().filter(|(b, _)| b.app == id && b.lan).map(|(_, a)| a.sent).sum();
        div()
            .flex()
            .flex_col()
            .child(self.back("Apps", Page::Apps, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(self.icon(&id, 48.))
                    .child(div().flex_1().min_w_0().child(title(self.app_name(&id))).child(small(about, &p)))
                    .child(self.ranges(cx)),
            )
            .child(soft(summary, &p).mt(px(12.)))
            .child(
                card(&p)
                    .mt(px(16.))
                    .p(px(16.))
                    .gap(px(8.))
                    .child(small(format!("Sent {}", self.range.phrase()), &p))
                    .child(line_chart(self.series(Some(&id)), p.accent, p.line.opacity(0.6), 90., true)),
            )
            .children(watch.map(|w| {
                card(&p)
                    .mt(px(12.))
                    .p(px(16.))
                    .flex_row()
                    .items_center()
                    .gap(px(14.))
                    .child(div().flex_1().min_w_0().child(heading("See what is inside")).child(soft("Open it again with trmbl watching, and read each thing it sends.", &p)))
                    .child(primary("watch-this", "Watch it", &p).on_click(cx.listener(move |s, _, _, cx| {
                        let watch = w.clone();
                        s.go(Page::Contents, cx);
                        s.ask = Some(watch);
                        cx.notify();
                    })))
            }))
            .child(section("Which servers it sends to").child(self.app_servers(&id, cx)))
            .when(local > 0, |d| d.child(small(format!("It also sent {} to devices on your own network, which does not count as leaving.", bytes(local)), &p).mt(px(8.))))
            .child(section("What kind of data").child(if kinds.is_empty() {
                parts::empty("Nothing in this period.", &p)
            } else {
                card(&p).children(kinds.iter().enumerate().map(|(i, k)| {
                    let (fore, back) = tone(k.kind.sensitivity(), &p);
                    let basis: Vec<&str> = [Basis::Name, Basis::Started, Basis::Port, Basis::App, Basis::Address]
                        .into_iter()
                        .filter(|b| k.bases.contains(b))
                        .map(|b| b.label())
                        .collect();
                    div()
                        .px(px(16.))
                        .py(px(13.))
                        .flex()
                        .gap(px(16.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.line))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(div().font_weight(FontWeight::MEDIUM).child(k.kind.label()))
                                        .child(chip(basis.join(". "), fore, back)),
                                )
                                .child(soft(k.kind.explain(), &p))
                                .child(div().flex().flex_wrap().gap(px(12.)).text_size(px(12.)).children(k.companies.iter().take(8).map(|c| self.company_named(c, 14.)))),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .flex_none()
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .child(div().font_weight(FontWeight::MEDIUM).text_right().child(bytes(k.amount.sent)))
                                .child(meter(k.amount.sent as f32 / most as f32, fore, &p)),
                        )
                }))
            }))
            .child(section("What was inside").child(self.inside(Some(&id), None, &findings, cx)))
            .child(section("Each time it sent something").child(self.send_list(&sends, false, cx)))
            .children(info.filter(|a| !a.path.is_empty()).map(|a| small(a.path, &p).mt(px(18.))))
    }

    fn app_servers(&self, app: &str, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        struct At {
            company: String,
            amount: Amount,
            addresses: BTreeSet<String>,
            ports: BTreeSet<u16>,
            processes: BTreeSet<String>,
            kinds: BTreeSet<Kind>,
            wires: BTreeSet<Wire>,
            guessed: bool,
        }
        let mut map: BTreeMap<String, At> = BTreeMap::new();
        for (b, a) in self.outside().filter(|(b, a)| b.app == app && a.sent > 0) {
            let e = map.entry(b.server().to_string()).or_insert_with(|| At {
                company: b.company.clone(),
                amount: Amount::default(),
                addresses: BTreeSet::new(),
                ports: BTreeSet::new(),
                processes: BTreeSet::new(),
                kinds: BTreeSet::new(),
                wires: BTreeSet::new(),
                guessed: b.host.is_empty() && !b.likely.is_empty(),
            });
            e.amount += *a;
            e.addresses.insert(b.address.clone());
            e.ports.insert(b.port);
            e.processes.insert(b.process.clone());
            e.kinds.insert(b.kind);
            e.wires.insert(b.wire);
        }
        let mut rows: Vec<_> = map.into_iter().collect();
        rows.sort_by(|a, b| b.1.amount.sent.cmp(&a.1.amount.sent).then(a.0.cmp(&b.0)));
        if rows.is_empty() {
            return parts::empty("Nothing in this period.", &p);
        }
        card(&p).children(rows.into_iter().take(80).enumerate().map(|(i, (server, at))| {
            let open = server.clone();
            let level = self.data.servers.iter().find(|s| s.name == server).filter(|s| !s.okay).map(|s| s.level()).filter(|l| *l <= Level::Look);
            let addresses: Vec<String> = at.addresses.into_iter().filter(|a| !a.is_empty() && *a != server).collect();
            let ports: Vec<String> = at.ports.iter().filter(|p| **p > 0).map(u16::to_string).collect();
            let mut facts = vec![];
            if !addresses.is_empty() {
                facts.push(join(&addresses, 2));
            }
            if !ports.is_empty() {
                facts.push(format!("port {}", join(&ports, 3)));
            }
            let processes: Vec<String> = at.processes.into_iter().filter(|x| !x.is_empty()).collect();
            if !processes.is_empty() {
                facts.push(format!("by {}", join(&processes, 2)));
            }
            let wire = at.wires.iter().find_map(|w| self.wire_chip(*w, at.ports.iter().next().copied().unwrap_or(0)));
            let shown = if at.guessed { format!("Probably {server}") } else { self.server_label(&server, &at.company) };
            div()
                .id(SharedString::from(format!("server-{server}")))
                .px(px(16.))
                .py(px(11.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .when(i > 0, |d| d.border_t_1().border_color(p.line))
                .hover(move |s| s.bg(p.hover))
                .child(self.server_logo(&server, &at.company, 22.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.))
                                .child(div().font_weight(FontWeight::MEDIUM).child(shown))
                                .children(wire)
                                .children(level.map(|l| self.level_chip(l))),
                        )
                        .child(small(at.kinds.iter().map(|k| k.label()).collect::<Vec<_>>().join(", "), &p).text_color(p.text))
                        .child(small(facts.join(" · "), &p)),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(div().font_weight(FontWeight::MEDIUM).child(bytes(at.amount.sent)))
                        .child(small(format!("{} back", bytes(at.amount.received)), &p)),
                )
                .on_click(cx.listener(move |s, _, _, cx| s.open_server(open.clone(), cx)))
        }))
    }

    fn send_list(&self, sends: &[Send], show_app: bool, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        if sends.is_empty() {
            return parts::empty("Nothing yet.", &p);
        }
        card(&p).children(sends.iter().enumerate().map(|(i, s)| {
            let open = s.server().to_string();
            div()
                .id(("send", i))
                .px(px(16.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(12.))
                .text_size(px(12.5))
                .cursor_pointer()
                .when(i > 0, |d| d.border_t_1().border_color(p.line))
                .hover(move |st| st.bg(p.hover))
                .child(small(clock(s.at), &p).w(px(84.)).flex_none())
                .when(show_app, |d| d.child(self.app_named(&s.app, 16.).w(px(160.)).flex_none()))
                .child(named(self.server_logo(s.server(), &s.company, 14.), self.server_label(s.server(), &s.company)).flex_1())
                .children(self.wire_chip(s.wire, s.port))
                .child(small(s.kind.label(), &p).flex_none())
                .child(div().w(px(64.)).flex_none().text_right().child(bytes(s.sent)))
                .on_click(cx.listener(move |st, _, _, cx| st.open_server(open.clone(), cx)))
        }))
    }

    pub fn sends_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let find = self.typed(&self.fields.search, cx).to_lowercase();
        let matches = |s: &&Send| {
            find.is_empty()
                || s.server().to_lowercase().contains(&find)
                || s.company.to_lowercase().contains(&find)
                || self.app_name(&s.app).to_lowercase().contains(&find)
        };
        let country = self.country;
        let places: HashMap<&str, &'static str> = self.data.servers.iter().filter_map(|s| Some((s.name.as_str(), s.country?))).collect();
        let here = |s: &&Send| country.is_none_or(|c| places.get(s.server()).copied() == Some(c));
        let total = self.data.sends.iter().filter(matches).filter(here).count();
        let sends: Vec<Send> = self.data.sends.iter().filter(matches).filter(here).take(200).cloned().collect();
        let mapped: Vec<Server> = self.data.servers.clone();
        let world = self.world_card(&mapped, cx);
        let head = match total {
            0 => "Nothing sent in this period".to_string(),
            n if n >= 20_000 => "The latest 20,000 sends".to_string(),
            n => format!("Your Mac sent something {}", count(n, "time", "times")),
        };
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_start().gap(px(16.)).child(div().flex_1().min_w_0().child(title(head))).child(self.ranges(cx)))
            .child(soft("Newest first. What one app sends to one server within 5 seconds is one line. Kept for 7 days.", &p).mt(px(6.)))
            .children(world.map(|w| w.mt(px(16.))))
            .when_some(country, |d, c| {
                d.child(div().mt(px(12.)).flex().child(filter_chip("sends-country", format!("{} Only {c}  ×", crate::owners::flag(c)), true, &p).on_click(cx.listener(|s, _, _, cx| {
                    s.country = None;
                    cx.notify();
                }))))
            })
            .child(div().mt(px(16.)).w(px(280.)).child(Input::new(&self.fields.search)))
            .child(div().mt(px(14.)).child(self.send_list(&sends, true, cx)))
            .when(total > 200, |d| d.child(small("Showing the newest 200. Use Find to narrow it down.", &p).mt(px(10.))))
    }

    fn server_row(&self, i: usize, s: &Server, prefix: &str, why: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        let open = s.name.clone();
        let place = match s.country {
            None if s.company == s.name => String::new(),
            Some(c) if s.company != s.name => format!("{}, {} {c}", s.company, crate::owners::flag(c)),
            Some(c) => format!("{} {c}", crate::owners::flag(c)),
            None => s.company.clone(),
        };
        let mut apps: Vec<&String> = s.senders.keys().map(|(a, _)| a).collect();
        apps.dedup();
        let shown = if s.guessed { format!("Probably {}", s.name) } else { s.name.clone() };
        let key = format!("{prefix}-{}", s.name);
        let selector = key.clone();
        div()
            .id(SharedString::from(key))
            .debug_selector(move || selector)
            .px(px(16.))
            .py(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .when(i > 0, |d| d.border_t_1().border_color(p.line))
            .hover(move |st| st.bg(p.hover))
            .child(self.server_logo(&s.name, &s.company, 24.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child(shown)).child(self.level_chip(s.level())).when(self.blocked_by(&s.name, &s.company, s.country).is_some(), |d| d.child(chip("Blocked", p.bad, p.bad_tint))))
                    .when(!place.is_empty(), |d| d.child(small(place, &p)))
                    .when(why, |d| {
                        d.children(s.reasons.iter().filter(|r| r.level <= Level::Look).take(3).map(|r| body(format!("{}: {}", r.title, r.detail)).text_size(px(12.5))))
                    })
                    .when(!why && !s.reasons.is_empty(), |d| d.child(small(s.reasons.iter().take(3).map(|r| r.title.clone()).collect::<Vec<_>>().join(", "), &p))),
            )
            .child(div().flex().flex_none().gap(px(4.)).children(apps.into_iter().take(4).map(|a| self.icon(a, 20.))))
            .child(div().w(px(70.)).flex_none().text_right().font_weight(FontWeight::MEDIUM).child(bytes(s.amount.sent)))
            .on_click(cx.listener(move |st, _, _, cx| st.open_server(open.clone(), cx)))
    }

    pub fn servers_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let find = self.typed(&self.fields.search, cx).to_lowercase();
        let filter = self.filter;
        let country = self.country;
        let rows: Vec<Server> = self
            .data
            .servers
            .iter()
            .filter(|s| filter.keeps(s) && country.is_none_or(|c| s.country == Some(c)))
            .filter(|s| {
                find.is_empty()
                    || s.name.to_lowercase().contains(&find)
                    || s.company.to_lowercase().contains(&find)
                    || s.addresses.iter().any(|a| a.contains(&find))
                    || s.senders.keys().any(|(a, _)| self.app_name(a).to_lowercase().contains(&find))
            })
            .cloned()
            .collect();
        let mut countries: BTreeMap<&'static str, usize> = BTreeMap::new();
        for s in self.data.servers.iter().filter(|s| filter.keeps(s)) {
            if let Some(c) = s.country {
                *countries.entry(c).or_default() += 1;
            }
        }
        let mut countries: Vec<_> = countries.into_iter().collect();
        countries.sort_by_key(|(c, n)| (std::cmp::Reverse(*n), *c));
        let mapped: Vec<Server> = self.data.servers.iter().filter(|s| filter.keeps(s)).cloned().collect();
        let world = self.world_card(&mapped, cx);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().child(title(format!("Your Mac talked to {} {}", count(self.data.servers.len(), "server", "servers"), self.range.phrase()))))
                    .child(self.ranges(cx)),
            )
            .children(world.map(|w| w.mt(px(16.))))
            .child(div().mt(px(16.)).w(px(280.)).child(Input::new(&self.fields.search)))
            .child(div().mt(px(12.)).flex().flex_wrap().gap(px(6.)).children(Filter::ALL.map(|f| {
                let n = self.data.servers.iter().filter(|s| f.keeps(s)).count();
                filter_chip(SharedString::from(format!("filter-{}", f.label())), format!("{} {n}", f.label()), filter == f, &p).on_click(cx.listener(move |s, _, _, cx| {
                    s.filter = f;
                    s.country = None;
                    cx.notify();
                }))
            })))
            .when(countries.len() > 1, |d| {
                d.child(div().mt(px(8.)).flex().flex_wrap().gap(px(6.)).children(countries.into_iter().take(10).map(|(c, n)| {
                    let on = country == Some(c);
                    filter_chip(SharedString::from(format!("country-{c}")), format!("{} {c} {n}", crate::owners::flag(c)), on, &p).on_click(cx.listener(move |s, _, _, cx| {
                        s.country = if on { None } else { Some(c) };
                        cx.notify();
                    }))
                })))
            })
            .when_some(country, |d, c| d.child(div().mt(px(10.)).flex().child(self.block_button("country", Block::Country(c.to_string()), cx))).children(self.block_asking(cx)).children(self.block_problem()))
            .child(div().mt(px(14.)).child(if rows.is_empty() {
                parts::empty("No server matches.", &p)
            } else {
                let cards: Vec<_> = rows.iter().take(150).enumerate().map(|(i, s)| self.server_row(i, s, "row", false, cx)).collect();
                card(&p).children(cards)
            }))
    }

    pub fn risky_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let of = |level: Level| -> Vec<Server> { self.data.servers.iter().filter(|s| !s.okay && s.level() == level).cloned().collect() };
        let (high, look) = (of(Level::High), of(Level::Look));
        let known: Vec<Server> = self.data.servers.iter().filter(|s| s.okay).cloned().collect();
        let notices: Vec<crate::notices::Notice> = self.live.notices.iter().filter(|n| n.stands_out()).cloned().collect();
        let high_n = high.len() + notices.iter().filter(|n| n.level == Level::High).count();
        let look_n = look.len() + notices.iter().filter(|n| n.level == Level::Look).count();
        let head = match (high_n, look_n) {
            (0, 0) => "Nothing stands out".to_string(),
            (0, n) => format!("{} worth a look", count(n, "thing is", "things are")),
            (n, _) => format!("{} high risk", count(n, "thing looks", "things look")),
        };
        let group = |name: &'static str, list: &[Server], cx: &mut Context<Self>| {
            let cards: Vec<_> = list.iter().take(100).enumerate().map(|(i, s)| self.server_row(i, s, "risky", true, cx)).collect();
            section(name).child(card(&p).children(cards))
        };
        let areas: Vec<(crate::notices::Area, Vec<crate::notices::Notice>)> = [crate::notices::Area::Network, crate::notices::Area::Mac]
            .into_iter()
            .map(|a| (a, notices.iter().filter(|n| n.area == a).cloned().collect::<Vec<_>>()))
            .filter(|(_, l)| !l.is_empty())
            .collect();
        let areas: Vec<Div> = areas.into_iter().map(|(a, list)| section(a.heading()).child(self.notice_card(&list, cx))).collect();
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_start().gap(px(16.)).child(div().flex_1().min_w_0().child(title(head))).child(self.ranges(cx)))
            .child(soft("Each thing here has a reason you can check yourself. A reason is not proof of harm, and something that is not here is not proven safe.", &p).mt(px(6.)))
            .when(!self.names_on(), |d| {
                d.children(self.names_card(cx).map(|c| c.mt(px(14.))))
            })
            .children(areas)
            .when(!high.is_empty(), |d| d.child(group("High risk servers", &high, cx)))
            .when(!look.is_empty(), |d| d.child(group("Servers worth a look", &look, cx)))
            .when(!known.is_empty(), |d| d.child(group("Servers you said you know", &known, cx)))
    }

    pub fn server_page(&mut self, name: String, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let back = if self.page == Page::Risky { ("Worth a look", Page::Risky) } else { ("Servers", Page::Servers) };
        let Some(s) = self.data.servers.iter().find(|s| s.name == name).cloned() else {
            return div()
                .child(self.back_to(back.0, back.1, cx))
                .child(title(name))
                .child(soft("Nothing was sent to it in this period.", &p).mt(px(8.)))
                .child(div().mt(px(14.)).flex().child(self.ranges(cx)));
        };
        let sends: Vec<Send> = self.data.sends.iter().filter(|x| x.server() == name).cloned().collect();
        let findings: Vec<Finding> = self.data.findings.iter().filter(|f| f.host == name).cloned().collect();
        let mut by_app: BTreeMap<String, (i64, BTreeSet<String>)> = BTreeMap::new();
        for ((app, process), sent) in &s.senders {
            let e = by_app.entry(app.clone()).or_default();
            e.0 += sent;
            e.1.insert(process.clone());
        }
        let who: Vec<String> = by_app.keys().map(|a| self.app_name(a)).collect();
        let sentence = format!("{} sent {} here {}, and got {} back.", join(&who, 3), bytes(s.amount.sent), self.range.phrase(), bytes(s.amount.received));
        let list = |v: &BTreeSet<String>| v.iter().cloned().collect::<Vec<_>>();
        let ports: Vec<String> = s.ports.iter().map(u16::to_string).collect();
        let wires: Vec<&str> = s.wires.iter().map(|w| w.label()).collect();
        let mut facts: Vec<(&'static str, String)> = vec![
            ("Name", if s.guessed { format!("{} (from how the app was started, not seen on the wire)", s.name) } else { s.name.clone() }),
            ("Addresses", join(&list(&s.addresses), 12)),
            ("Ports", ports.join(", ")),
            ("Encryption", wires.join(", ")),
            ("Data", s.kinds.iter().map(|k| k.label()).collect::<Vec<_>>().join(", ")),
            ("Network", s.network.map(|n| format!("{}, AS{n}", s.network_name)).unwrap_or_else(|| "Not in the public list".into())),
            (
                "Country",
                match (s.country, s.block_only) {
                    (Some(c), false) => format!("{} {c}, where the network is registered", crate::owners::flag(c)),
                    (Some(c), true) => format!("{} {c}, where this block of addresses was given out", crate::owners::flag(c)),
                    (None, _) => "Not listed anywhere public".into(),
                },
            ),
            ("VPN, proxy or Tor", s.hop.as_ref().map(|h| h.1.clone()).unwrap_or_else(|| "No sign of one".into())),
            ("First seen", s.first.map(when).unwrap_or_default()),
            ("Last seen", when(s.last)),
        ];
        facts.retain(|f| !f.1.is_empty());
        let copy = facts.iter().map(|(k, v)| format!("{k}: {v}")).chain(s.reasons.iter().map(|r| format!("{}: {}. {}", r.level.label(), r.title, r.detail))).collect::<Vec<_>>().join("\n");
        let ask = ai_prompt(&sentence, &facts, &s.reasons);
        let okay = s.okay;
        let key = name.clone();
        let mut line = vec![0.0; 72];
        if let (Some(a), Some(b)) = (sends.last().map(|x| x.at), sends.first().map(|x| x.at)) {
            let span = (b - a).max(1) as f64;
            for x in &sends {
                line[(((x.at - a) as f64 / span * 71.0) as usize).min(71)] += x.sent as f64;
            }
        }
        div()
            .flex()
            .flex_col()
            .child(self.back_to(back.0, back.1, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(self.server_logo(&s.name, &s.company, 40.))
                    .child(div().flex_1().min_w_0().child(title(s.name.clone())).when(s.company != s.name, |d| d.child(self.company_named(&s.company, 14.).text_size(px(12.)).text_color(p.soft))))
                    .child(self.level_chip(s.level()))
                    .when_some(self.blocked_by(&s.name, &s.company, s.country), |d, b| d.child(chip(if b.name() == s.name { "Blocked".to_string() } else { format!("Blocked: {}", b.label()) }, p.bad, p.bad_tint))),
            )
            .child(soft(sentence, &p).mt(px(12.)))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .gap(px(8.))
                    .when(okay || s.level() <= Level::Look, |d| d.child({
                        let b = if okay { secondary("okay", "Stop treating it as known", &p) } else { primary("okay", "I know this one", &p) };
                        b.on_click(cx.listener(move |st, _, _, cx| {
                            if let Ok(store) = st.engine.store.lock() {
                                let _ = store.set_okay(&key, !okay);
                            }
                            st.reload();
                            cx.notify();
                        }))
                    }))
                    .child(self.copy_button("copy-facts", "Copy the facts", Icon::new(IconName::Copy), copy, cx))
                    .child(self.copy_button("copy-prompt", "Copy prompt", Icon::empty().path("brand/sparkles.svg"), ask, cx))
                    .child(self.block_button("server", Block::Server(s.name.clone()), cx)),
            )
            .children(self.block_asking(cx))
            .children(self.block_problem())
            .child(section(if s.level() <= Level::Look { "Why it stands out" } else { "Good to know" }).child(if s.reasons.is_empty() {
                parts::empty(if s.known { format!("This is {}. Nothing unusual was seen.", s.company) } else { "Nothing unusual was seen.".into() }, &p)
            } else {
                card(&p).children(s.reasons.iter().enumerate().map(|(i, r)| {
                    div()
                        .px(px(16.))
                        .py(px(12.))
                        .flex()
                        .items_start()
                        .gap(px(12.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.line))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(r.title.clone()))
                                .child(soft(r.detail.clone(), &p))
                                .when(!r.todo.is_empty(), |d| d.child(div().mt(px(6.)).text_size(px(12.5)).line_height(px(18.)).child(div().font_weight(FontWeight::MEDIUM).child("What you can do")).child(r.todo))),
                        )
                        .child(self.level_chip(r.level))
                }))
            }))
            .child(section("Who sends to it").child(card(&p).children(by_app.into_iter().enumerate().map(|(i, (id, (sent, processes)))| {
                let open = id.clone();
                let sub = match self.info(&id) {
                    Some(a) => format!("{}. Sent by {}", a.signer.label(), join(&list(&processes), 3)),
                    None => format!("Sent by {}", join(&list(&processes), 3)),
                };
                div()
                    .id(SharedString::from(format!("who-{id}")))
                    .px(px(16.))
                    .py(px(11.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .cursor_pointer()
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .hover(move |st| st.bg(p.hover))
                    .child(self.icon(&id, 28.))
                    .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(self.app_name(&id))).child(small(sub, &p)))
                    .child(div().flex_none().child(bytes(sent)))
                    .on_click(cx.listener(move |st, _, _, cx| st.open_app(open.clone(), cx)))
            }))))
            .when(sends.len() > 1, |d| d.child(section("When").child(card(&p).p(px(16.)).child(line_chart(line, p.accent, p.line.opacity(0.6), 80., false)))))
            .child(section("What was inside").child(self.inside(None, Some(&name), &findings, cx)))
            .child(section("Each time").child(self.send_list(&sends.into_iter().take(100).collect::<Vec<_>>(), true, cx)))
            .child(section("All the facts").child(card(&p).children(facts.into_iter().enumerate().map(|(i, (k, v))| {
                div()
                    .px(px(16.))
                    .py(px(9.))
                    .flex()
                    .gap(px(16.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(div().w(px(120.)).flex_none().text_color(p.soft).child(k))
                    .child(div().flex_1().min_w_0().child(v))
            }))))
    }

    pub fn companies_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let find = self.typed(&self.fields.search, cx).to_lowercase();
        let mut map: HashMap<String, (Amount, BTreeSet<String>, BTreeSet<Kind>)> = HashMap::new();
        for (b, a) in self.outside() {
            let e = map.entry(b.company.clone()).or_default();
            e.0 += *a;
            e.1.insert(b.app.clone());
            e.2.insert(b.kind);
        }
        let mut rows: Vec<_> = map
            .into_iter()
            .filter(|(name, v)| v.0.sent > 0 && (find.is_empty() || name.to_lowercase().contains(&find)))
            .collect();
        rows.sort_by(|a, b| b.1 .0.sent.cmp(&a.1 .0.sent).then(a.0.cmp(&b.0)));
        let most = rows.first().map(|r| r.1 .0.sent).unwrap_or(1).max(1);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().child(title(format!("Your data reached {} {}", count(rows.len(), "destination", "destinations"), self.range.phrase()))))
                    .child(self.ranges(cx)),
            )
            .child(soft("A company name comes from the server name when that is known, and otherwise from who owns the address, looked up in a list inside the app dated November 1, 2026. Cloud hosts such as Amazon or Cloudflare carry data for many companies.", &p).mt(px(6.)))
            .child(div().mt(px(16.)).w(px(280.)).child(Input::new(&self.fields.search)))
            .child(div().mt(px(14.)).child(if rows.is_empty() {
                parts::empty("No destination matches.", &p).into_any_element()
            } else {
                card(&p)
                    .children(rows.into_iter().enumerate().map(|(i, (name, (amount, apps, kinds)))| {
                        let open = name.clone();
                        let apps: Vec<String> = apps.into_iter().collect();
                        div()
                            .id(SharedString::from(format!("company-{name}")))
                            .px(px(16.))
                            .py(px(11.))
                            .flex()
                            .items_center()
                            .gap(px(16.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.line))
                            .hover(move |s| s.bg(p.hover))
                            .child(self.company_logo(&name, 26.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(div().font_weight(FontWeight::MEDIUM).child(name.clone()))
                                    .child(div().flex().flex_wrap().gap(px(12.)).text_size(px(12.)).text_color(p.soft).children(apps.iter().take(5).map(|a| self.app_named(a, 15.))))
                                    .child(div().flex().flex_wrap().gap(px(5.)).children(kinds.into_iter().take(4).map(|k| {
                                        let (fore, back) = tone(k.sensitivity(), &p);
                                        chip(k.label(), fore, back)
                                    }))),
                            )
                            .child(
                                div()
                                    .w(px(130.))
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(div().font_weight(FontWeight::MEDIUM).text_right().child(bytes(amount.sent)))
                                    .child(meter(amount.sent as f32 / most as f32, p.accent, &p)),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| s.open_company(open.clone(), cx)))
                    }))
                    .into_any_element()
            }))
    }

    pub fn company_page(&mut self, name: String, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let mut apps: HashMap<String, (Amount, BTreeSet<Kind>, BTreeSet<String>)> = HashMap::new();
        for (b, a) in self.outside().filter(|(b, _)| b.company == name) {
            let e = apps.entry(b.app.clone()).or_default();
            e.0 += *a;
            e.1.insert(b.kind);
            if b.server() != name {
                e.2.insert(b.server().to_string());
            }
        }
        let mut rows: Vec<_> = apps.into_iter().collect();
        rows.sort_by(|a, b| b.1 .0.sent.cmp(&a.1 .0.sent).then(a.0.cmp(&b.0)));
        let total: i64 = rows.iter().map(|r| r.1 .0.sent).sum();
        let findings: Vec<Finding> = self.data.findings.iter().filter(|f| f.company == name).cloned().collect();
        let servers: Vec<Server> = self.data.servers.iter().filter(|s| s.company == name).take(60).cloned().collect();
        let cards: Vec<_> = servers.iter().enumerate().map(|(i, s)| self.server_row(i, s, "of", false, cx)).collect();
        div()
            .flex()
            .flex_col()
            .child(self.back("Companies", Page::Companies, cx))
            .child(div().flex().items_center().gap(px(14.)).child(self.company_logo(&name, 40.)).child(div().flex_1().min_w_0().child(title(name.clone()))).child(self.ranges(cx)))
            .child(div().mt(px(10.)).flex().child(self.block_button("company", Block::Company(name.clone()), cx)))
            .children(self.block_asking(cx))
            .children(self.block_problem())
            .child(soft(format!("{} from {} {}.", bytes(total), count(rows.len(), "app", "apps"), self.range.phrase()), &p).mt(px(6.)))
            .child(section("Who sends to it").child(if rows.is_empty() {
                parts::empty("Nothing in this period.", &p)
            } else {
                card(&p).children(rows.into_iter().enumerate().map(|(i, (id, (amount, kinds, hosts)))| {
                    let open = id.clone();
                    let hosts: Vec<String> = hosts.into_iter().collect();
                    div()
                        .id(SharedString::from(format!("from-{id}")))
                        .px(px(16.))
                        .py(px(11.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .cursor_pointer()
                        .when(i > 0, |d| d.border_t_1().border_color(p.line))
                        .hover(move |s| s.bg(p.hover))
                        .child(self.icon(&id, 28.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(self.app_name(&id)))
                                .child(small(kinds.iter().map(|k| k.label()).collect::<Vec<_>>().join(", "), &p))
                                .when(!hosts.is_empty(), |d| d.child(small(join(&hosts, 4), &p))),
                        )
                        .child(div().flex_none().child(bytes(amount.sent)))
                        .on_click(cx.listener(move |s, _, _, cx| s.open_app(open.clone(), cx)))
                }))
            }))
            .when(!cards.is_empty(), |d| d.child(section("Its servers").child(card(&p).children(cards))))
            .child(section("What was inside").child(self.findings_list(&findings, true)))
    }

    fn label_for(f: &Finding) -> String {
        What::from_id(&f.what).map(|w| w.label().to_string()).unwrap_or_else(|| f.what.clone())
    }

    fn inside(&self, app: Option<&str>, server: Option<&str>, findings: &[Finding], cx: &mut Context<Self>) -> Div {
        let picked: Vec<(usize, ReadRequest)> = self
            .requests
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, r)| app.is_none_or(|a| r.app == a) && server.is_none_or(|h| r.host == h))
            .take(30)
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(!picked.is_empty(), |d| d.child(self.request_list(&picked, cx)))
            .when(picked.is_empty() || !findings.is_empty(), |d| d.child(self.findings_list(findings, app.is_none())))
    }

    fn findings_list(&self, findings: &[Finding], show_app: bool) -> Div {
        let p = self.p;
        if findings.is_empty() {
            return parts::empty("Not opened yet. trmbl knows where this goes but has not looked inside.", &p);
        }
        let mut groups: Vec<(String, String, String, Vec<&Finding>)> = vec![];
        for f in findings {
            match groups.iter_mut().find(|(a, h, _, _)| *a == f.app && *h == f.host) {
                Some((_, _, _, list)) => list.push(f),
                None => groups.push((f.app.clone(), f.host.clone(), f.company.clone(), vec![f])),
            }
        }
        card(&p).children(groups.into_iter().take(60).enumerate().map(|(i, (app, host, company, mut list))| {
            list.sort_by_key(|f| (!f.yours, What::from_id(&f.what)));
            let latest = list.iter().map(|f| f.at).max().unwrap_or(0);
            let open_air = list.iter().any(|f| !f.encrypted);
            div()
                .px(px(16.))
                .py(px(13.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(i > 0, |d| d.border_t_1().border_color(p.line))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .font_weight(FontWeight::MEDIUM)
                        .when(show_app, |d| d.child(self.app_named(&app, 16.)).child(Icon::new(IconName::ArrowRight).xsmall().text_color(p.soft)))
                        .child(named(self.server_logo(&host, &company, 16.), host.clone()))
                        .when(open_air, |d| d.child(chip("Not encrypted", p.bad, p.bad_tint)))
                        .when(stayed(&host), |d| d.child(chip("Stayed on this Mac or network", p.good, p.good.opacity(0.13))))
                        .child(div().flex_1())
                        .child(small(format!("Last seen {}", when(latest)), &p)),
                )
                .children(list.into_iter().map(|f| {
                    let serious = What::from_id(&f.what).is_some_and(|w| w.serious());
                    let (fore, back) = match (f.yours, serious) {
                        (_, true) => (p.bad, p.bad_tint),
                        (true, _) => (p.warn, p.warn_tint),
                        _ => (p.soft, p.hover),
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(chip(Self::label_for(f), fore, back))
                        .child(small(format!("found in {}", f.place), &p).min_w_0().overflow_hidden().text_ellipsis())
                        .child(div().flex_1())
                        .child(small(count(f.times as usize, "time", "times"), &p).flex_none())
                }))
        }))
    }

    fn request_list(&self, list: &[(usize, ReadRequest)], cx: &mut Context<Self>) -> Div {
        let p = self.p;
        card(&p).children(list.iter().enumerate().map(|(row, (index, r))| {
            let index = *index;
            let company = crate::classify::service_of(&r.host).map(|(c, _)| c.to_string()).unwrap_or_default();
            let mut found = r.found.clone();
            found.sort_by_key(|f| (!f.yours, !f.what.serious(), f.what));
            div()
                .id(("request", index))
                .px(px(16.))
                .py(px(11.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .cursor_pointer()
                .when(row > 0, |d| d.border_t_1().border_color(p.line))
                .hover(move |s| s.bg(p.hover))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(self.app_named(&r.app, 18.).font_weight(FontWeight::MEDIUM).flex_none())
                        .child(Icon::new(IconName::ArrowRight).xsmall().text_color(p.soft))
                        .child(named(self.server_logo(&r.host, &company, 16.), r.host.clone()))
                        .child(div().flex_1())
                        .child(small(format!("{} · {}", bytes(r.bytes as i64), clock(r.at)), &p).flex_none()),
                )
                .child(div().flex().flex_wrap().gap(px(5.)).children(if found.is_empty() {
                    vec![chip(if r.whole { "Nothing personal spotted" } else { "Too big to open" }, p.soft, p.hover)]
                } else {
                    found
                        .iter()
                        .take(6)
                        .map(|f| match (f.yours, f.what.serious()) {
                            (_, true) => chip(f.what.label(), p.bad, p.bad_tint),
                            (true, _) => chip(f.what.label(), p.warn, p.warn_tint),
                            _ => chip(f.what.label(), p.accent, p.tint),
                        })
                        .collect()
                }))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.page = Page::Contents;
                    s.request = Some(index);
                    cx.notify();
                }))
        }))
    }

    pub fn request_page(&mut self, r: ReadRequest, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let company = crate::classify::service_of(&r.host).map(|(c, _)| c.to_string()).unwrap_or_default();
        let open = r.host.clone();
        div()
            .flex()
            .flex_col()
            .child(self.back_to("Look inside", Page::Contents, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.app_named(&r.app, 32.))
                    .child(Icon::new(IconName::ArrowRight).text_color(p.soft))
                    .child(named(self.server_logo(&r.host, &company, 28.), r.host.clone())),
            )
            .child(soft(format!("{} sent {} {}.", self.app_name(&r.app), bytes(r.bytes as i64), when(r.at)), &p).mt(px(10.)))
            .child(div().mt(px(12.)).flex().child(secondary("to-server", "About this server", &p).on_click(cx.listener(move |s, _, _, cx| {
                s.go(Page::Servers, cx);
                s.open_server(open.clone(), cx);
            }))))
            .child(section("In plain words").child(if r.found.is_empty() {
                parts::empty("trmbl did not recognize anything personal in it.", &p)
            } else {
                card(&p).children(r.found.iter().enumerate().map(|(i, f)| {
                    div()
                        .px(px(16.))
                        .py(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.line))
                        .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(f.what.label()))
                        .child(small(format!("found in {}", f.place), &p))
                }))
            }))
            .child(section("Exactly what was sent").child(
                card(&p)
                    .p(px(16.))
                    .gap(px(2.))
                    .child(small("Held in memory only, and gone when you quit. Passwords, cookies and keys are hidden.", &p).mb(px(8.)))
                    .child(small(format!("{} {}", r.method, r.path), &p))
                    .children(r.preview.lines().take(600).map(|l| {
                        div().font_family("Menlo").text_size(px(11.5)).line_height(px(16.)).min_h(px(16.)).child(l.chars().take(400).collect::<String>())
                    })),
            ))
    }

    fn tile(&self, key: &'static str, icon: AnyElement, name: String, sub: &'static str, watch: Watch, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(SharedString::from(format!("{key}-{name}")))
            .w(px(270.))
            .p(px(14.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(p.line)
            .bg(p.card)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(icon)
            .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(name)).child(small(sub, &p)))
            .on_click(cx.listener(move |s, _, _, cx| match &watch {
                Watch::App { .. } => {
                    s.ask = Some(watch.clone());
                    cx.notify();
                }
                _ => s.watch(watch.clone(), cx),
            }))
    }

    pub fn contents_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let sent: HashMap<String, i64> = self.sent_by_app().into_iter().map(|(k, a)| (k, a.sent)).collect();
        let mut watchable: Vec<(String, AppInfo)> = self
            .live
            .apps
            .iter()
            .filter(|(_, a)| a.class == AppClass::App && a.bundle_id.is_some() && apps::can_watch(&a.path))
            .filter(|(id, a)| !["com.google.Chrome", "com.brave.Browser", "com.microsoft.edgemac"].contains(&id.as_str()) && a.bundle_id.as_deref() != Some("com.anthropic.claudefordesktop"))
            .map(|(k, a)| (k.clone(), a.clone()))
            .collect();
        watchable.sort_by_key(|(id, a)| (std::cmp::Reverse(sent.get(id).copied().unwrap_or(0)), a.name.clone()));
        let icons = self.engine.dir.join("icons");
        let demo = cfg!(debug_assertions) && std::env::var_os("TRMBL_DEMO").is_some();
        let browsers: Vec<(&'static str, &'static str)> =
            [("Google Chrome", "com.google.Chrome"), ("Brave Browser", "com.brave.Browser"), ("Microsoft Edge", "com.microsoft.edgemac")]
                .into_iter()
                .filter(|(b, _)| !demo && Path::new(&format!("/Applications/{b}.app")).exists())
                .collect();
        for (name, id) in &browsers {
            apps::ensure_icon(&icons, &format!("/Applications/{name}.app"), id);
        }
        apps::ensure_icon(&icons, "/System/Applications/Utilities/Terminal.app", "com.apple.Terminal");
        let mut tiles: Vec<AnyElement> = vec![];
        for (id, a) in watchable.into_iter().take(12) {
            let watch = Watch::App { id: a.bundle_id.clone().unwrap_or_default(), path: a.path.clone(), name: a.name.clone() };
            tiles.push(self.tile("app", self.icon(&id, 36.), a.name.clone(), "Closes and opens again", watch, cx).into_any_element());
        }
        for (name, id) in browsers {
            tiles.push(self.tile("browser", self.icon(id, 36.), name.to_string(), "A separate, empty window", Watch::Browser(name), cx).into_any_element());
        }
        if !demo {
            tiles.push(
            self.tile("tool", self.icon("com.apple.Terminal", 36.), "Terminal".into(), "For tools you type, like curl", Watch::Terminal, cx).into_any_element(),
            );
        }
        let all: Vec<(usize, ReadRequest)> = self.requests.iter().cloned().enumerate().take(100).collect();
        let reading = self.live.reading.clone();
        let findings = self.data.findings.clone();
        let note = [self.live.launch_note.clone(), self.live.trust_note.clone(), if let Reading::Failed(w) = &reading { w.clone() } else { String::new() }]
            .into_iter()
            .find(|n| !n.is_empty());
        div()
            .flex()
            .flex_col()
            .child(title("See what an app is really sending"))
            .child(soft("Pick one. Use it as you normally would, and each thing it sends appears below in plain words. The contents are never saved, and nothing goes anywhere it would not have gone anyway.", &p).mt(px(6.)))
            .children(self.ask.clone().map(|w| {
                let name = match &w {
                    Watch::App { name, .. } => name.clone(),
                    Watch::Browser(n) => n.to_string(),
                    Watch::Terminal => "Terminal".into(),
                };
                card(&p)
                    .mt(px(16.))
                    .p(px(16.))
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(heading(format!("{name} will close and open again"))).child(soft("Save your work in it first. To stop watching, quit it and open it the usual way.", &p)))
                    .child(secondary("watch-no", "Not now", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.ask = None;
                        cx.notify();
                    })))
                    .child(primary("watch-yes", format!("Watch {name}"), &p).on_click(cx.listener(move |s, _, _, cx| s.watch(w.clone(), cx))))
            }))
            .children(note.map(|n| card(&p).mt(px(12.)).p(px(14.)).child(body(n).text_color(p.bad))))
            .child(div().mt(px(18.)).flex().flex_wrap().gap(px(10.)).children(tiles))
            .child(
                section(match all.len() {
                    0 => "What they sent".to_string(),
                    n => format!("What they sent, newest first ({n})"),
                })
                .child(if all.is_empty() { parts::empty("Nothing yet. Pick an app above and use it.", &p) } else { self.request_list(&all, cx) }),
            )
            .when(!all.is_empty(), |d| {
                d.child(div().mt(px(10.)).flex().child(secondary("forget", "Clear this list", &p).on_click(cx.listener(|s, _, _, cx| {
                    s.engine.forget_requests();
                    s.requests.clear();
                    cx.notify();
                }))))
            })
            .when(matches!(reading, Reading::On { .. }), |d| {
                let trusted = matches!(reading, Reading::On { trusted: true, .. });
                d.child(
                    card(&p)
                        .mt(px(20.))
                        .p(px(16.))
                        .flex_row()
                        .items_center()
                        .gap(px(14.))
                        .child(div().flex_1().min_w_0().child(heading(if trusted { "Watching more apps" } else { "An app shows nothing?" })).child(soft(
                            if trusted {
                                "This Mac trusts trmbl's own certificate until you turn this off, for two days at most. Its private key is only in memory."
                            } else {
                                "Some apps only talk to certificates this Mac trusts. You can let this Mac trust trmbl's own certificate, for two days at most. macOS asks for your password, and you can undo it here. A few apps will still refuse."
                            },
                            &p,
                        )))
                        .child({
                            let b = if trusted { secondary("trust", "Turn off", &p) } else { secondary("trust", "Allow", &p) };
                            b.on_click(cx.listener(move |s, _, _, cx| {
                                s.engine.trust(!trusted);
                                cx.notify();
                            }))
                        }),
                )
            })
            .when(!findings.is_empty(), |d| d.child(section("Found earlier").child(self.findings_list(&findings, true))))
    }

    pub fn settings_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let proof = if self.proof {
            "macOS blocks this window's process from the internet. It tried to connect when the window opened, and macOS refused."
        } else {
            "macOS did not confirm the block on this app's internet access. trmbl still sends nothing about you or your Mac."
        };
        let path = self.engine.dir.display().to_string();
        let home = dirs::home_dir().map(|h| h.display().to_string()).unwrap_or_default();
        let path = if home.is_empty() { path } else { path.replacen(&home, "~", 1) };
        let line = |name: &'static str, text: String| {
            div()
                .px(px(16.))
                .py(px(12.))
                .flex()
                .gap(px(16.))
                .border_b_1()
                .border_color(p.line)
                .child(div().w(px(170.)).flex_none().font_weight(FontWeight::MEDIUM).child(name))
                .child(soft(text, &p).flex_1().min_w_0())
        };
        let names_on = self.live.names == Names::On;
        let confirm = self.confirm;
        div()
            .flex()
            .flex_col()
            .child(title("Everything stays on this Mac"))
            .child(
                card(&p)
                    .mt(px(18.))
                    .child(line("Internet access", proof.into()))
                    .child(line("Sent by trmbl", format!("{}, measured the same way as every other app. For apps you chose to watch, it passed on {} to the servers they asked for.", bytes(self.live.own_internet_sent as i64), bytes(self.live.passed_on as i64))))
                    .child(line("Where it is kept", format!("{path}, encrypted. The key is locked to this Mac's security chip when it has one.")))
                    .child(line("What it keeps", "Which app sent how much, where and when. The devices it has heard on your networks, what starts with your Mac, and what changed. It never asks who you are, and never saves what was inside.".into()))
                    .child(line("Version", format!("trmbl {}, a product of prlabs, Inc.", crate::version())).border_b_0()),
            )
            .when(crate::store::Store::has_earlier(&self.engine.dir), |d| {
                d.child(section("Earlier history").child(
                    card(&p)
                        .p(px(16.))
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().min_w_0().child(heading("Your earlier history is set aside")).child(soft(
                            "It was locked with the Keychain. Bringing it back asks for your Mac password once. You can also delete it.",
                            &p,
                        )))
                        .child(secondary("drop-earlier", "Delete it", &p).on_click(cx.listener(|s, _, _, cx| {
                            let _ = crate::store::Store::drop_earlier(&s.engine.dir);
                            cx.notify();
                        })))
                        .child(secondary("bring-back", "Bring it back", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.notice = None;
                            let engine = s.engine.clone();
                            let work = cx.background_spawn(async move { engine.bring_back() });
                            cx.spawn(async move |this, cx| {
                                let done = work.await;
                                let _ = this.update(cx, |s, cx| {
                                    s.notice = done.err().map(|e| e.to_string().into());
                                    s.reload();
                                    cx.notify();
                                });
                            })
                            .detach();
                        }))),
                ).children(self.notice.clone().map(|n| small(n, &p))))
            })
            .child(section("Permissions").child(
                card(&p)
                    .p(px(16.))
                    .flex_row()
                    .items_center()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().child(heading(if names_on { "Everything is allowed" } else { "Server names are off" })).child(soft(
                        if names_on {
                            "You allowed trmbl once. It never asks for your microphone, camera, screen, location or files."
                        } else {
                            "One screen and one password. Only a helper update asks again."
                        },
                        &p,
                    )))
                    .child(if names_on {
                        secondary("names-off", "Turn off", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.engine.disallow();
                            cx.notify();
                        }))
                    } else {
                        primary("to-setup", "Set up", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.setup = true;
                            cx.notify();
                        }))
                    }),
            ))
            .when(self.live.helper_old, |d| {
                d.child(
                    card(&p)
                        .mt(px(10.))
                        .p(px(16.))
                        .flex_row()
                        .items_center()
                        .gap(px(16.))
                        .child(div().flex_1().min_w_0().child(heading("A better helper is ready")).child(soft(
                            "It checks that your blocks are in place, lists the devices on your network and keeps showing server names when you switch networks. Updating it asks for your password once.",
                            &p,
                        )))
                        .child(primary("update-helper", "Update it", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.engine.allow();
                            s.live = s.engine.live();
                            cx.notify();
                        }))),
                )
            })
            .child(
                section("Keep history for").child(div().flex().gap(px(8.)).children([7i64, 30, 90, 365, 36500].map(|days| {
                    let on = self.keep_days == days;
                    let text = match days {
                        36500 => "Forever".to_string(),
                        365 => "1 year".to_string(),
                        d => format!("{d} days"),
                    };
                    let button = if on { primary(("keep", days as u64), text, &p) } else { secondary(("keep", days as u64), text, &p) };
                    button.on_click(cx.listener(move |s, _, _, cx| {
                        s.keep_days = days;
                        if let Ok(store) = s.engine.store.lock() {
                            let _ = store.set_note("keep_days", &days);
                            let _ = store.prune(crate::engine::now() - days * 86400);
                        }
                        s.reload();
                        cx.notify();
                    }))
                })))
                .child(small("Forever keeps the hourly totals for as long as you use trmbl. Each single send is kept for 7 days either way.", &p)),
            )
            .child(self.tell_settings(cx))
            .child(self.plan_settings(cx))
            .child(
                section("Take it with you")
                    .child(soft("Save every hour of traffic trmbl kept as a spreadsheet, one row per app and server, to your Downloads folder.", &p))
                    .child(div().flex().items_center().gap(px(10.)).child(secondary("export", "Save as a spreadsheet", &p).on_click(cx.listener(|s, _, _, cx| {
                        let to = crate::usage::export_path(crate::engine::now());
                        let names: HashMap<String, String> = s.live.apps.iter().map(|(k, a)| (k.clone(), a.name.clone())).collect();
                        let done = s.engine.store.lock().map_err(|_| anyhow::anyhow!("busy")).and_then(|store| crate::usage::export(&store, &names, &to));
                        s.exported = Some(match done {
                            Ok(n) => {
                                let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(&to).spawn();
                                format!("Saved {} to {}", count(n, "row", "rows"), to.display())
                            }
                            Err(e) => format!("Could not save it: {e}"),
                        });
                        cx.notify();
                    })))
                    .children(self.exported.clone().map(|t| small(t, &p)))),
            )
            .child(section("Erase").child(match confirm {
                None => div()
                    .flex()
                    .gap(px(8.))
                    .child(secondary("erase-traffic", "Erase traffic history", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.confirm = Some(super::Confirm::Traffic);
                        cx.notify();
                    })))
                    .child(secondary("erase-all", "Erase everything", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.confirm = Some(super::Confirm::Everything);
                        cx.notify();
                    }))),
                Some(what) => card(&p)
                    .p(px(16.))
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().child(soft(
                        match what {
                            super::Confirm::Traffic => "This deletes every recorded connection and finding. It cannot be undone.",
                            super::Confirm::Everything => "This deletes your traffic history and settings. It cannot be undone.",
                        },
                        &p,
                    )))
                    .child(secondary("erase-no", "Keep it", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.confirm = None;
                        cx.notify();
                    })))
                    .child(primary("erase-yes", "Erase", &p).bg(p.bad).text_color(p.back).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.confirm = None;
                            match what {
                                super::Confirm::Traffic => s.engine.erase_traffic(),
                                super::Confirm::Everything => {
                                    s.engine.erase_everything();
                                }
                            }
                            s.seen.clear();
                            s.reload();
                            s.reload_private();
                            cx.notify();
                        },
                    ))),
            }))
    }
}

pub fn ai_prompt(sentence: &str, facts: &[(&str, String)], reasons: &[crate::risk::Reason]) -> String {
    let mut out = String::from("I use trmbl, a Mac app that shows which apps send data where. It noticed this server, and I would like help understanding it.\n\n");
    out.push_str(sentence);
    out.push_str("\n\n");
    for (k, v) in facts {
        out.push_str(&format!("{k}: {v}\n"));
    }
    if !reasons.is_empty() {
        out.push_str("\nWhat trmbl noticed:\n");
        for r in reasons {
            out.push_str(&format!("- {}: {}. {}\n", r.level.label(), r.title, r.detail));
        }
    }
    out.push_str("\nIn plain language, please tell me: what this server most likely is and who runs it, why these apps would talk to it, whether anything trmbl noticed is a real concern, and what, if anything, I should do. If it is most likely harmless, say so.\n");
    out
}
