use super::theme::Palette;
use crate::kinds::Sensitivity;
use gpui::prelude::*;
use gpui::{canvas, div, fill, img, point, px, relative, size, AnyElement, Bounds, Div, ElementId, FontWeight, Hsla, PathBuilder, Pixels, SharedString, Stateful};
use gpui_component::{Icon, IconName, Sizable};
use std::path::{Path, PathBuf};

pub fn bytes(n: i64) -> String {
    let n = n.max(0) as f64;
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n;
    let mut unit = 0;
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 || value >= 100.0 {
        format!("{value:.0} {}", units[unit])
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

pub fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(24.)).line_height(px(30.)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

pub fn body(text: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).line_height(px(19.)).child(text.into())
}

pub fn soft(text: impl Into<SharedString>, p: &Palette) -> Div {
    body(text).text_color(p.soft)
}

pub fn small(text: impl Into<SharedString>, p: &Palette) -> Div {
    div().text_size(px(12.)).line_height(px(17.)).text_color(p.soft).child(text.into())
}

pub fn card(p: &Palette) -> Div {
    div().flex().flex_col().rounded(px(12.)).border_1().border_color(p.line).bg(p.card)
}

pub fn section(name: impl Into<SharedString>) -> Div {
    div().flex().flex_col().gap(px(10.)).mt(px(28.)).child(heading(name))
}

pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>, p: &Palette) -> Stateful<Div> {
    let p = *p;
    let id = id.into();
    let name = id.to_string();
    div()
        .id(id)
        .debug_selector(move || name)
        .flex_none()
        .h(px(30.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(p.accent)
        .text_color(p.on_accent)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.opacity(0.88))
        .active(|s| s.opacity(0.75))
        .child(text.into())
}

pub fn secondary(id: impl Into<ElementId>, text: impl Into<SharedString>, p: &Palette) -> Stateful<Div> {
    let p = *p;
    let id = id.into();
    let name = id.to_string();
    div()
        .id(id)
        .debug_selector(move || name)
        .flex_none()
        .h(px(30.))
        .px(px(13.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(p.line)
        .text_size(px(13.))
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover))
        .child(text.into())
}

pub fn secondary_icon(id: impl Into<ElementId>, icon: Icon, text: impl Into<SharedString>, p: &Palette) -> Stateful<Div> {
    let p = *p;
    let id = id.into();
    let name = id.to_string();
    div()
        .id(id)
        .debug_selector(move || name)
        .flex_none()
        .h(px(30.))
        .px(px(13.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(p.line)
        .text_size(px(13.))
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover))
        .child(icon.with_size(gpui_component::Size::Size(px(14.))))
        .child(text.into())
}

pub fn chip(text: impl Into<SharedString>, fore: Hsla, back: Hsla) -> Div {
    div().flex_none().px(px(8.)).py(px(2.)).rounded(px(6.)).bg(back).text_color(fore).text_size(px(11.5)).line_height(px(16.)).child(text.into())
}

pub fn tone(s: Sensitivity, p: &Palette) -> (Hsla, Hsla) {
    match s {
        Sensitivity::Watch => (p.warn, p.warn_tint),
        Sensitivity::Personal => (p.accent, p.tint),
        Sensitivity::Routine => (p.soft, p.hover),
    }
}

pub fn app_icon(path: Option<PathBuf>, fallback: IconName, edge: f32, p: &Palette) -> AnyElement {
    match path {
        Some(path) => img(path).size(px(edge)).flex_none().into_any_element(),
        None => div()
            .size(px(edge))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(edge * 0.22))
            .border_1()
            .border_color(p.line)
            .text_color(p.soft)
            .child(Icon::new(fallback).with_size(gpui_component::Size::Size(px(edge * 0.55))))
            .into_any_element(),
    }
}

pub fn icon_file(dir: &Path, id: &str) -> Option<PathBuf> {
    let file = crate::apps::icon_path(&dir.join("icons"), id);
    file.exists().then_some(file)
}

pub fn line_chart(points: Vec<f64>, color: Hsla, grid: Hsla, height: f32, beacon: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let width = f32::from(bounds.size.width);
            let tall = f32::from(bounds.size.height) - 8.0;
            if !grid.is_transparent() {
                for i in 0..3 {
                    let y = bounds.origin.y + px(4.0 + tall * i as f32 / 2.0);
                    window.paint_quad(fill(Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, px(1.))), grid));
                }
            }
            if points.len() < 2 {
                return;
            }
            let top = points.iter().cloned().fold(0.0f64, f64::max).max(1.0);
            let step = (width - 6.0) / (points.len() - 1) as f32;
            let at = |i: usize| {
                let y = 4.0 + tall * (1.0 - (points[i] / top) as f32);
                point(bounds.origin.x + px(step * i as f32), bounds.origin.y + px(y))
            };
            let mut area = PathBuilder::fill();
            area.move_to(point(at(0).x, bounds.origin.y + px(4.0 + tall)));
            for i in 0..points.len() {
                area.line_to(at(i));
            }
            area.line_to(point(at(points.len() - 1).x, bounds.origin.y + px(4.0 + tall)));
            area.close();
            if let Ok(path) = area.build() {
                window.paint_path(path, color.opacity(0.08));
            }
            let mut line = PathBuilder::stroke(px(1.6));
            line.move_to(at(0));
            for i in 1..points.len() {
                line.line_to(at(i));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
            if beacon {
                let end = at(points.len() - 1);
                let dot = |r: f32, c: Hsla| fill(Bounds::new(point(end.x - px(r), end.y - px(r)), size(px(r * 2.), px(r * 2.))), c).corner_radii(px(r));
                window.paint_quad(dot(6.0, color.opacity(0.2)));
                window.paint_quad(dot(3.0, color));
            }
        },
    )
    .w_full()
    .h(px(height))
}

pub fn meter(share: f32, color: Hsla, p: &Palette) -> Div {
    div()
        .h(px(3.))
        .w_full()
        .rounded(px(2.))
        .bg(p.hover)
        .child(div().h_full().rounded(px(2.)).bg(color).w(relative(share.clamp(0.004, 1.0))))
}

pub fn empty(text: impl Into<SharedString>, p: &Palette) -> Div {
    card(p).p(px(20.)).child(soft(text, p))
}

pub fn mark(path: Option<SharedString>, fallback: IconName, edge: f32, p: &Palette) -> AnyElement {
    match path {
        Some(path) => div().size(px(edge)).flex_none().child(img(path).size(px(edge))).into_any_element(),
        None => div()
            .size(px(edge))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_color(p.soft)
            .child(Icon::new(fallback).with_size(gpui_component::Size::Size(px(edge * 0.85))))
            .into_any_element(),
    }
}

pub fn named(logo: AnyElement, text: impl Into<SharedString>) -> Div {
    div().flex().items_center().gap(px(6.)).min_w_0().child(logo).child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(text.into()))
}

pub fn filter_chip(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool, p: &Palette) -> Stateful<Div> {
    let p = *p;
    let id = id.into();
    let name = id.to_string();
    div()
        .id(id)
        .debug_selector(move || name)
        .flex_none()
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(7.))
        .border_1()
        .text_size(px(12.))
        .cursor_pointer()
        .when(on, |d| d.border_color(p.accent).bg(p.tint).text_color(p.accent))
        .when(!on, |d| d.border_color(p.line).hover(move |s| s.bg(p.hover)))
        .child(text.into())
}
