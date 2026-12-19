use super::parts::{bytes, card, small};
use super::theme::Palette;
use super::Shell;
use crate::geo::{dots, COLS, ROWS};
use gpui::prelude::*;
use gpui::{canvas, div, fill, point, px, size, Bounds, Context, Div, FontWeight, Pixels, Point};
use std::collections::HashMap;

pub fn sent_by_country(servers: &[crate::risk::Server]) -> Vec<(&'static str, i64)> {
    let mut by: HashMap<&'static str, i64> = HashMap::new();
    for s in servers {
        if let Some(c) = s.country {
            *by.entry(c).or_default() += s.senders.values().sum::<i64>().max(0);
        }
    }
    let mut out: Vec<(&'static str, i64)> = by.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    out
}

fn grid(bounds: Bounds<Pixels>) -> (Point<Pixels>, f32) {
    let cell = (f32::from(bounds.size.width) / COLS as f32).min(f32::from(bounds.size.height) / ROWS as f32);
    let left = (f32::from(bounds.size.width) - cell * COLS as f32) / 2.0;
    let top = (f32::from(bounds.size.height) - cell * ROWS as f32) / 2.0;
    (point(bounds.origin.x + px(left), bounds.origin.y + px(top)), cell)
}

pub fn cell_at(bounds: Bounds<Pixels>, at: Point<Pixels>) -> Option<(usize, usize)> {
    let (origin, cell) = grid(bounds);
    let x = f32::from(at.x - origin.x) / cell;
    let y = f32::from(at.y - origin.y) / cell;
    ((0.0..COLS as f32).contains(&x) && (0.0..ROWS as f32).contains(&y)).then(|| (x as usize, y as usize))
}

pub const HOLD: f32 = 2.2;
pub const FADE: f32 = 3.0;
pub const PERIOD: f32 = 2.6;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn warmth(since_first: f32, since_last: f32) -> f32 {
    ease(since_first / 0.8) * (1.0 - ease((since_last - HOLD) / FADE))
}

pub fn ring(phase: f32) -> (f32, f32) {
    let phase = phase.rem_euclid(1.0);
    (1.6 + 5.4 * phase, 0.5 * (1.0 - phase).powf(1.6))
}

pub fn glow(share: f64) -> f32 {
    (0.18 + 0.22 * share.clamp(0.0, 1.0).sqrt()) as f32
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub country: Option<&'static str>,
    pub city: Option<String>,
}

impl Spot {
    pub fn key(&self) -> String {
        format!("{}:{}", (self.x * 2.0).round(), (self.y * 2.0).round())
    }

    pub fn label(&self) -> String {
        match (self.city.as_deref(), self.country) {
            (Some(c), Some(k)) if c != k => format!("{} {c}, {k}", crate::owners::flag(k)),
            (_, Some(k)) => format!("{} {k}", crate::owners::flag(k)),
            (Some(c), None) => c.to_string(),
            (None, None) => String::new(),
        }
    }
}

fn spot_from(place: Option<crate::cities::Place>, country: Option<&'static str>) -> Option<Spot> {
    match place {
        Some(p) => {
            let (x, y) = crate::geo::project(p.lat, p.lon);
            Some(Spot { x, y, country: p.country.or(country), city: (!p.city.is_empty()).then_some(p.city) })
        }
        None => {
            let c = country?;
            let (x, y) = crate::geo::center(c)?;
            Some(Spot { x, y, country: Some(c), city: None })
        }
    }
}

pub fn spot_of(s: &crate::risk::Server) -> Option<Spot> {
    #[cfg(debug_assertions)]
    if crate::demo::on() {
        if let Some((lat, lon, city)) = s.country.and_then(|c| crate::demo::city(c, &s.name)) {
            let (x, y) = crate::geo::project(lat, lon);
            return Some(Spot { x, y, country: s.country, city: Some(city.into()) });
        }
    }
    let place = s.addresses.iter().filter_map(|a| a.parse::<std::net::IpAddr>().ok()).find_map(crate::cities::find);
    spot_from(place, s.country)
}

fn spot_named(name: &str, servers: &[crate::risk::Server]) -> Option<Spot> {
    match servers.iter().find(|s| s.name == name) {
        Some(s) => spot_of(s),
        None => {
            let ip: std::net::IpAddr = name.parse().ok()?;
            spot_from(crate::cities::find(ip), crate::owners::block_country(ip))
        }
    }
}

#[derive(Debug, Clone)]
pub struct Group {
    pub spot: Spot,
    pub sent: i64,
    pub servers: usize,
}

pub fn groups(servers: &[crate::risk::Server]) -> Vec<Group> {
    let mut by: HashMap<String, Group> = HashMap::new();
    for s in servers {
        if let Some(spot) = spot_of(s) {
            let g = by.entry(spot.key()).or_insert(Group { spot, sent: 0, servers: 0 });
            g.sent += s.senders.values().sum::<i64>().max(0);
            g.servers += 1;
        }
    }
    let mut out: Vec<Group> = by.into_values().collect();
    out.sort_by(|a, b| b.sent.cmp(&a.sent).then(a.spot.key().cmp(&b.spot.key())));
    out
}

fn clock() -> f32 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_secs_f32()
}

pub fn nearest(list: &[Group], x: f32, y: f32) -> Option<String> {
    list.iter()
        .map(|g| (g, (g.spot.x - x).powi(2) + (g.spot.y - y).powi(2)))
        .filter(|(_, d)| *d <= 1.6 * 1.6)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g.spot.key())
}

pub fn point_at(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let (origin, cell) = grid(bounds);
    (f32::from(at.x - origin.x) / cell, f32::from(at.y - origin.y) / cell)
}

impl Shell {
    pub fn note_hits(&mut self) {
        let now = std::time::Instant::now();
        let reached: Vec<String> = self.live.going.iter().filter(|g| g.rate > 0).map(|g| g.server.clone()).collect();
        for name in reached {
            self.hits.entry(name).and_modify(|e| e.1 = now).or_insert((now, now));
        }
        self.hits.retain(|_, (_, last)| last.elapsed().as_secs_f32() < HOLD + FADE);
    }

    pub fn glowing(&self) -> bool {
        !self.hits.is_empty()
    }

    pub fn world_card(&self, servers: &[crate::risk::Server], cx: &mut Context<Self>) -> Option<Div> {
        let p: Palette = self.p;
        let sent = sent_by_country(servers);
        let places = groups(servers);
        let mut live: HashMap<String, (Spot, f32)> = HashMap::new();
        for (name, (first, last)) in &self.hits {
            let w = warmth(first.elapsed().as_secs_f32(), last.elapsed().as_secs_f32());
            if let Some(spot) = spot_named(name, &self.data.servers).filter(|_| w > 0.0) {
                let e = live.entry(spot.key()).or_insert((spot, 0.0));
                e.1 = e.1.max(w);
            }
        }
        if sent.is_empty() && places.is_empty() && live.is_empty() {
            return None;
        }
        let top_country = sent.iter().map(|x| x.1).max().unwrap_or(0);
        let top_place = places.iter().map(|g| g.sent).max().unwrap_or(0);
        let total: i64 = sent.iter().map(|x| x.1).sum();
        let tint: HashMap<&'static str, f64> = sent.iter().map(|(c, n)| (*c, if top_country > 0 { *n as f64 / top_country as f64 } else { 1.0 })).collect();
        let chosen = self.country;
        let hover = self.map_hover;
        let city = self.map_city.clone();
        let at = self.map_at.clone();
        let place = self.map_at.clone();
        let still = self.still;
        let mut now: Vec<&'static str> = live.values().filter(|(_, w)| *w > 0.5).filter_map(|(s, _)| s.country).collect();
        now.sort();
        now.dedup();
        let live_line = match now.as_slice() {
            [] => None,
            [c] => Some(format!("Sending to {} {c} now", crate::owners::flag(c))),
            [c, rest @ ..] => Some(format!("Sending to {} {c} and {} now", crate::owners::flag(c), super::parts::count(rest.len(), "other country", "other countries"))),
        };
        let over_city = city.as_ref().and_then(|k| places.iter().find(|g| &g.spot.key() == k));
        let line = match (over_city, hover.or(chosen), sent.first()) {
            (Some(g), _, _) => format!("{}: {} sent to {}", g.spot.label(), bytes(g.sent), super::parts::count(g.servers, "server", "servers")),
            (None, None, _) if live_line.is_some() => live_line.clone().unwrap_or_default(),
            (None, Some(c), _) => match sent.iter().find(|x| x.0 == c) {
                Some((_, n)) => format!("{} {c}: {} sent, {:.0}% of all", crate::owners::flag(c), bytes(*n), *n as f64 * 100.0 / total.max(1) as f64),
                None => format!("{} {c}: nothing sent here", crate::owners::flag(c)),
            },
            (None, None, Some((c, n))) if total > 0 => format!("The most went to {} {c}: {} of {}", crate::owners::flag(c), bytes(*n), bytes(total)),
            _ => format!("{} countries", sent.len()),
        };
        let countries = sent.len();
        let cities = places.iter().filter(|g| g.spot.city.is_some()).count();
        let counted = if cities > 0 {
            format!("{}, {}", super::parts::count(cities, "city", "cities"), super::parts::count(countries, "country", "countries"))
        } else {
            super::parts::count(countries, "country", "countries")
        };
        let beacons: Vec<(Spot, f32)> = live.into_values().collect();
        Some(
            card(&p)
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().font_weight(FontWeight::MEDIUM).child(line))
                        .child(div().flex_1())
                        .child(small(counted, &p)),
                )
                .child(
                    div()
                        .id("world")
                        .cursor_pointer()
                        .child(
                            canvas(
                                move |bounds, _, _| at.set(bounds),
                                move |bounds: Bounds<Pixels>, _, window, _| {
                                    let (origin, cell) = grid(bounds);
                                    let r = (cell * 0.36).max(1.0);
                                    let spot = |x: f32, y: f32| point(origin.x + px(x * cell), origin.y + px(y * cell));
                                    let round = |c: Point<Pixels>, rad: f32, color: gpui::Hsla| fill(Bounds::new(point(c.x - px(rad), c.y - px(rad)), size(px(rad * 2.), px(rad * 2.))), color).corner_radii(px(rad));
                                    let outline = |c: Point<Pixels>, rad: f32, color: gpui::Hsla| round(c, rad, gpui::transparent_black()).border_widths(px(1.25)).border_color(color);
                                    for d in dots() {
                                        let share = d.country.and_then(|c| tint.get(c).copied());
                                        let picked = d.country.is_some() && (d.country == chosen || d.country == hover);
                                        let color = match (share, chosen) {
                                            (Some(_), _) if picked => p.accent.opacity(0.5),
                                            (Some(_), Some(_)) => p.accent.opacity(0.12),
                                            (Some(s), None) => p.accent.opacity(glow(s)),
                                            (None, _) if picked => p.soft.opacity(0.6),
                                            (None, _) => p.line,
                                        };
                                        window.paint_quad(round(spot(d.col as f32 + 0.5, d.row as f32 + 0.5), r, color));
                                    }
                                    let t = clock();
                                    for (b, w) in &beacons {
                                        let c = spot(b.x, b.y);
                                        window.paint_quad(round(c, r * 2.6, p.accent.opacity(0.14 * w)));
                                        if !still {
                                            for k in 0..2 {
                                                let (grow, alpha) = ring(t / PERIOD + k as f32 * 0.5);
                                                window.paint_quad(outline(c, r * grow, p.accent.opacity(alpha * w)));
                                            }
                                        }
                                    }
                                    for g in places.iter().rev() {
                                        let share = if top_place > 0 { g.sent as f64 / top_place as f64 } else { 1.0 };
                                        let rad = r * (0.8 + 0.9 * share.sqrt() as f32);
                                        let c = spot(g.spot.x, g.spot.y);
                                        let faded = chosen.is_some() && g.spot.country != chosen;
                                        window.paint_quad(round(c, rad + 1.0, p.card));
                                        window.paint_quad(round(c, rad, if faded { p.accent.opacity(0.35) } else { p.accent }));
                                        if city.as_ref() == Some(&g.spot.key()) {
                                            window.paint_quad(outline(c, rad + 2.5, p.text.opacity(0.7)));
                                        }
                                    }
                                },
                            )
                            .w_full()
                            .h(px(300.)),
                        )
                        .on_mouse_move(cx.listener({
                            let place = place.clone();
                            move |s, e: &gpui::MouseMoveEvent, _, cx| {
                                let over = cell_at(place.get(), e.position).and_then(|(c, r)| crate::geo::at(c, r));
                                let (x, y) = point_at(place.get(), e.position);
                                let near = nearest(&groups(&s.data.servers), x, y);
                                if over != s.map_hover || near != s.map_city {
                                    s.map_hover = over;
                                    s.map_city = near;
                                    cx.notify();
                                }
                            }
                        }))
                        .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                            if !inside && (s.map_hover.is_some() || s.map_city.is_some()) {
                                s.map_hover = None;
                                s.map_city = None;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                            let (x, y) = point_at(place.get(), e.position());
                            let list = groups(&s.data.servers);
                            let on_city = nearest(&list, x, y).and_then(|k| list.into_iter().find(|g| g.spot.key() == k)).and_then(|g| g.spot.country);
                            let picked = on_city.or_else(|| cell_at(place.get(), e.position()).and_then(|(c, r)| crate::geo::at(c, r)));
                            s.country = match picked {
                                Some(c) if s.country == Some(c) => None,
                                Some(c) if s.data.servers.iter().any(|x| x.country == Some(c)) => Some(c),
                                _ => None,
                            };
                            cx.notify();
                        })),
                )
                .child(small("Each dot is a city, bigger where more was sent. A soft ring pulses where something is being sent right now. Places are approximate: they show where an address is registered or announced, so the machine can be somewhere else. Click a country to see only its servers.", &p)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_land_on_the_cell_under_the_pointer() {
        let b = Bounds::new(point(px(0.), px(0.)), size(px(COLS as f32 * 4.0 + 20.0), px(ROWS as f32 * 4.0)));
        assert_eq!(cell_at(b, point(px(10.0 + 2.0), px(2.0))), Some((0, 0)));
        assert_eq!(cell_at(b, point(px(10.0 + 4.0 * 5.0 + 1.0), px(4.0 * 3.0 + 1.0))), Some((5, 3)));
        assert_eq!(cell_at(b, point(px(5.0), px(2.0))), None);
        assert_eq!(point_at(b, point(px(10.0 + 6.0), px(10.0))), (1.5, 2.5));
        assert!(glow(1.0) > glow(0.1) && glow(0.0) > 0.0);
    }

    #[test]
    fn beacons_ease_in_hold_and_ease_out_without_a_flash() {
        assert_eq!(warmth(0.0, 0.0), 0.0);
        assert!(warmth(0.4, 0.0) > 0.0 && warmth(0.4, 0.0) < 1.0);
        assert_eq!(warmth(5.0, 1.0), 1.0);
        assert!(warmth(9.0, HOLD + 1.0) < 1.0 && warmth(9.0, HOLD + 1.0) > warmth(9.0, HOLD + 2.0));
        assert_eq!(warmth(9.0, HOLD + FADE), 0.0);
        let (small_ring, strong) = ring(0.0);
        let (big_ring, faint) = ring(0.9);
        assert!(big_ring > small_ring && faint < strong && strong <= 0.5);
        assert_eq!(ring(1.25), ring(0.25));
    }

    #[test]
    fn spots_fall_back_to_the_country_and_pick_the_nearest_city() {
        let place = crate::cities::Place { lat: 50.1, lon: 8.7, country: Some("Germany"), city: "Frankfurt".into() };
        let s = spot_from(Some(place), None).unwrap();
        assert_eq!(s.city.as_deref(), Some("Frankfurt"));
        assert_eq!(crate::geo::at(s.x as usize, s.y as usize), Some("Germany"));
        assert!(s.label().ends_with("Frankfurt, Germany"));
        let whole = spot_from(None, Some("Germany")).unwrap();
        assert_eq!((whole.city.clone(), whole.label().ends_with("Germany")), (None, true));
        assert_eq!(spot_from(None, None), None);
        let list = vec![Group { spot: s.clone(), sent: 5, servers: 1 }, Group { spot: whole.clone(), sent: 1, servers: 2 }];
        assert_eq!(nearest(&list, s.x + 0.5, s.y), Some(s.key()));
        assert_eq!(nearest(&list, s.x + 20.0, s.y), None);
    }
}
