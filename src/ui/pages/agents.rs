use super::*;
use crate::agents::{self, Tally};
use crate::engine::now;
use crate::ui::ports::grouped;

fn times(n: i64, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n.max(0) as u64), if n == 1 { one } else { many })
}

fn largest<T: Copy>(map: &BTreeMap<String, T>, size: impl Fn(&T) -> i64, most: usize) -> Vec<(String, T)> {
    let mut rows: Vec<(String, T)> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();
    rows.sort_by(|a, b| size(&b.1).cmp(&size(&a.1)).then(a.0.cmp(&b.0)));
    rows.truncate(most);
    rows
}

impl Shell {
    fn tallies(&self) -> Vec<Tally> {
        agents::tally(self.outside(), &self.live.apps, &self.data.agent_counts, self.range.since(now()) / 3600)
    }

    fn agent_window(&self) -> (i64, usize) {
        let end = now().min(self.range.until() - 1) / 3600;
        let first = self.data.agent_counts.iter().map(|c| c.0).chain(self.data.agent_hours.iter().map(|c| c.0)).min().unwrap_or(end);
        let start = (self.range.since(now()) / 3600).max(first).min(end - 23);
        (start, (end - start + 1) as usize)
    }

    fn agent_name(&self, id: &str) -> String {
        agents::named(id).map(|a| a.name.clone()).unwrap_or_else(|| id.to_string())
    }

    fn agent_icon(&self, id: &str, edge: f32) -> AnyElement {
        let app = self.live.apps.values().filter(|a| a.agent.as_deref() == Some(id) && a.class == AppClass::App).map(|a| a.id.as_str()).min();
        match app {
            Some(app) => self.icon(app, edge),
            None => mark(None, IconName::Bot, edge, &self.p),
        }
    }

    fn agent_colors(&self, shown: &[String]) -> HashMap<String, usize> {
        let place = |id: &str| agents::catalog().iter().position(|a| a.id == id).unwrap_or(usize::MAX);
        let mut order: Vec<&String> = shown.iter().collect();
        order.sort_by_key(|id| (place(id), id.to_string()));
        let mut taken = [false; chart::SLOTS];
        let mut out = HashMap::new();
        for id in order {
            let want = place(id) % chart::SLOTS;
            let slot = (0..chart::SLOTS).map(|i| (want + i) % chart::SLOTS).find(|i| !taken[*i]).unwrap_or(want);
            taken[slot] = true;
            out.insert(id.clone(), slot);
        }
        out
    }

    fn counting_note(&self) -> Div {
        let p = self.p;
        let since = self.range.since(now());
        let until = now().min(self.range.until());
        let gaps = agents::gaps(&self.data.spans, since, until);
        let first = self.data.spans.first().map(|s| s.0).unwrap_or(until);
        let (color, text) = if !gaps.is_empty() {
            let missed: i64 = gaps.iter().map(|(a, b)| b - a).sum();
            let list: Vec<String> = gaps.iter().rev().take(3).map(|(a, b)| format!("{} to {}", when(*a), when(*b))).collect();
            (p.warn, format!("trmbl was not running for {} {}, so nothing was counted then: {}.", span(missed as u64), self.range.phrase(), join(&list, 3)))
        } else if first > since {
            (p.good, format!("Counting without a break since {}.", when(first)))
        } else {
            (p.good, format!("trmbl was running the whole time {}.", self.range.phrase()))
        };
        div().mt(px(12.)).flex().items_center().gap(px(8.)).child(div().flex_none().size(px(7.)).rounded(px(4.)).bg(color)).child(small(text, &p))
    }

    fn counted_how(&self) -> Div {
        let p = self.p;
        let row = |i: usize, name: &'static str, how: &'static str| {
            div()
                .px(px(16.))
                .py(px(11.))
                .flex()
                .gap(px(16.))
                .when(i > 0, |d| d.border_t_1().border_color(p.line))
                .child(div().w(px(170.)).flex_none().font_weight(FontWeight::MEDIUM).child(name))
                .child(div().flex_1().min_w_0().child(soft(how, &p)))
        };
        section("How these are counted").child(
            card(&p)
                .child(row(0, "Connections", "Every connection macOS reported for the agent and for the programs trmbl tied to it. A program that connects and ends within a moment can be counted under its own name instead."))
                .child(row(1, "Programs started", "trmbl looks at what is running once a second, so a program that starts and ends inside one second is missed. For an agent that is also an editor, this includes programs you started from it yourself."))
                .child(row(2, "Times it started", "Each time the agent itself began running, checked once a second in the same way."))
                .child(row(3, "Files it opened", "Not counted. macOS shows file access only to tools that have Full Disk Access, and trmbl never asks for it.")),
        )
    }

    fn figure(&self, name: &'static str, value: String, note: String) -> Div {
        let p = self.p;
        div()
            .flex_1()
            .min_w_0()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(small(name, &p))
            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(value))
            .child(small(note, &p))
    }

    pub fn agents_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let rows = self.tallies();
        let connections: i64 = rows.iter().map(|t| t.connections).sum();
        let programs: i64 = rows.iter().map(|t| t.programs).sum();
        let (start, hours) = self.agent_window();
        let lines = agents::hourly(&self.data.agent_hours, &self.live.apps, &self.data.agent_counts, start, hours);
        let shown: Vec<String> = rows.iter().take(chart::SLOTS).map(|t| t.agent.clone()).collect();
        let colors = self.agent_colors(&shown);
        let color = |id: &str| chart::color(colors.get(id).copied().unwrap_or(0), &p);
        let head = if rows.is_empty() {
            format!("No AI agent was active {}", self.range.phrase())
        } else {
            format!("AI agents made {} and started {} {}", times(connections, "connection", "connections"), times(programs, "program", "programs"), self.range.phrase())
        };
        let known = join(&agents::catalog().iter().map(|a| a.name.clone()).collect::<Vec<_>>(), 12);
        let series: Vec<chart::Series> = shown.iter().map(|id| chart::Series { color: color(id), points: lines.get(id).cloned().unwrap_or_else(|| vec![0.0; hours]) }).collect();
        let legend: Vec<Div> = rows
            .iter()
            .take(chart::SLOTS)
            .map(|t| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .child(div().w(px(12.)).h(px(2.)).rounded(px(1.)).bg(color(&t.agent)))
                    .child(named(self.agent_icon(&t.agent, 16.), self.agent_name(&t.agent)))
                    .child(div().text_color(p.soft).font_weight(FontWeight::MEDIUM).child(grouped(t.accesses().max(0) as u64)))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_start().gap(px(16.)).child(div().flex_1().min_w_0().child(title(head))).child(self.ranges(cx)))
            .child(soft("trmbl knows an AI agent by its app or its program, from a list inside the app. A program counts as the agent's when the agent started it, directly or through a shell.", &p).mt(px(8.)))
            .child(self.counting_note())
            .child(if rows.is_empty() {
                div().mt(px(16.)).child(parts::empty(format!("trmbl looks for {known}."), &p)).into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        card(&p)
                            .mt(px(16.))
                            .p(px(16.))
                            .gap(px(10.))
                            .child(small(format!("Connections and programs started, by hour, from {} to {}", when(start * 3600), when((start + hours as i64) * 3600 - 1)), &p))
                            .child(chart::counts(series, 180., &p))
                            .child(div().flex().flex_wrap().gap_x(px(18.)).gap_y(px(6.)).children(legend))
                            .child(small("The scale is stretched near zero so quiet agents show.", &p)),
                    )
                    .child(card(&p).mt(px(14.)).children(rows.iter().enumerate().map(|(i, t)| {
                        let open = t.agent.clone();
                        let about = match agents::named(&t.agent) {
                            Some(a) => format!("{} · {}", a.company, a.works.label()),
                            None => String::new(),
                        };
                        let number = |value: String, name: &'static str| div().w(px(108.)).flex_none().flex().flex_col().items_end().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child(value)).child(small(name, &p));
                        div()
                            .id(SharedString::from(format!("agent-{}", t.agent)))
                            .px(px(16.))
                            .py(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.line))
                            .hover(move |s| s.bg(p.hover))
                            .child(self.agent_icon(&t.agent, 30.))
                            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).child(div().font_weight(FontWeight::MEDIUM).child(self.agent_name(&t.agent))).child(small(about, &p)))
                            .child(div().w(px(120.)).flex_none().child(line_chart(chart::smooth(lines.get(&t.agent).map(Vec::as_slice).unwrap_or_default()), color(&t.agent), gpui::transparent_black(), 30., false)))
                            .child(number(grouped(t.connections.max(0) as u64), "connections"))
                            .child(number(grouped(t.programs.max(0) as u64), "programs started"))
                            .child(number(bytes(t.sent), "sent"))
                            .on_click(cx.listener(move |s, _, _, cx| s.open_agent(open.clone(), cx)))
                    })))
                    .into_any_element()
            })
            .child(self.counted_how())
    }

    pub fn agent_page(&mut self, id: String, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let t = self.tallies().into_iter().find(|t| t.agent == id).unwrap_or_else(|| Tally { agent: id.clone(), ..Default::default() });
        let (start, hours) = self.agent_window();
        let points = agents::hourly(&self.data.agent_hours, &self.live.apps, &self.data.agent_counts, start, hours).remove(&id).unwrap_or_else(|| vec![0.0; hours]);
        let about = match agents::named(&id) {
            Some(a) => format!("{}. {}.", a.company, a.works.label()),
            None => String::new(),
        };
        let started = largest(&t.started, |n| *n, 12);
        let companies = largest(&t.companies, |a| a.connections, 12);
        let programs = largest(&t.apps, |a| a.connections, 12);
        div()
            .flex()
            .flex_col()
            .child(self.back("AI agents", Page::Agents, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(self.agent_icon(&id, 48.))
                    .child(div().flex_1().min_w_0().child(title(self.agent_name(&id))).child(small(about, &p)))
                    .child(self.ranges(cx)),
            )
            .child(self.counting_note())
            .child(
                card(&p)
                    .mt(px(16.))
                    .flex_row()
                    .child(self.figure("Connections", grouped(t.connections.max(0) as u64), format!("to {}", count(t.servers.len(), "server", "servers"))))
                    .child(self.figure("Programs started", grouped(t.programs.max(0) as u64), "seen once a second".into()))
                    .child(self.figure("Times it started", grouped(t.starts.max(0) as u64), "seen once a second".into()))
                    .child(self.figure("Sent", bytes(t.sent), format!("received {}", bytes(t.received)))),
            )
            .child(
                card(&p)
                    .mt(px(14.))
                    .p(px(16.))
                    .gap(px(8.))
                    .child(small(format!("Connections and programs started, by hour, from {} to {}", when(start * 3600), when((start + hours as i64) * 3600 - 1)), &p))
                    .child(chart::counts(vec![chart::Series { color: p.accent, points }], 140., &p)),
            )
            .child(section(format!("Programs it started {}", self.range.phrase())).child(if started.is_empty() {
                parts::empty("None that trmbl saw.", &p).into_any_element()
            } else {
                card(&p)
                    .children(started.into_iter().enumerate().map(|(i, (what, n))| {
                        div().px(px(16.)).py(px(10.)).flex().items_center().gap(px(12.)).when(i > 0, |d| d.border_t_1().border_color(p.line)).child(mark(None, IconName::SquareTerminal, 18., &p)).child(div().flex_1().min_w_0().child(what)).child(div().font_weight(FontWeight::MEDIUM).child(times(n, "time", "times")))
                    }))
                    .into_any_element()
            }))
            .child(section("Where it connected").child(if companies.is_empty() {
                parts::empty("Nowhere that trmbl saw.", &p).into_any_element()
            } else {
                card(&p)
                    .children(companies.into_iter().enumerate().map(|(i, (name, amount))| {
                        let open = name.clone();
                        div()
                            .id(SharedString::from(format!("agent-company-{name}")))
                            .px(px(16.))
                            .py(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.line))
                            .hover(move |s| s.bg(p.hover))
                            .child(div().flex_1().min_w_0().child(self.company_named(&name, 20.)))
                            .child(small(format!("sent {}", bytes(amount.sent)), &p))
                            .child(div().w(px(150.)).flex_none().text_right().font_weight(FontWeight::MEDIUM).child(times(amount.connections, "connection", "connections")))
                            .on_click(cx.listener(move |s, _, _, cx| s.open_company(open.clone(), cx)))
                    }))
                    .into_any_element()
            }))
            .child(section("Programs that connected for it").child(if programs.is_empty() {
                parts::empty("None that trmbl saw.", &p).into_any_element()
            } else {
                card(&p)
                    .children(programs.into_iter().enumerate().map(|(i, (app, amount))| {
                        let open = app.clone();
                        div()
                            .id(SharedString::from(format!("agent-app-{app}")))
                            .px(px(16.))
                            .py(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.line))
                            .hover(move |s| s.bg(p.hover))
                            .child(div().flex_1().min_w_0().child(self.app_named(&app, 20.)))
                            .child(small(format!("sent {}", bytes(amount.sent)), &p))
                            .child(div().w(px(150.)).flex_none().text_right().font_weight(FontWeight::MEDIUM).child(times(amount.connections, "connection", "connections")))
                            .on_click(cx.listener(move |s, _, _, cx| s.open_app(open.clone(), cx)))
                    }))
                    .into_any_element()
            }))
            .child(self.counted_how())
    }
}
