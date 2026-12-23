use super::parts::{card, heading, primary, secondary, section, small, soft, title};
use super::Shell;
use crate::blocks::{Block, Hold, Wall};
use gpui::prelude::*;
use gpui::{div, px, Context, Div, FontWeight, SharedString, Stateful};
use gpui_component::input::Input;

pub fn warning(b: &Block) -> String {
    match b {
        Block::Server(n) => format!(
            "Nothing on this Mac will reach {n}. trmbl blocks every address it knows for this name and looks the name up again every 15 seconds while trmbl is running. Big sites share addresses, so this can also stop other sites that use the same ones."
        ),
        Block::Company(c) => format!(
            "Nothing on this Mac will reach the servers trmbl knows from {c}. A server of theirs that this Mac has never used is blocked after its first contact, while trmbl is running. If an app needs {c} to work, that app may stop working until you unblock it."
        ),
        Block::Country(c) => format!(
            "Nothing on this Mac will reach networks registered in {c}. This goes by where each network is registered, so some machines there may sit elsewhere, and some sites you use may stop working."
        ),
        Block::List(l) => format!(
            "Nothing on this Mac will reach the {} it has already sent to. One it has never used is blocked after its first contact, while trmbl is running. Only servers whose name trmbl read are counted. An address this Mac has also used for something else is left alone, so those can still get through. A site that later moves to a blocked address is stopped too.",
            crate::blocks::list_name(l).to_lowercase()
        ),
    }
}

pub fn standing(wall: &Wall, now: i64) -> (bool, String) {
    let held = super::parts::count(wall.wanted, "address or range", "addresses and ranges");
    match wall.hold(now) {
        Hold::Empty => (true, "trmbl does not know an address for these yet, so nothing is blocked right now.".into()),
        Hold::Checking => (false, "Checking that macOS's firewall has your list. This takes a few seconds.".into()),
        Hold::Holding => (false, format!("In place. macOS's firewall is holding {held}.")),
        Hold::Silent => (true, "trmbl's helper is not answering, so trmbl cannot tell whether your blocks are in place. Restart your Mac, or turn the helper off and on again in Settings.".into()),
        Hold::Failing => (true, "Not in place. macOS's firewall is not holding your whole list, so some of it can still be reached. trmbl keeps trying. Another firewall or VPN app can cause this.".into()),
    }
}

pub fn detours(tunnel: Option<&str>, proxies: &[String], relay: bool, tor: bool) -> Vec<(bool, String)> {
    let mut out = vec![];
    if let Some(t) = tunnel {
        out.push((false, format!("A VPN is on ({t}). Blocks still apply: trmbl blocks where each app sends before the VPN wraps it.")));
    }
    if !proxies.is_empty() {
        out.push((true, format!("A proxy is on ({}). Apps that use it only show the proxy's address, so they can get past blocks.", proxies.join(", "))));
    }
    if relay {
        out.push((true, "iCloud Private Relay is in use. Safari traffic through it only shows Apple's relay, so it can get past blocks.".into()));
    }
    if tor {
        out.push((true, "Tor is in use. Traffic through Tor only shows the Tor network, so it can get past blocks.".into()));
    }
    out
}

pub fn origins<'a>(countries: impl Iterator<Item = &'a str>, skip: bool) -> Option<String> {
    if skip {
        return None;
    }
    let mut seen: Vec<&str> = vec![];
    for c in countries {
        if !seen.contains(&c) {
            seen.push(c);
        }
    }
    let shown: Vec<String> = seen.iter().take(3).map(|c| format!("{} {c}", crate::owners::flag(c))).collect();
    match seen.len() {
        0 => None,
        n if n > 3 => Some(format!("{} and {} more", shown.join(", "), n - 3)),
        _ => Some(shown.join(", ")),
    }
}

pub fn private_relay(name: &str) -> bool {
    name.starts_with("mask") && name.ends_with(".icloud.com")
}

impl Shell {
    fn standing_card(&self) -> Option<Div> {
        let p = self.p;
        if self.blocks.on.is_empty() || self.live.helper_old || !crate::relay::allowed_already() {
            return None;
        }
        let (wrong, line) = standing(&self.live.wall, crate::engine::now());
        Some(card(&p).mt(px(14.)).p(px(16.)).child(soft(line, &p).when(wrong, |d| d.text_color(p.bad))))
    }

    fn detour_card(&self) -> Option<Div> {
        let p = self.p;
        let relay = self.data.servers.iter().any(|s| private_relay(&s.name));
        let lines = detours(self.live.tunnel.as_deref(), &self.live.network.proxies, relay, self.live.tor_on);
        if lines.is_empty() {
            return None;
        }
        Some(card(&p).mt(px(14.)).p(px(16.)).flex().flex_col().gap(px(6.)).children(lines.into_iter().map(|(leaks, line)| soft(line, &p).when(leaks, |d| d.text_color(p.warn)))))
    }

    pub fn blocked_by(&self, server: &str, company: &str, country: Option<&str>) -> Option<Block> {
        self.blocks.on.iter().find(|b| b.covers(server, company, country) || matches!(b, Block::List(l) if self.data.lists.has(l, server))).cloned()
    }

    pub fn change_blocks(&mut self, change: impl FnOnce(&mut crate::blocks::Blocks), cx: &mut Context<Self>) {
        let before = self.blocks.clone();
        change(&mut self.blocks);
        match self.engine.set_blocks(&self.blocks) {
            Ok(_) => self.block_note = None,
            Err(why) => {
                self.blocks = before;
                let _ = self.engine.set_blocks(&self.blocks);
                self.block_note = Some(why);
            }
        }
        self.block_ask = None;
        cx.notify();
    }

    pub fn block_button(&self, id: &str, b: Block, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.p;
        let on = self.blocks.on.contains(&b);
        let id = SharedString::from(format!("block-{id}"));
        if on {
            return secondary(id, if matches!(b, Block::List(_)) { "Turn off" } else { "Unblock" }, &p).on_click(cx.listener(move |s, _, _, cx| {
                let b = b.clone();
                s.change_blocks(|all| {
                    all.toggle(b);
                }, cx);
            }));
        }
        let label = match &b {
            Block::List(_) => "Turn on".to_string(),
            _ => format!("Block {}", b.what().to_lowercase()),
        };
        secondary(id, label, &p).on_click(cx.listener(move |s, _, _, cx| {
            s.block_ask = Some(b.clone());
            s.block_note = None;
            cx.notify();
        }))
    }

    pub fn block_asking(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let b = self.block_ask.clone()?;
        let go = b.clone();
        let needs = !crate::relay::allowed_already() || self.live.helper_old;
        Some(
            card(&p)
                .mt(px(12.))
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(heading(if matches!(b, Block::List(_)) { format!("Turn on {}?", b.label()) } else { format!("Block {}?", b.label()) }))
                .child(soft(warning(&b), &p))
                .when(needs, |d| d.child(small("Blocking runs through trmbl's helper. It starts working once the helper is set up or updated on the Firewall page.", &p)))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(secondary("block-no", "Cancel", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.block_ask = None;
                            cx.notify();
                        })))
                        .child(primary("block-yes", if matches!(go, Block::List(_)) { "Turn on" } else { "Block" }, &p).bg(p.bad).text_color(p.back).on_click(cx.listener(move |s, _, _, cx| {
                            let b = go.clone();
                            s.change_blocks(|all| {
                                all.toggle(b);
                            }, cx);
                        }))),
                ),
        )
    }

    pub fn block_problem(&self) -> Option<Div> {
        let p = self.p;
        self.block_note.clone().map(|why| card(&p).mt(px(12.)).p(px(16.)).child(soft(why, &p).text_color(p.bad)))
    }

    fn helper_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let allowed = crate::relay::allowed_already();
        let old = self.live.helper_old;
        if allowed && !old {
            return None;
        }
        let (head, text) = if old {
            ("Update the helper to check your blocks", "Blocking needs a small update to trmbl's helper. It asks for your password once. Until then, trmbl cannot tell whether your blocks are in place.")
        } else {
            ("Set up the helper to start blocking", "trmbl blocks through the same helper that shows server names. Allow it once, and your list takes effect.")
        };
        Some(
            card(&p)
                .p(px(16.))
                .flex_row()
                .items_center()
                .gap(px(16.))
                .child(div().flex_1().min_w_0().child(heading(head)).child(soft(text, &p)))
                .child(if old {
                    primary("update-helper-block", "Update it", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.engine.allow();
                        s.live = s.engine.live();
                        cx.notify();
                    }))
                } else {
                    primary("setup-block", "Set up", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.setup = true;
                        cx.notify();
                    }))
                }),
        )
    }

    fn profiles_section(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let current = self.blocks.profile.clone();
        let names: Vec<String> = self.blocks.profiles.keys().cloned().collect();
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        let none_on = current.is_none();
        chips = chips.child(super::parts::filter_chip("profile-none", "No profile", none_on, &p).on_click(cx.listener(|s, _, _, cx| {
            s.change_blocks(|all| all.switch(None), cx);
        })));
        for name in names {
            let on = current.as_deref() == Some(name.as_str());
            let pick = name.clone();
            chips = chips.child(super::parts::filter_chip(SharedString::from(format!("profile-{name}")), name.clone(), on, &p).on_click(cx.listener(move |s, _, _, cx| {
                let n = pick.clone();
                s.change_blocks(|all| all.switch(Some(&n)), cx);
            })));
        }
        let forget = current.clone();
        section("Profiles")
            .child(soft("A profile is a saved list. Switch to Work, Travel or anything you name, and the list changes at once.", &p))
            .child(chips.mt(px(10.)))
            .child(
                div()
                    .mt(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(220.)).child(Input::new(&self.fields.profile)))
                    .child(secondary("profile-save", "Save this list as", &p).on_click(cx.listener(|s, _, _, cx| {
                        let name = s.typed(&s.fields.profile, cx);
                        if name.is_empty() {
                            return;
                        }
                        s.change_blocks(|all| all.save_as(&name), cx);
                    })))
                    .when_some(forget, |d, name| {
                        d.child(secondary("profile-forget", format!("Delete {name}"), &p).on_click(cx.listener(move |s, _, _, cx| {
                            let n = name.clone();
                            s.change_blocks(|all| all.forget(&n), cx);
                        })))
                    }),
            )
    }

    fn lists_section(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let cover = &self.data.lists;
        let rows: Vec<Div> = crate::blocks::LISTS
            .iter()
            .enumerate()
            .map(|(i, list)| {
                let b = Block::List(list.to_string());
                let on = self.blocks.on.contains(&b);
                let (servers, addresses, alone) = (cover.servers(list), cover.addresses(list), cover.left_alone(list));
                let found = match (servers, on) {
                    (0, _) => "This Mac has not sent to one yet.".to_string(),
                    (_, true) => format!("On. It covers {} for {}.", super::parts::count(addresses, "address", "addresses"), super::parts::count(servers, "server this Mac has used", "servers this Mac has used")),
                    (_, false) => format!("Would block {} for {}.", super::parts::count(addresses, "address", "addresses"), super::parts::count(servers, "server this Mac has used", "servers this Mac has used")),
                };
                let shared = (alone > 0).then(|| format!("{} left alone because this Mac also used {} for something else.", super::parts::count(alone, "address is", "addresses are"), if alone == 1 { "it" } else { "them" }));
                div()
                    .px(px(16.))
                    .py(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(crate::blocks::list_name(list)))
                            .child(small(crate::blocks::list_about(list), &p))
                            .child(small(found, &p))
                            .children(shared.map(|t| small(t, &p).text_color(p.warn))),
                    )
                    .child(self.block_button(&format!("list-{list}"), b, cx))
            })
            .collect();
        section("Block lists inside trmbl").child(card(&p).children(rows)).child(small("These lists are inside trmbl. Nothing is downloaded. A list covers only servers this Mac has already sent to, by address, and only where trmbl read the server's name.", &p).mt(px(8.)))
    }

    pub fn blocked_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let list: Vec<Block> = self.blocks.on.iter().cloned().collect();
        let headline = match list.len() {
            0 => "Nothing is blocked".to_string(),
            n => format!("{} blocked", super::parts::count(n, "thing is", "things are")),
        };
        let rows: Vec<Div> = list
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let covered: Vec<&crate::risk::Server> = self.data.servers.iter().filter(|s| b.covers(&s.name, &s.company, s.country)).collect();
                let reach = match b {
                    Block::List(l) => self.data.lists.servers(l),
                    _ => covered.len(),
                };
                let homes = origins(covered.iter().filter_map(|s| s.country), matches!(b, Block::Country(_)));
                div()
                    .px(px(16.))
                    .py(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child(b.label())).when_some(homes, |d, h| d.child(small(h, &p))))
                            .when(self.live.wall.counts.get(b) == Some(&0), |d| d.child(small("No address known yet, so this one is not blocked.", &p).text_color(p.warn)))
                            .child(small(format!("{}. {}", b.what(), match (reach, b) {
                                (0, Block::List(_)) => "No server like this seen yet".to_string(),
                                (n, Block::List(_)) => format!("Covers {}", super::parts::count(n, "server this Mac has used", "servers this Mac has used")),
                                (0, _) => "No server in this period".to_string(),
                                (n, _) => format!("Covers {}", super::parts::count(n, "server seen in this period", "servers seen in this period")),
                            }), &p)),
                    )
                    .child(self.block_button(&format!("row-{i}"), b.clone(), cx))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .child(title(headline))
            .child(soft("Pick Block on any server, company or country and it lands here, or turn on a list below. Blocked means nothing on this Mac can send to it or hear back from it. Your network, this Mac's own devices and trmbl's updates are never blocked.", &p).mt(px(8.)))
            .children(self.helper_card(cx).map(|c| c.mt(px(14.))))
            .children(self.standing_card())
            .children(self.detour_card())
            .children(self.block_problem())
            .child(section("Blocked now").child(if rows.is_empty() {
                super::parts::empty("Nothing yet. Open a server, a company or a country on Servers and pick Block.", &p)
            } else {
                card(&p).children(rows)
            }))
            .child(self.lists_section(cx))
            .child(self.profiles_section(cx))
            .child(section("What blocking cannot do yet").child(soft("Blocking one app, or asking before an app connects, needs a part of macOS that only Apple-approved apps may use. trmbl will add it once it has that approval. Blocking by server, company and country works for every app today.", &p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_where_blocked_servers_are() {
        assert_eq!(origins(["US", "US"].into_iter(), false), Some(format!("{} US", crate::owners::flag("US"))));
        assert_eq!(origins(["US", "DE", "FR", "JP"].into_iter(), false).unwrap().ends_with("and 1 more"), true);
        assert_eq!(origins(["US"].into_iter(), true), None);
        assert_eq!(origins([].into_iter(), false), None);
    }

    #[test]
    fn says_which_routes_get_past_blocks() {
        assert!(detours(None, &[], false, false).is_empty());
        let vpn = detours(Some("utun4"), &[], false, false);
        assert_eq!(vpn.len(), 1);
        assert!(!vpn[0].0 && vpn[0].1.contains("utun4"));
        let all = detours(Some("utun4"), &["HTTP 10.0.0.2:3128".into()], true, true);
        assert_eq!(all.iter().filter(|(leaks, _)| *leaks).count(), 3);
        assert!(all[1].1.contains("10.0.0.2:3128"));
        assert!(private_relay("mask.icloud.com") && private_relay("mask-h2.icloud.com"));
        assert!(!private_relay("p52-caldav.icloud.com") && !private_relay("mask.example"));
    }

    #[test]
    fn the_page_never_says_in_place_without_word_from_the_firewall() {
        let wall = |wanted, firewall| Wall { wanted, firewall, changed: 1000, counts: Default::default() };
        let says = |held| Some(crate::blocks::Firewall { at: 1100, wanted: 2, held });
        assert_eq!(standing(&wall(2, says(2)), 1100), (false, "In place. macOS's firewall is holding 2 addresses and ranges.".into()));
        assert!(standing(&wall(2, says(0)), 1100).1.starts_with("Not in place"));
        assert!(standing(&wall(2, None), 1100).1.contains("not answering"));
        assert!(standing(&wall(2, None), 1010).1.starts_with("Checking"));
        assert!(standing(&wall(0, says(0)), 1100).1.contains("nothing is blocked right now"));
    }

    #[test]
    fn each_kind_of_block_explains_what_it_stops() {
        assert!(warning(&Block::Server("a.example".into())).contains("share addresses"));
        assert!(warning(&Block::Company("Alpha".into())).contains("after its first contact"));
        assert!(warning(&Block::Server("a.example".into())).contains("looks the name up again"));
        assert!(warning(&Block::Country("Germany".into())).contains("registered"));
    }
}
