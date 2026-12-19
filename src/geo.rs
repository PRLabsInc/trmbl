use std::collections::HashMap;
use std::sync::OnceLock;

pub const COLS: usize = 144;
pub const ROWS: usize = 56;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dot {
    pub col: usize,
    pub row: usize,
    pub country: Option<&'static str>,
}

pub fn dots() -> &'static [Dot] {
    static DOTS: OnceLock<Vec<Dot>> = OnceLock::new();
    DOTS.get_or_init(|| read(include_str!("../data/world.txt")))
}

fn read(text: &str) -> Vec<Dot> {
    let mut out = vec![];
    for (row, line) in text.lines().take(ROWS).enumerate() {
        for (col, pair) in line.as_bytes().chunks(2).take(COLS).enumerate() {
            let code = std::str::from_utf8(pair).unwrap_or("..");
            if code != ".." && code.len() == 2 {
                out.push(Dot { col, row, country: crate::owners::country_name(code) });
            }
        }
    }
    out
}

pub fn at(col: usize, row: usize) -> Option<&'static str> {
    static INDEX: OnceLock<HashMap<(usize, usize), &'static str>> = OnceLock::new();
    let index = INDEX.get_or_init(|| dots().iter().filter_map(|d| Some(((d.col, d.row), d.country?))).collect());
    let mut best: Option<(usize, &'static str)> = None;
    for dr in -1i64..=1 {
        for dc in -1i64..=1 {
            let (c, r) = (col as i64 + dc, row as i64 + dr);
            if c < 0 || r < 0 {
                continue;
            }
            if let Some(name) = index.get(&(c as usize, r as usize)) {
                let d = (dc.abs() + dr.abs()) as usize;
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, name));
                }
            }
        }
    }
    best.map(|(_, n)| n)
}

pub fn project(lat: f32, lon: f32) -> (f32, f32) {
    ((lon + 180.0) / 360.0 * COLS as f32, (78.0 - lat) / 134.0 * ROWS as f32)
}

pub fn center(country: &str) -> Option<(f32, f32)> {
    static CENTERS: OnceLock<HashMap<&'static str, (f32, f32)>> = OnceLock::new();
    CENTERS
        .get_or_init(|| {
            let mut sums: HashMap<&'static str, (f32, f32, f32)> = HashMap::new();
            for d in dots() {
                if let Some(c) = d.country {
                    let e = sums.entry(c).or_default();
                    *e = (e.0 + d.col as f32, e.1 + d.row as f32, e.2 + 1.0);
                }
            }
            sums.into_iter()
                .filter_map(|(c, (x, y, n))| {
                    let (mx, my) = (x / n, y / n);
                    let near = dots().iter().filter(|d| d.country == Some(c)).min_by(|a, b| {
                        let da = (a.col as f32 - mx).powi(2) + (a.row as f32 - my).powi(2);
                        let db = (b.col as f32 - mx).powi(2) + (b.row as f32 - my).powi(2);
                        da.total_cmp(&db)
                    })?;
                    Some((c, (near.col as f32 + 0.5, near.row as f32 + 0.5)))
                })
                .collect()
        })
        .get(country)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_land_with_countries_in_the_right_places() {
        let all = dots();
        assert!(all.len() > 2000 && all.len() < 3500, "{}", all.len());
        let us = all.iter().filter(|d| d.country == Some("United States")).count();
        let de = all.iter().filter(|d| d.country == Some("Germany")).count();
        assert!(us > 100 && de >= 2, "{us} {de}");
        let col = ((-97.0 + 180.0) / 360.0 * COLS as f64) as usize;
        let row = ((78.0 - 33.0) / 134.0 * ROWS as f64) as usize;
        assert_eq!(at(col, row), Some("United States"));
        assert_eq!(at(30, 45), None);
        let (x, y) = project(33.0, -97.0);
        assert_eq!((x as usize, y as usize), (col, row));
        let (gx, gy) = center("Germany").unwrap();
        assert_eq!(at(gx as usize, gy as usize), Some("Germany"));
        assert_eq!(center("Nowhere"), None);
        assert_eq!(read("....USUS\n..DE\n"), vec![Dot { col: 2, row: 0, country: Some("United States") }, Dot { col: 3, row: 0, country: Some("United States") }, Dot { col: 1, row: 1, country: Some("Germany") }]);
    }
}
