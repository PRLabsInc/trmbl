use super::*;
use crate::engine::now;
use crate::installs::{self, Install, Place};

fn total(sends: &[&installs::Sent]) -> Amount {
    sends.iter().fold(Amount::default(), |mut sum, s| {
        sum += s.amount;
        sum
    })
}

pub fn ending(i: &Install) -> String {
    match i.ended {
        0 => "still running".to_string(),
        installs::LOST => "trmbl was not running when it ended".to_string(),
        end => format!("took {}", span((end - i.started).max(1) as u64)),
    }
}

impl Shell {
    fn installs_shown(&self) -> Vec<&Install> {
        let (since, until) = (self.range.since(now()), self.range.until());
        self.data.installs.iter().filter(|i| i.started >= since && i.started < until).collect()
    }

    fn install_card(&self, n: usize, i: &Install, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let tool = installs::named(&i.tool);
        let name = tool.map(|t| t.name.clone()).unwrap_or_else(|| i.tool.clone());
        let by = match &i.agent {
            Some(a) => format!("Started by {}", self.agent_name(a)),
            None => "Not started by an AI agent trmbl knows".to_string(),
        };
        let (home, outside, unnamed) = (i.at(tool, Place::Registry), i.at(tool, Place::Outside), i.at(tool, Place::Unnamed));
        let registry = match home.is_empty() {
            true => small(format!("No connection to {name}'s own registry was seen."), &p),
            false => {
                let names: Vec<String> = home.iter().map(|s| s.server.clone()).collect();
                let sum = total(&home);
                small(format!("{name}'s own registry: {} · {} received, {} sent", join(&names, 3), bytes(sum.received), bytes(sum.sent)), &p)
            }
        };
        let rows: Vec<Div> = outside
            .iter()
            .enumerate()
            .map(|(k, s)| {
                div()
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(s.server.clone()))
                            .child(small(format!("{}{} sent, {} received", if s.company.is_empty() || s.company.parse::<std::net::IpAddr>().is_ok() { String::new() } else { format!("{} · ", s.company) }, bytes(s.amount.sent), bytes(s.amount.received)), &p)),
                    )
                    .child(self.block_button(&format!("install-{n}-{k}"), Block::Server(s.server.clone()), cx))
            })
            .collect();
        let chip_for = match outside.len() {
            0 => chip("Only its registry", p.good, p.good.opacity(0.14)),
            k => chip(count(k, "server outside its registry", "servers outside its registry"), p.warn, p.warn.opacity(0.14)),
        };
        card(&p)
            .mt(px(12.))
            .p(px(16.))
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().font_family("Menlo").font_weight(FontWeight::MEDIUM).child(format!("{} {}", i.tool, i.verb)))
                    .child(div().flex_1())
                    .children((!i.sends.is_empty()).then_some(chip_for)),
            )
            .child(small(format!("{by} · {} · {}", when(i.started), ending(i)), &p))
            .child(if i.sends.is_empty() { small("No connection was seen while it ran.", &p) } else { registry })
            .children((!rows.is_empty()).then(|| div().flex().flex_col().child(small("Outside its registry", &p).mb(px(6.))).children(rows)))
            .children((!unnamed.is_empty()).then(|| {
                let sum = total(&unnamed);
                small(format!("{} had no server name, so trmbl cannot say whether {} the registry: {} sent, {} received.", count(unnamed.len(), "address", "addresses"), if unnamed.len() == 1 { "it was" } else { "they were" }, bytes(sum.sent), bytes(sum.received)), &p)
            }))
    }

    pub fn installs_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let shown = self.installs_shown();
        let beyond = shown.iter().filter(|i| !i.at(installs::named(&i.tool), Place::Outside).is_empty()).count();
        let head = match (shown.len(), beyond) {
            (0, _) => format!("No install was seen {}", self.range.phrase()),
            (n, 0) => format!("{} {}, and none connected outside its registry", count(n, "install", "installs"), self.range.phrase()),
            (n, k) => format!("{} {}, and {} connected outside {} registry", count(n, "install", "installs"), self.range.phrase(), k, if k == 1 { "its" } else { "their" }),
        };
        let (start, hours) = self.agent_window();
        let mut tools: Vec<String> = vec![];
        for i in &self.data.installs {
            if !tools.contains(&i.tool) {
                tools.push(i.tool.clone());
            }
        }
        tools.sort();
        tools.truncate(chart::SLOTS);
        let line = |tool: &str| {
            let mut v = vec![0.0; hours];
            for i in self.data.installs.iter().filter(|i| i.tool == tool) {
                let at = i.started / 3600 - start;
                if at >= 0 && (at as usize) < hours {
                    v[at as usize] += 1.0;
                }
            }
            v
        };
        let series: Vec<chart::Series> = tools.iter().enumerate().map(|(k, t)| chart::Series { color: chart::color(k, &p), points: line(t) }).collect();
        let legend: Vec<Div> = tools
            .iter()
            .enumerate()
            .map(|(k, t)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .child(div().w(px(12.)).h(px(2.)).rounded(px(1.)).bg(chart::color(k, &p)))
                    .child(installs::named(t).map(|x| x.name.clone()).unwrap_or_else(|| t.clone()))
            })
            .collect();
        let known = join(&installs::catalog().iter().map(|t| t.name.clone()).collect::<Vec<_>>(), 12);
        let cards: Vec<Div> = shown.iter().enumerate().map(|(n, i)| self.install_card(n, i, cx)).collect();
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_start().gap(px(16.)).child(div().flex_1().min_w_0().child(title(head))).child(self.ranges(cx)))
            .child(soft("An install is a package tool bringing code onto this Mac. trmbl lists where the tool, and the programs it tied to that tool, connected while it ran. Connecting outside the registry is common: packages are often fetched from code hosts. It is listed so you can see where.", &p).mt(px(8.)))
            .children(self.block_asking(cx))
            .children(self.block_problem())
            .child(if self.data.installs.is_empty() {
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
                            .child(small(format!("Installs started, by hour, from {} to {}", when(start * 3600), when((start + hours as i64) * 3600 - 1)), &p))
                            .child(chart::counts(series, 140., &p))
                            .child(div().flex().flex_wrap().gap_x(px(18.)).gap_y(px(6.)).children(legend))
                            .child(small("The scale is stretched near zero so a single install shows.", &p)),
                    )
                    .children(cards)
                    .into_any_element()
            })
            .child(
                card(&p)
                    .mt(px(16.))
                    .p(px(16.))
                    .gap(px(6.))
                    .child(heading("How installs are found"))
                    .child(soft("trmbl reads the list of running programs once a second and knows a package tool by its name and the word after it, such as install or add. It keeps the tool and that word and nothing else from the command.", &p))
                    .child(soft("An install that starts and ends inside a second is missed. A program it starts is tied to the install when trmbl sees it running or first sees its connection, so one that ends before either can be missed. trmbl cannot see which packages came in, their versions, or what an install script read.", &p)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_an_install_ended() {
        let i = |ended: i64| Install { id: 1, tool: "packhouse".into(), verb: "install".into(), started: 1_000, ended, agent: None, sends: vec![] };
        assert_eq!(ending(&i(0)), "still running");
        assert_eq!(ending(&i(installs::LOST)), "trmbl was not running when it ended");
        assert!(ending(&i(1_048)).starts_with("took "));
    }
}
