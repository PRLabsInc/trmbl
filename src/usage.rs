use crate::store::Store;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub gb: i64,
    pub day: i8,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Month {
    pub used: i64,
    pub from: i64,
    pub resets: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Away {
    pub from: i64,
    pub to: i64,
    pub sent: i64,
    pub apps: Vec<(String, i64)>,
}

fn on_day(year: i16, month: i8, day: i8) -> Option<Date> {
    let first = Date::new(year, month, 1).ok()?;
    Date::new(year, month, day.min(first.days_in_month())).ok()
}

pub fn month_bounds(now: i64, day: i8, tz: &TimeZone) -> (i64, i64) {
    let day = day.clamp(1, 28);
    let Ok(t) = Timestamp::from_second(now) else { return (now - 30 * 86400, now) };
    let today = t.to_zoned_datetime(tz.clone()).date();
    let this = on_day(today.year(), today.month(), day).unwrap_or(today);
    let start = if today >= this { this } else { this.checked_sub(jiff::Span::new().months(1)).ok().and_then(|d| on_day(d.year(), d.month(), day)).unwrap_or(this) };
    let next = start.checked_add(jiff::Span::new().months(1)).ok().and_then(|d| on_day(d.year(), d.month(), day)).unwrap_or(start);
    let at = |d: Date| d.to_zoned_datetime(tz.clone()).map(|z| z.timestamp().as_second()).unwrap_or(now);
    (at(start), at(next))
}

pub fn plan(store: &Store) -> Plan {
    Plan { gb: store.note("plan_gb").unwrap_or(0), day: store.note("plan_day").unwrap_or(1) }
}

pub fn month(store: &Store, plan: &Plan, now: i64) -> Month {
    let (from, resets) = month_bounds(now, plan.day, &TimeZone::system());
    let (sent, received) = store.used_since(from / 3600).unwrap_or_default();
    Month { used: sent + received, from, resets }
}

pub fn last_away(store: &Store, now: i64) -> Option<Away> {
    let w = store.watched::<i64>("away").ok()?.into_iter().filter_map(|w| Some((w.key.parse::<i64>().ok()?, w.value))).max_by_key(|(from, _)| *from)?;
    let (from, to) = w;
    if now - to > 12 * 3600 {
        return None;
    }
    let mut by: HashMap<String, i64> = HashMap::new();
    for (minute, app, sent) in store.pulses_since(from / 60).ok()? {
        if minute * 60 < to {
            *by.entry(app).or_default() += sent;
        }
    }
    let mut apps: Vec<(String, i64)> = by.into_iter().filter(|(_, s)| *s > 0).collect();
    apps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Some(Away { from, to, sent: apps.iter().map(|a| a.1).sum(), apps })
}

pub fn export(store: &Store, names: &HashMap<String, String>, to: &Path) -> anyhow::Result<usize> {
    let rows = store.traffic_since(0)?;
    let mut w = csv::Writer::from_path(to)?;
    w.write_record(["hour", "app", "process", "company", "server", "address", "port", "protocol", "kind", "encryption", "local network", "sent bytes", "received bytes", "connections"])?;
    let tz = TimeZone::system();
    let mut n = 0;
    for (b, a) in &rows {
        let hour = Timestamp::from_second(b.hour * 3600).map(|t| t.to_zoned_datetime(tz.clone()).strftime("%Y-%m-%d %H:00").to_string()).unwrap_or_default();
        let app = names.get(&b.app).cloned().unwrap_or_else(|| b.app.clone());
        w.write_record([
            hour,
            app,
            b.process.clone(),
            b.company.clone(),
            b.server().to_string(),
            b.address.clone(),
            b.port.to_string(),
            if b.udp { "UDP".into() } else { "TCP".into() },
            b.kind.label().to_string(),
            b.wire.label().to_string(),
            if b.lan { "yes".into() } else { "no".into() },
            a.sent.to_string(),
            a.received.to_string(),
            a.connections.to_string(),
        ])?;
        n += 1;
    }
    w.flush()?;
    Ok(n)
}

pub fn export_path(now: i64) -> PathBuf {
    let day = Timestamp::from_second(now).map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%Y-%m-%d").to_string()).unwrap_or_default();
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default().join(format!("trmbl traffic {day}.csv"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        s.parse::<jiff::ZonedDateTime>().unwrap().timestamp().as_second()
    }

    #[test]
    fn a_plan_month_runs_from_its_start_day_and_handles_short_months() {
        let tz = TimeZone::get("America/New_York").unwrap();
        let (from, to) = month_bounds(at("2026-12-07T10:00[America/New_York]"), 15, &tz);
        assert_eq!((from, to), (at("2026-11-15T00:00[America/New_York]"), at("2026-12-15T00:00[America/New_York]")));
        let (from, to) = month_bounds(at("2026-12-20T10:00[America/New_York]"), 15, &tz);
        assert_eq!((from, to), (at("2026-12-15T00:00[America/New_York]"), at("2027-01-15T00:00[America/New_York]")));
        let (from, _) = month_bounds(at("2027-02-10T10:00[America/New_York]"), 1, &tz);
        assert_eq!(from, at("2027-02-01T00:00[America/New_York]"));
    }

    #[test]
    fn away_sums_what_left_while_nobody_was_there() {
        let store = crate::store::tests::temp();
        let now = 1_800_000_000;
        assert!(last_away(&store, now).is_none());
        let mut pulses = HashMap::new();
        pulses.insert(((now - 3000) / 60, "a".to_string()), 500i64);
        pulses.insert(((now - 2000) / 60, "b".to_string()), 900i64);
        pulses.insert(((now - 100) / 60, "a".to_string()), 7i64);
        let mut store = store;
        store.add_traffic(&HashMap::new(), &pulses, &[]).unwrap();
        store.watch("away", &(now - 3600).to_string(), &(now - 1000), now - 1000).unwrap();
        let away = last_away(&store, now).unwrap();
        assert_eq!((away.sent, away.apps), (1400, vec![("b".to_string(), 900), ("a".to_string(), 500)]));
        assert!(last_away(&store, now + 13 * 3600).is_none());
    }

    #[test]
    fn export_writes_a_quoted_spreadsheet() {
        let store = crate::store::tests::temp();
        let to = std::env::temp_dir().join(format!("trmbl-export-{}.csv", rand::random::<u64>()));
        let names = HashMap::new();
        assert_eq!(export(&store, &names, &to).unwrap(), 0);
        let text = std::fs::read_to_string(&to).unwrap();
        assert!(text.starts_with("hour,app,process,company,server,"));
        std::fs::remove_file(to).unwrap();
    }
}
