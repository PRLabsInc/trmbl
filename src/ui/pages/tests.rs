use super::{clock_in, midnight, when_in};
use jiff::tz::{offset, TimeZone};
use jiff::Timestamp;

const NOW: i64 = 1_795_615_509;
const UTC_MIDNIGHT: i64 = 1_795_564_800;

fn now() -> Timestamp {
    Timestamp::from_second(NOW).unwrap()
}

fn new_york() -> TimeZone {
    TimeZone::fixed(offset(-5))
}

#[test]
fn clock_shows_seconds_for_today_and_the_date_otherwise() {
    assert_eq!(clock_in(NOW, now(), &TimeZone::UTC), "2:05:09 PM");
    assert_eq!(clock_in(UTC_MIDNIGHT, now(), &TimeZone::UTC), "12:00:00 AM");
    assert_eq!(clock_in(UTC_MIDNIGHT - 1800, now(), &TimeZone::UTC), "Nov 24 11:30 PM");
}

#[test]
fn when_reads_as_a_phrase() {
    assert_eq!(when_in(NOW, now(), &TimeZone::UTC), "today at 2:05 PM");
    assert_eq!(when_in(UTC_MIDNIGHT - 1800, now(), &TimeZone::UTC), "Nov 24, 11:30 PM");
}

#[test]
fn today_is_decided_in_the_viewers_time_zone() {
    assert_eq!(clock_in(NOW, now(), &new_york()), "9:05:09 AM");
    assert_eq!(clock_in(UTC_MIDNIGHT, now(), &new_york()), "Nov 24 7:00 PM");
    assert_eq!(when_in(UTC_MIDNIGHT, now(), &new_york()), "Nov 24, 7:00 PM");
}

#[test]
fn out_of_range_times_show_nothing() {
    assert_eq!(clock_in(i64::MAX, now(), &TimeZone::UTC), "");
    assert_eq!(when_in(i64::MIN, now(), &TimeZone::UTC), "");
}

#[test]
fn midnight_is_the_start_of_the_local_day() {
    assert_eq!(midnight(NOW, &TimeZone::UTC), UTC_MIDNIGHT);
    assert_eq!(midnight(UTC_MIDNIGHT, &TimeZone::UTC), UTC_MIDNIGHT);
    assert_eq!(midnight(NOW, &new_york()), UTC_MIDNIGHT + 5 * 3600);
    assert_eq!(midnight(UTC_MIDNIGHT, &new_york()), UTC_MIDNIGHT - 19 * 3600);
}

#[test]
fn midnight_survives_a_day_that_skips_it() {
    let Ok(tz) = TimeZone::get("America/Sao_Paulo") else { return };
    assert_eq!(midnight(1_541_332_800, &tz), 1_541_300_400);
}

#[test]
fn out_of_range_midnight_falls_back_a_day() {
    assert_eq!(midnight(i64::MAX, &TimeZone::UTC), i64::MAX - 86400);
}
