use super::parts::{body, card, chip, heading, primary, secondary, soft, title};
use super::Shell;
use crate::ledger::Names;
use gpui::prelude::*;
use gpui::{div, img, px, Context, Div, FontWeight};
use gpui_component::{Icon, Sizable};

impl Shell {
    pub fn needs_setup(&self) -> bool {
        self.setup
    }

    fn finish_setup(&mut self, cx: &mut Context<Self>) {
        self.setup = false;
        if let Ok(store) = self.engine.store.lock() {
            let _ = store.set_note("setup_done", &true);
        }
        cx.notify();
    }

    fn setup_row(&self, icon: &'static str, head: &'static str, text: &'static str, state: &'static str, needs: bool, first: bool) -> Div {
        let p = self.p;
        div()
            .px(px(18.))
            .py(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .when(!first, |d| d.border_t_1().border_color(p.line))
            .child(Icon::empty().path(format!("ports/{icon}.svg")).text_color(p.accent))
            .child(div().flex_1().min_w_0().child(heading(head)).child(soft(text, &p)))
            .child(if needs { chip(state, p.on_accent, p.accent) } else { chip(state, p.soft, p.hover) })
    }

    pub fn setup_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let names = self.live.names.clone();
        let (state, needs) = match names {
            Names::On | Names::Starting => ("Allowed", false),
            Names::Asking => ("Waiting for you", true),
            _ => ("Your password, once", true),
        };
        let done = !needs;
        let why = match &names {
            Names::Failed(why) => Some(why.clone()),
            _ => None,
        };
        div().w_full().flex().justify_center().child(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(640.))
            .child(img("brand/trmbl-sticker.svg").w(px(216.)).h(px(87.)))
            .child(title("Set up once. Then it speaks up only when something changes.").mt(px(18.)))
            .child(soft("This is everything trmbl uses. You see it all here first, you say yes once, and it stays on this Mac.", &p).mt(px(6.)))
            .child(
                card(&p)
                    .flex_none()
                    .mt(px(20.))
                    .child(self.setup_row("wifi", "Which app sends what, and where", "Counts from macOS.", "Nothing to allow", false, true))
                    .child(self.setup_row("headphones", "Every port, in and out", "Wi-Fi, headphone jack, mic, speakers, disks, camera on or off. Counted, never recorded.", "Nothing to allow", false, false))
                    .child(self.setup_row("disk", "Your history, locked", "Encrypted on this Mac. The key is locked to its security chip when it has one.", "Nothing to allow", false, false))
                    .child(self.setup_row("bell", "Notifications when something changes", "A new device on your network, a copycat Wi-Fi, a new app going online. Your Mac asks once, the first time there is news.", "Asked later", false, false))
                    .child(self.setup_row("cable", "Server names and the kind of data", "Adds a small helper that runs macOS's own network tool, only while trmbl is open.", state, needs, false)),
            )
            .child(
                card(&p).flex_none().mt(px(12.)).p(px(16.)).gap(px(4.)).child(div().font_weight(FontWeight::MEDIUM).child("trmbl never asks for these")).child(body(
                    "Microphone, camera, screen recording, location, contacts, photos, accessibility, full disk access. It has no account. Its only calls out are to check for a new version and download it.",
                ).text_color(p.soft)),
            )
            .children(why.map(|w| div().mt(px(12.)).text_color(p.warn).child(w)))
            .child(
                div()
                    .mt(px(20.))
                    .flex()
                    .gap(px(10.))
                    .when(done, |d| d.child(primary("setup-done", "Open trmbl", &p).on_click(cx.listener(|s, _, _, cx| s.finish_setup(cx)))))
                    .when(!done, |d| {
                        d.child(primary("setup-allow", "Allow everything", &p).on_click(cx.listener(|s, _, _, cx| {
                            s.engine.allow();
                            s.live = s.engine.live();
                            cx.notify();
                        })))
                        .child(secondary("setup-skip", "Start without names", &p).on_click(cx.listener(|s, _, _, cx| s.finish_setup(cx))))
                    }),
            )
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::empty().path("ports/power.svg").xsmall().text_color(p.soft))
                    .child(soft("Change your mind any time: Settings, Permissions, Turn off removes it.", &p)),
            ),
        )
    }
}
