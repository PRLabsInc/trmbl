use super::parts::bytes;
use super::theme::Palette;
use gpui::prelude::*;
use gpui::{canvas, div, fill, point, px, rgb, size, Bounds, Hsla, PathBuilder, Pixels, Point, Window};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

pub const SLOTS: usize = 5;
const PULSE_MS: u128 = 1600;

pub fn color(slot: usize, p: &Palette) -> Hsla {
    let hex = match p.dark {
        false => [0x2a78d6, 0xeb6834, 0x1baf7a, 0xeda100, 0xe87ba4],
        true => [0xe3e83d, 0x3987e5, 0xd95926, 0x199e70, 0xd55181],
    };
    rgb(hex[slot % SLOTS]).into()
}

#[derive(Default)]
pub struct Slots {
    held: [Option<String>; SLOTS],
}

impl Slots {
    pub fn update(&mut self, lines: &HashMap<String, VecDeque<u64>>) {
        let total = |id: &str| lines.get(id).map(|l| l.iter().sum::<u64>()).unwrap_or(0);
        for slot in self.held.iter_mut() {
            if slot.as_ref().is_some_and(|id| total(id) == 0) {
                *slot = None;
            }
        }
        let mut waiting: Vec<(u64, &String)> =
            lines.keys().filter(|id| !self.held.iter().flatten().any(|h| h == *id)).map(|id| (total(id), id)).filter(|(t, _)| *t > 0).collect();
        waiting.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        for (sum, id) in waiting {
            if let Some(free) = self.held.iter_mut().find(|s| s.is_none()) {
                *free = Some(id.clone());
                continue;
            }
            let smallest = self.held.iter_mut().min_by_key(|s| s.as_deref().map(total).unwrap_or(0));
            if let Some(slot) = smallest.filter(|s| sum > 2 * s.as_deref().map(total).unwrap_or(0)) {
                *slot = Some(id.clone());
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &String)> {
        self.held.iter().enumerate().filter_map(|(i, id)| id.as_ref().map(|id| (i, id)))
    }
}

pub struct Series {
    pub color: Hsla,
    pub points: Vec<f64>,
}

pub fn smooth(points: &[f64]) -> Vec<f64> {
    (0..points.len())
        .map(|i| {
            let from = i.saturating_sub(2);
            points[from..=i].iter().sum::<f64>() / (i - from + 1) as f64
        })
        .collect()
}

pub fn fit(line: &VecDeque<u64>, len: usize) -> Vec<f64> {
    let mut out = vec![0.0; len.saturating_sub(line.len())];
    out.extend(line.iter().skip(line.len().saturating_sub(len)).map(|v| *v as f64));
    out
}

pub fn rise(value: f64, top: f64) -> f32 {
    (value / top).clamp(0.0, 1.0).sqrt() as f32
}

pub fn ceiling(top: f64) -> f64 {
    round_up(top).max(100.0)
}

fn round_up(top: f64) -> f64 {
    let mut step = 1.0;
    while step * 10.0 < top {
        step *= 10.0;
    }
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * step).find(|v| *v >= top).unwrap_or(top)
}

pub fn counts(series: Vec<Series>, height: f32, p: &Palette) -> impl IntoElement {
    let p = *p;
    let top = round_up(series.iter().flat_map(|s| s.points.iter().copied()).fold(0.0, f64::max)).max(4.0);
    let label = |n: f64| div().text_size(px(11.)).line_height(px(14.)).text_color(p.soft).child(super::ports::grouped(n as u64));
    div()
        .flex()
        .gap(px(8.))
        .child(div().w(px(44.)).h(px(height)).flex().flex_col().justify_between().items_end().child(label(top)).child(label(top / 4.0)).child(label(0.0)))
        .child(canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, _, window, _| paint(&series, top, None, true, bounds, &p, window)).flex_1().h(px(height)))
}

pub fn live(series: Vec<Series>, hover: Option<f32>, still: bool, at: Rc<Cell<Bounds<Pixels>>>, p: &Palette) -> impl IntoElement {
    let p = *p;
    let top = ceiling(series.iter().flat_map(|s| s.points.iter().copied()).fold(0.0, f64::max));
    let label = |text: String| div().text_size(px(11.)).line_height(px(14.)).text_color(p.soft).child(text);
    div()
        .flex()
        .gap(px(8.))
        .child(
            div()
                .w(px(58.))
                .h(px(200.))
                .flex()
                .flex_col()
                .justify_between()
                .items_end()
                .child(label(format!("{}/s", bytes(top as i64))))
                .child(label(format!("{}/s", bytes((top / 4.0) as i64))))
                .child(label("0".into())),
        )
        .child(
            canvas(
                move |bounds, _, _| at.set(bounds),
                move |bounds: Bounds<Pixels>, _, window, _| paint(&series, top, hover, still, bounds, &p, window),
            )
            .flex_1()
            .h(px(200.)),
        )
}

pub fn pair(into: Vec<f64>, out: Vec<f64>, height: f32, still: bool, p: &Palette) -> impl IntoElement {
    let p = *p;
    let top = ceiling(into.iter().chain(out.iter()).copied().fold(0.0, f64::max));
    let series = vec![Series { color: in_color(&p), points: into }, Series { color: p.accent, points: out }];
    canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, _, window, _| paint(&series, top, None, still, bounds, &p, window)).w_full().h(px(height))
}

pub fn in_color(p: &Palette) -> Hsla {
    rgb(if p.dark { 0x3987e5 } else { 0x2a78d6 }).into()
}

fn paint(series: &[Series], top: f64, hover: Option<f32>, still: bool, bounds: Bounds<Pixels>, p: &Palette, window: &mut Window) {
    let (left, up) = (bounds.origin.x, bounds.origin.y);
    let wide = f32::from(bounds.size.width) - 14.0;
    let tall = f32::from(bounds.size.height) - 14.0;
    for i in 0..3 {
        let y = up + px(7.0 + tall * i as f32 / 2.0);
        window.paint_quad(fill(Bounds::new(point(left, y), size(px(wide), px(1.))), p.line.opacity(0.7)));
    }
    let place = |s: &Series, i: usize| -> Point<Pixels> {
        let x = if s.points.len() < 2 { wide } else { wide * i as f32 / (s.points.len() - 1) as f32 };
        point(left + px(x), up + px(7.0 + tall * (1.0 - rise(s.points[i], top))))
    };
    for s in series.iter().filter(|s| s.points.len() > 1) {
        let mut line = PathBuilder::stroke(px(2.));
        let all: Vec<Point<Pixels>> = (0..s.points.len()).map(|i| place(s, i)).collect();
        line.move_to(all[0]);
        for pair in all.windows(2) {
            let mid = point((pair[0].x + pair[1].x) / 2.0, (pair[0].y + pair[1].y) / 2.0);
            line.curve_to(mid, pair[0]);
        }
        line.line_to(all[all.len() - 1]);
        if let Ok(path) = line.build() {
            window.paint_path(path, s.color);
        }
    }
    let dot = |at: Point<Pixels>, r: f32, c: Hsla| fill(Bounds::new(point(at.x - px(r), at.y - px(r)), size(px(r * 2.), px(r * 2.))), c).corner_radii(px(r));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let phase = if still { 0.35 } else { (now % PULSE_MS) as f32 / PULSE_MS as f32 };
    for s in series.iter().filter(|s| s.points.last().is_some_and(|v| *v > 0.0)) {
        let end = place(s, s.points.len() - 1);
        window.paint_quad(dot(end, 4.0 + 10.0 * phase, s.color.opacity(0.5 * (1.0 - phase))));
        window.paint_quad(dot(end, 6.0, p.card));
        window.paint_quad(dot(end, 4.0, s.color));
    }
    if let Some(x) = hover {
        window.paint_quad(fill(Bounds::new(point(left + px(wide * x), up), size(px(1.), bounds.size.height)), p.soft.opacity(0.6)));
        for s in series.iter().filter(|s| s.points.len() > 1) {
            let i = (x * (s.points.len() - 1) as f32).round() as usize;
            let at = place(s, i);
            window.paint_quad(dot(at, 5.0, p.card));
            window.paint_quad(dot(at, 3.5, s.color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(list: &[(&str, u64)]) -> HashMap<String, VecDeque<u64>> {
        list.iter().map(|(id, v)| (id.to_string(), VecDeque::from(vec![*v]))).collect()
    }

    fn held(s: &Slots) -> Vec<&str> {
        s.iter().map(|(_, id)| id.as_str()).collect()
    }

    #[test]
    fn an_app_keeps_its_color_while_it_is_on_the_chart() {
        let mut s = Slots::default();
        s.update(&lines(&[("a", 50), ("b", 40)]));
        assert_eq!(held(&s), ["a", "b"]);
        s.update(&lines(&[("a", 1), ("b", 40), ("c", 90)]));
        assert_eq!(held(&s), ["a", "b", "c"]);
        s.update(&lines(&[("b", 40), ("c", 90)]));
        assert_eq!(s.iter().map(|(i, _)| i).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn only_a_clearly_bigger_app_takes_a_full_place() {
        let mut s = Slots::default();
        let five = [("a", 50), ("b", 40), ("c", 30), ("d", 20), ("e", 10)];
        s.update(&lines(&five));
        let mut six = five.to_vec();
        six.push(("f", 15));
        s.update(&lines(&six));
        assert!(!held(&s).contains(&"f"));
        six[5].1 = 25;
        s.update(&lines(&six));
        assert_eq!(held(&s), ["a", "b", "c", "d", "f"]);
    }

    #[test]
    fn scales_and_smooths_without_inventing_height() {
        assert_eq!([0.0, 90.0, 130.0, 4_100.0, 60_000.0].map(ceiling), [100.0, 100.0, 200.0, 5_000.0, 100_000.0]);
        assert_eq!([rise(0.0, 100.0), rise(25.0, 100.0), rise(100.0, 100.0)], [0.0, 0.5, 1.0]);
        assert_eq!(smooth(&[0.0, 30.0, 30.0, 30.0]), vec![0.0, 15.0, 20.0, 30.0]);
        assert_eq!(fit(&VecDeque::from(vec![1, 2, 3]), 5), vec![0.0, 0.0, 1.0, 2.0, 3.0]);
        assert_eq!(fit(&VecDeque::from(vec![1, 2, 3]), 2), vec![2.0, 3.0]);
    }
}
