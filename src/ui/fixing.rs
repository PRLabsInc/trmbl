use super::parts::{primary, secondary, small, soft};
use super::Shell;
use crate::fixes::Fix;
use crate::notices::Notice;
use gpui::prelude::*;
use gpui::{div, px, Context, Div, SharedString};

impl Shell {
    fn run_fix(&mut self, key: String, fix: Fix, cx: &mut Context<Self>) {
        self.fix_ask = None;
        self.fix_note = None;
        let work = cx.background_spawn(async move { fix.run() });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |s, cx| {
                s.fix_note = match done {
                    Ok(said) if said.is_empty() => None,
                    Ok(said) => Some((key, said)),
                    Err(why) => Some((key, why)),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn fix_part(&self, n: &Notice, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let fix = crate::fixes::for_notice(&n.key)?;
        let key = n.key.clone();
        let asking = self.fix_ask.as_deref() == Some(key.as_str());
        let said = self.fix_note.as_ref().filter(|(k, _)| *k == key).map(|(_, said)| said.clone());
        let id = |what: &str| SharedString::from(format!("fix-{what}-{key}"));
        let mut part = div().mt(px(6.)).flex().flex_col().gap(px(8.));
        if asking {
            let go = fix.clone();
            let k = key.clone();
            part = part.child(soft(fix.ask().unwrap_or_default(), &p).text_size(px(12.5))).child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(secondary(id("no"), "Cancel", &p).on_click(cx.listener(|s, _, _, cx| {
                        s.fix_ask = None;
                        cx.notify();
                    })))
                    .child(primary(id("yes"), fix.label(), &p).on_click(cx.listener(move |s, _, _, cx| s.run_fix(k.clone(), go.clone(), cx)))),
            );
        } else {
            let k = key.clone();
            part = part.child(div().flex().child(secondary(id("go"), fix.label(), &p).on_click(cx.listener(move |s, _, _, cx| {
                if fix.ask().is_some() {
                    s.fix_ask = Some(k.clone());
                    s.fix_note = None;
                    cx.notify();
                } else {
                    s.run_fix(k.clone(), fix.clone(), cx);
                }
            }))));
        }
        Some(part.children(said.map(|said| small(said, &p))))
    }
}
