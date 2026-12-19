use gpui::{hsla, rgb, App, Hsla};
use gpui_component::{Theme, ThemeMode};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub back: Hsla,
    pub side: Hsla,
    pub card: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub text: Hsla,
    pub soft: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub tint: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub warn_tint: Hsla,
    pub bad: Hsla,
    pub bad_tint: Hsla,
}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark,
            back: c(0x000000),
            side: c(0x000000),
            card: c(0x0b0c0e),
            line: c(0x23262b),
            hover: c(0x15171a),
            text: c(0xf2f3f5),
            soft: c(0x9aa1ad),
            accent: c(0xe3e83d),
            on_accent: c(0x000000),
            tint: hsla(0.172, 0.79, 0.57, 0.14),
            good: c(0x6fd39c),
            warn: c(0xf2c25c),
            warn_tint: hsla(0.112, 0.85, 0.65, 0.13),
            bad: c(0xff8a80),
            bad_tint: hsla(0.01, 1.0, 0.75, 0.13),
        }
    } else {
        Palette {
            dark,
            back: c(0xffffff),
            side: c(0xf7f8fa),
            card: c(0xffffff),
            line: c(0xe3e6eb),
            hover: c(0xf1f3f6),
            text: c(0x16181d),
            soft: c(0x5d6470),
            accent: c(0x0b0c0e),
            on_accent: c(0xe3e83d),
            tint: c(0xf1f49c),
            good: c(0x1b7f4b),
            warn: c(0x8a5a00),
            warn_tint: hsla(0.112, 1.0, 0.45, 0.12),
            bad: c(0xb3261e),
            bad_tint: hsla(0.01, 0.7, 0.45, 0.09),
        }
    }
}

pub fn apply(forced: Option<bool>, cx: &mut App) -> Palette {
    let dark = forced.unwrap_or(true);
    let p = palette(dark);
    if Theme::global(cx).is_dark() != dark || Theme::global(cx).background != p.back {
        Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
        let t = Theme::global_mut(cx);
        t.background = p.back;
        t.foreground = p.text;
        t.border = p.line;
        t.input = p.line;
        t.ring = p.accent;
        t.caret = p.accent;
        t.muted_foreground = p.soft;
        t.primary = p.accent;
        t.primary_foreground = p.on_accent;
        t.selection = p.tint;
        t.popover = p.card;
        t.popover_foreground = p.text;
    }
    p
}
