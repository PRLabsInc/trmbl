use super::parts::{body, card, heading, primary, secondary, section, small, soft};
use super::Shell;
use crate::update::{self, State};
use gpui::prelude::*;
use gpui::{div, img, px, ClipboardItem, Context, Div, FontWeight};
use gpui_component::{Icon, IconName, Sizable};

impl Shell {
    fn about_row(&self, label: &'static str, hint: &'static str, value: String, first: bool, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let copy = value.clone();
        div()
            .px(px(16.))
            .py(px(11.))
            .flex()
            .items_center()
            .gap(px(14.))
            .when(!first, |d| d.border_t_1().border_color(p.line))
            .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(label)).child(small(hint, &p)))
            .child(div().flex_none().text_color(p.soft).child(value))
            .child(
                div()
                    .id(label)
                    .flex_none()
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(Icon::new(IconName::Copy).xsmall().text_color(p.soft))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        s.notice = Some(format!("{label} copied").into());
                        cx.notify();
                    })),
            )
    }

    fn update_card(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let box_ = || card(&p).p(px(16.)).flex_row().items_center().gap(px(16.));
        let checking = self.checking.is_some();
        let again = |label: &'static str, cx: &mut Context<Self>| {
            let button = secondary("check-update", if checking { "Checking" } else { label }, &p);
            match checking {
                true => button.text_color(p.soft),
                false => button.on_click(cx.listener(|s, _, _, cx| {
                    s.checking = Some(s.beats);
                    s.engine.fetch_updates();
                    cx.notify();
                })),
            }
        };
        let status = match (checking, self.live.fetch_note.is_empty(), self.live.fetched_at) {
            (true, _, _) => Some(small("Asking the prlabs server for a new version.", &p)),
            (false, false, _) => Some(small(self.live.fetch_note.clone(), &p).text_color(p.warn)),
            (false, true, at) if at > 0 => Some(small(format!("Checked {}. Nothing newer.", super::pages::when(at)), &p)),
            _ => None,
        };
        if self.updating {
            return box_().child(heading("Getting the update ready. trmbl closes and opens again by itself."));
        }
        match &self.update {
            State::Ready(r) => box_()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(heading(format!("trmbl {} (build {}) is ready", r.version, r.build)))
                        .children(self.auto_update.then(|| soft("It installs by itself the next time you quit trmbl.", &p)))
                        .children(r.notes.lines().filter(|l| !l.trim().is_empty()).map(|l| soft(l.to_string(), &p))),
                )
                .child(primary("install-update", "Restart to update", &p).on_click(cx.listener(|s, _, _, cx| s.restart_to_update(cx)))),
            State::Latest => box_()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(heading("You have the latest version"))
                        .child(soft("trmbl asks prlabs for a new version a few times a day and only takes ones signed by prlabs. Nothing about you or your Mac is sent.", &p))
                        .children(status),
                )
                .child(again("Check now", cx)),
            State::Off(why) => box_().child(div().flex_1().min_w_0().child(heading("Updates are off here")).child(soft(*why, &p))),
            State::Broken(why) => box_().child(div().flex_1().min_w_0().child(heading("An update was refused")).child(soft(why.clone(), &p))).child(again("Check again", cx)),
        }
    }

    fn install_note(&self) -> Option<Div> {
        let p = self.p;
        let last = self.installed.as_ref()?;
        let current = update::build();
        match (last.ok, current == Some(last.build)) {
            (true, true) => Some(card(&p).p(px(16.)).child(heading(format!("Updated to build {}", last.build)))),
            (false, _) => Some(
                card(&p)
                    .p(px(16.))
                    .gap(px(4.))
                    .child(heading(format!("Build {} could not be installed", last.build)))
                    .child(body(last.why.clone()).text_color(p.warn)),
            ),
            _ => None,
        }
    }

    fn auto_card(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let on = self.auto_update;
        let text = match on {
            true => "On. A new version downloads in the background and installs when you quit.",
            false => "Off. trmbl does not look for new versions by itself.",
        };
        let button = if on { secondary("auto-update", "Turn off", &p) } else { primary("auto-update", "Turn on", &p) };
        card(&p)
            .p(px(16.))
            .flex_row()
            .items_center()
            .gap(px(16.))
            .child(div().flex_1().min_w_0().child(heading("Update automatically")).child(soft(text, &p)))
            .child(button.on_click(cx.listener(|s, _, _, cx| {
                s.auto_update = !s.auto_update;
                s.asked_stage = None;
                if let Ok(store) = s.engine.store.lock() {
                    let _ = store.set_note("auto_update", &s.auto_update);
                }
                cx.notify();
            })))
    }

    fn login_card(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let state = crate::login::state();
        let button = match state {
            crate::login::State::Off => Some(primary("start-at-login", "Turn on", &p)),
            crate::login::State::On | crate::login::State::NeedsApproval => Some(secondary("start-at-login", "Turn off", &p)),
            crate::login::State::Unavailable => None,
        };
        card(&p)
            .p(px(16.))
            .flex_row()
            .items_center()
            .gap(px(16.))
            .child(div().flex_1().min_w_0().child(heading("Keep counting from login")).child(soft(state.text(), &p)))
            .children(button.map(|b| {
                b.on_click(cx.listener(move |_, _, _, cx| {
                    crate::login::set(state == crate::login::State::Off);
                    cx.notify();
                }))
            }))
    }

    pub fn about_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let build = update::build().map(|b| b.to_string()).unwrap_or_else(|| "Development".into());
        let notice = self.notice.clone();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(8.))
                    .gap(px(10.))
                    .child(img("brand/trmbl-sticker.svg").w(px(216.)).h(px(87.)))
                    .child(div().mt(px(6.)).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(format!("trmbl {}", crate::version())))
                    .child(soft("Shows where your data is headed, and keeps everything on this Mac.", &p))
                    .child(body("A product of prlabs, Inc.")),
            )
            .child(
                section("Updates")
                    .children(self.install_note())
                    .child(self.update_card(cx))
                    .children((!self.live.launch_note.is_empty()).then(|| body(self.live.launch_note.clone()).text_color(p.warn)))
                    .child(self.auto_card(cx))
                    .child(self.login_card(cx)),
            )
            .child(
                section("About this version").child(
                    card(&p)
                        .child(self.about_row("Name", "What this app is called.", "trmbl".into(), true, cx))
                        .child(self.about_row("Version", "The version of this app.", env!("CARGO_PKG_VERSION").into(), false, cx))
                        .child(self.about_row("Build", "Goes up with every build.", build, false, cx))
                        .child(self.about_row("Commit", "The exact code this app was made from.", update::commit().into(), false, cx))
                        .child(self.about_row("Built", "When this app was made.", update::built().into(), false, cx))
                        .child(self.about_row("Made for", "The kind of Mac this build runs on.", update::chip().into(), false, cx))
                        .child(self.about_row("Made by", "The company that makes and owns trmbl.", "prlabs, Inc.".into(), false, cx)),
                ),
            )
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(secondary("copy-about", "Copy all for a bug report", &p).on_click(cx.listener(|s, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(update::report()));
                        s.notice = Some("Copied".into());
                        cx.notify();
                    })))
                    .children(notice.map(|n| small(n, &p))),
            )
            .child(small("IP location by DB-IP (db-ip.com), licensed CC BY 4.0. Map outlines from Natural Earth.", &p).mt(px(24.)))
            .child(small("© 2026 prlabs, Inc. Open source under Apache 2.0.", &p).mt(px(6.)))
    }
}
