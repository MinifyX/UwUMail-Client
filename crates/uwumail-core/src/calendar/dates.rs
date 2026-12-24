//! Date math for the calendar, ported from the desktop app's `lib/calendarDates.ts`.
//!
//! The calendar works in wall times: `YYYY-MM-DDTHH:mm:ss` as a clock on the wall in one time
//! zone shows it, and dates `YYYY-MM-DD`. Arithmetic on them runs on timestamps as if the wall
//! time were UTC, where every day has 24 hours, so adding a day never trips over a daylight saving
//! change. Only the conversion between an instant and a zone's wall time asks the zone database
//! (`chrono-tz`).
//!
//! Like the app, the reading is lenient: a day or month past its end rolls over into the next
//! (`2026-02-30` is March 2nd). A text that isn't a wall time at all has no timestamp
//! ([`wall_ms`] is `None`); the functions that build a new wall time from one give it back
//! unchanged, the ones that count give 0.

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, Timelike, Utc};
use chrono_tz::Tz;

/// `YYYY-MM-DDTHH:mm:ss`
pub type WallTime = String;
/// `YYYY-MM-DD`
pub type DateKey = String;

pub const MINUTES_PER_DAY: i64 = 24 * 60;
const MINUTE: i64 = 60_000;
const DAY: i64 = MINUTES_PER_DAY * MINUTE;

/// Days from 1970-01-01 to the first of a month; `month0` may be any number of months.
fn month_start(year: i64, month0: i64) -> Option<i64> {
    let year = year + month0.div_euclid(12);
    let month = month0.rem_euclid(12) as u32 + 1;
    let date = NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, 1)?;
    Some(date.signed_duration_since(NaiveDate::from_ymd_opt(1970, 1, 1)?).num_days())
}

/// `len` ASCII digits at `at`, as a number.
fn digits(bytes: &[u8], at: usize, len: usize) -> Option<i64> {
    let part = bytes.get(at..at + len)?;
    part.iter().all(u8::is_ascii_digit).then(|| part.iter().fold(0, |sum, b| sum * 10 + i64::from(b - b'0')))
}

/// The wall time as if it were UTC, in milliseconds: a number to calculate with, not a real
/// instant. Reads `YYYY-MM-DD` with an optional `THH:mm` and `:ss` at the start of the text;
/// whatever follows is ignored.
pub fn wall_ms(wall: &str) -> Option<i64> {
    let b = wall.as_bytes();
    let (year, month, day) = (digits(b, 0, 4)?, digits(b, 5, 2)?, digits(b, 8, 2)?);
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (mut hour, mut minute, mut second) = (0, 0, 0);
    if b.get(10) == Some(&b'T')
        && let (Some(h), Some(b':'), Some(m)) = (digits(b, 11, 2), b.get(13), digits(b, 14, 2))
    {
        hour = h;
        minute = m;
        if b.get(16) == Some(&b':') {
            second = digits(b, 17, 2).unwrap_or(0);
        }
    }
    let days = month_start(year, month - 1)? + day - 1;
    Some(days * DAY + ((hour * 60 + minute) * 60 + second) * 1000)
}

/// The wall time for a number from [`wall_ms`].
pub fn from_wall_ms(ms: i64) -> WallTime {
    match DateTime::<Utc>::from_timestamp_millis(ms) {
        Some(time) => format_wall(time.naive_utc()),
        None => String::new(),
    }
}

/// A chrono date and time as a wall time.
pub fn format_wall(time: NaiveDateTime) -> WallTime {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        time.year(),
        time.month(),
        time.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

/// A chrono date as a date key.
pub fn format_date(date: NaiveDate) -> DateKey {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// A wall time as chrono's; `None` when it isn't one.
pub fn parse_wall(wall: &str) -> Option<NaiveDateTime> {
    DateTime::<Utc>::from_timestamp_millis(wall_ms(wall)?).map(|time| time.naive_utc())
}

/// Exactly `YYYY-MM-DDTHH:mm:ss`.
pub fn is_wall_time(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 19
        && b.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b':',
            _ => byte.is_ascii_digit(),
        })
        && wall_ms(value).is_some()
}

/// The first `len` characters.
fn head(text: &str, len: usize) -> &str {
    text.char_indices().nth(len).map_or(text, |(at, _)| &text[..at])
}

/// The characters from `from` up to `to`.
fn chars(text: &str, from: usize, to: usize) -> String {
    text.chars().skip(from).take(to.saturating_sub(from)).collect()
}

pub fn date_of(wall: &str) -> DateKey {
    head(wall, 10).to_string()
}

pub fn at_midnight(date: &str) -> WallTime {
    format!("{date}T00:00:00")
}

/// `HH:mm` of a wall time.
pub fn clock_of(wall: &str) -> String {
    chars(wall, 11, 16)
}

/// A date and `HH:mm` put together.
pub fn with_clock(date: &str, clock: &str) -> WallTime {
    format!("{date}T{}:00", head(clock, 5))
}

fn shifted(wall: &str, ms: i64) -> Option<WallTime> {
    wall_ms(wall).map(|start| from_wall_ms(start + ms))
}

pub fn add_minutes(wall: &str, minutes: i64) -> WallTime {
    shifted(wall, minutes * MINUTE).unwrap_or_else(|| wall.to_string())
}

pub fn add_days(date: &str, days: i64) -> DateKey {
    shifted(date, days * DAY).map(|wall| date_of(&wall)).unwrap_or_else(|| date.to_string())
}

fn diff(a: &str, b: &str, unit: i64) -> i64 {
    match (wall_ms(a), wall_ms(b)) {
        // Math.round: halves go up.
        (Some(a), Some(b)) => ((b - a) as f64 / unit as f64 + 0.5).floor() as i64,
        _ => 0,
    }
}

/// Minutes from `a` to `b`.
pub fn diff_minutes(a: &str, b: &str) -> i64 {
    diff(a, b, MINUTE)
}

/// Days from `a` to `b`.
pub fn diff_days(a: &str, b: &str) -> i64 {
    diff(a, b, DAY)
}

pub fn minutes_of_day(wall: &str) -> i64 {
    diff(&date_of(wall), wall, MINUTE)
}

pub fn at_minutes(date: &str, minutes: i64) -> WallTime {
    shifted(date, minutes * MINUTE).unwrap_or_else(|| date.to_string())
}

/// 0 is Sunday, like `Date.getDay`. 0 as well for something that isn't a date.
pub fn weekday(date: &str) -> u32 {
    parse_wall(date).map_or(0, |time| time.weekday().num_days_from_sunday())
}

/// The first day of the week `date` lies in; `week_start` 0 is Sunday, 1 Monday.
pub fn start_of_week(date: &str, week_start: u32) -> DateKey {
    add_days(date, -i64::from((weekday(date) + 7 - week_start % 7) % 7))
}

pub fn start_of_month(date: &str) -> DateKey {
    format!("{}-01", head(date, 7))
}

/// Days in a month, 1-based (`month` 13 is next January, 0 last December).
pub fn days_in_month(year: i64, month: i64) -> i64 {
    match (month_start(year, month - 1), month_start(year, month)) {
        (Some(first), Some(next)) => next - first,
        _ => 0,
    }
}

fn number(text: &str) -> i64 {
    text.parse().unwrap_or(0)
}

/// The same day `months` later, or the month's last day where that day doesn't exist.
pub fn add_months(date: &str, months: i64) -> DateKey {
    let year = number(&chars(date, 0, 4));
    let month = number(&chars(date, 5, 7)) - 1 + months;
    let target_year = year + month.div_euclid(12);
    let target_month = month.rem_euclid(12);
    let day = number(&chars(date, 8, 10)).min(days_in_month(target_year, target_month + 1));
    format!("{target_year:04}-{:02}-{day:02}", target_month + 1)
}

/// The weeks a month view shows: whole weeks from the one holding the 1st to the one holding
/// the last day.
pub fn month_weeks(date: &str, week_start: u32) -> Vec<Vec<DateKey>> {
    let first = start_of_month(date);
    let last = add_days(&add_months(&first, 1), -1);
    let mut weeks = Vec::new();
    let mut day = start_of_week(&first, week_start);
    while day <= last && weeks.len() < 7 {
        weeks.push((0..7).map(|index| add_days(&day, index)).collect());
        day = add_days(&day, 7);
    }
    weeks
}

/// The day of a wall time, such as the device's clock now (`chrono::Local::now().naive_local()`).
pub fn today_key(now: NaiveDateTime) -> DateKey {
    format_date(now.date())
}

/// What a clock in `zone` (IANA) shows at the instant `utc_ms`; `None` for an unknown zone.
pub fn zoned_wall(utc_ms: i64, zone: &str) -> Option<WallTime> {
    let zone: Tz = zone.parse().ok()?;
    let instant = DateTime::<Utc>::from_timestamp_millis(utc_ms)?;
    Some(format_wall(instant.with_timezone(&zone).naive_local()))
}

/// An instant written as RFC 3339 (`2026-07-01T10:00:00Z`), in milliseconds.
pub fn parse_instant(text: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(text).ok().map(|time| time.timestamp_millis())
}

/// The instant a clock in `zone` shows `wall`, in milliseconds. A time skipped by a daylight
/// saving change counts as the same time after the gap (02:30 becomes 03:30); of a time that
/// happens twice, one of them.
pub fn zoned_to_utc(wall: &str, zone: &str) -> Option<i64> {
    let guess = wall_ms(wall)?;
    let offset_at = |instant: i64| Some(wall_ms(&zoned_wall(instant, zone)?)? - instant);
    let first = offset_at(guess)?;
    let second = offset_at(guess - first)?;
    Some(guess - if second == first { first } else { second })
}

/// The same instant, as a clock in another zone shows it.
pub fn convert_wall(wall: &str, from: &str, to: &str) -> Option<WallTime> {
    if from == to {
        return Some(wall.to_string());
    }
    zoned_wall(zoned_to_utc(wall, from)?, to)
}

/// A JSCalendar / ISO 8601 duration: whole days (nominal) and seconds (exact).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duration {
    pub days: u64,
    pub seconds: u64,
}

/// Reads `P1W`, `P1DT2H`, `PT1H30M`, `PT0.5S` …; `None` for anything else.
pub fn parse_duration(text: Option<&str>) -> Option<Duration> {
    let text = text?;
    let rest = text.strip_prefix('P')?;
    if rest.is_empty() || text.ends_with('T') {
        return None;
    }
    let (date, time) = match rest.split_once('T') {
        Some((date, time)) => (date, Some(time)),
        None => (rest, None),
    };
    /// Number-and-letter pairs in the order `units` lists them, each at most once.
    fn fields(part: &str, units: &[char], fraction_on: Option<char>) -> Option<Vec<(char, f64)>> {
        let mut out = Vec::new();
        let mut rest = part;
        let mut next_unit = 0;
        while !rest.is_empty() {
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.')?;
            let (value, tail) = rest.split_at(end);
            let unit = tail.chars().next()?;
            let position = units[next_unit..].iter().position(|u| *u == unit)? + next_unit;
            let (whole, fraction) = value.split_once('.').map_or((value, None), |(w, f)| (w, Some(f)));
            let fraction_ok = match fraction {
                None => true,
                Some(f) => fraction_on == Some(unit) && !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()),
            };
            if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !fraction_ok {
                return None;
            }
            out.push((unit, value.parse().ok()?));
            next_unit = position + 1;
            rest = &tail[unit.len_utf8()..];
        }
        Some(out)
    }
    let mut duration = Duration { days: 0, seconds: 0 };
    for (unit, value) in fields(date, &['W', 'D'], None)? {
        duration.days += value as u64 * if unit == 'W' { 7 } else { 1 };
    }
    if let Some(time) = time {
        for (unit, value) in fields(time, &['H', 'M', 'S'], Some('S'))? {
            duration.seconds += match unit {
                'H' => value as u64 * 3600,
                'M' => value as u64 * 60,
                _ => (value + 0.5).floor() as u64,
            };
        }
    }
    Some(duration)
}

/// Writes a duration back, `PT0S` for none.
pub fn format_duration(duration: Duration) -> String {
    let Duration { days, seconds } = duration;
    let (hours, minutes, rest) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    let mut time = String::new();
    for (value, unit) in [(hours, 'H'), (minutes, 'M'), (rest, 'S')] {
        if value != 0 {
            time.push_str(&format!("{value}{unit}"));
        }
    }
    if days == 0 && time.is_empty() {
        return "PT0S".into();
    }
    let days = if days != 0 { format!("{days}D") } else { String::new() };
    let time = if time.is_empty() { time } else { format!("T{time}") };
    format!("P{days}{time}")
}

/// Regions whose weeks start on Sunday (0), Saturday (6) or Friday (5), after CLDR's
/// `weekData`; every other region starts on Monday.
const SUNDAY_REGIONS: &[&str] = &[
    "AG", "AS", "BD", "BR", "BS", "BT", "BW", "BZ", "CA", "CN", "CO", "DM", "DO", "ET", "GT", "GU", "HK", "HN", "ID",
    "IL", "IN", "JM", "JP", "KE", "KH", "KR", "LA", "MH", "MM", "MO", "MT", "MX", "MZ", "NI", "NP", "PA", "PE", "PH",
    "PK", "PR", "PT", "PY", "SA", "SG", "SV", "TH", "TT", "TW", "UM", "US", "VE", "VI", "WS", "YE", "ZA", "ZW",
];
const SATURDAY_REGIONS: &[&str] =
    &["AE", "AF", "BH", "DJ", "DZ", "EG", "IQ", "IR", "JO", "KW", "LY", "OM", "QA", "SD", "SY"];
/// The region a language without one most likely means, where that region doesn't start on Monday.
const LIKELY_REGIONS: &[(&str, &str)] = &[
    ("en", "US"),
    ("ja", "JP"),
    ("zh", "CN"),
    ("ko", "KR"),
    ("pt", "BR"),
    ("he", "IL"),
    ("hi", "IN"),
    ("th", "TH"),
    ("ar", "EG"),
    ("fa", "IR"),
    ("id", "ID"),
    ("bn", "BD"),
];

/// The first day of the week for a language tag: Monday for German, otherwise what the region
/// (written or most likely) says after CLDR (Sunday for US English), Monday when unknown.
///
/// The app asks the browser's `Intl.Locale` week info; this is the same answer from a small table.
pub fn week_start_for(language: &str) -> u32 {
    let lower = language.to_ascii_lowercase();
    if lower.starts_with("de") {
        return 1;
    }
    let mut parts = language.split(['-', '_']);
    let base = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts
        .find(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
        .or_else(|| LIKELY_REGIONS.iter().find(|(lang, _)| *lang == base).map(|(_, region)| region.to_string()));
    match region.as_deref() {
        Some(region) if SUNDAY_REGIONS.contains(&region) => 0,
        Some(region) if SATURDAY_REGIONS.contains(&region) => 6,
        Some("MV") => 5,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_days_across_month_year_and_leap_day_borders() {
        assert_eq!(add_days("2026-09-30", 1), "2026-10-01");
        assert_eq!(add_days("2026-12-31", 1), "2027-01-01");
        assert_eq!(add_days("2028-02-28", 1), "2028-02-29");
        assert_eq!(add_days("2026-03-01", -1), "2026-02-28");
    }

    #[test]
    fn keeps_24_hours_in_a_day_even_where_the_clocks_change() {
        // The last Sunday of March: no 02:00 in Berlin, but wall times don't care.
        assert_eq!(add_minutes("2026-03-29T01:30:00", 60), "2026-03-29T02:30:00");
        assert_eq!(diff_minutes("2026-03-28T12:00:00", "2026-03-29T12:00:00"), 1440);
        assert_eq!(diff_days("2026-03-28", "2026-04-02"), 5);
    }

    #[test]
    fn clamps_the_day_when_a_month_is_shorter() {
        assert_eq!(add_months("2026-01-31", 1), "2026-02-28");
        assert_eq!(add_months("2028-01-31", 1), "2028-02-29");
        assert_eq!(add_months("2026-11-15", 3), "2027-02-15");
        assert_eq!(add_months("2026-01-15", -2), "2025-11-15");
    }

    #[test]
    fn knows_weekdays_and_week_starts() {
        assert_eq!(weekday("2026-09-23"), 3); // a Wednesday
        assert_eq!(start_of_week("2026-09-23", 1), "2026-09-21");
        assert_eq!(start_of_week("2026-09-23", 0), "2026-09-20");
        assert_eq!(start_of_week("2026-09-21", 1), "2026-09-21");
    }

    #[test]
    fn lays_out_a_month_in_whole_weeks() {
        let weeks = month_weeks("2026-09-23", 1);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0][0], "2026-08-31");
        assert_eq!(weeks[4][6], "2026-10-04");
        // February 2027 starts on a Monday and has exactly four weeks.
        assert_eq!(month_weeks("2027-02-10", 1).len(), 4);
    }

    #[test]
    fn reads_and_builds_clock_times() {
        assert_eq!(minutes_of_day("2026-09-23T13:45:00"), 825);
        assert_eq!(with_clock("2026-09-23", "08:05"), "2026-09-23T08:05:00");
    }

    #[test]
    fn rolls_over_like_the_app_and_rejects_what_is_no_wall_time() {
        assert_eq!(add_days("2026-02-30", 0), "2026-03-02");
        assert!(is_wall_time("2026-09-23T13:45:00"));
        assert!(!is_wall_time("2026-09-23T13:45"));
        assert!(!is_wall_time("Freitag"));
        assert_eq!(wall_ms("Freitag"), None);
        assert_eq!(add_days("Freitag", 1), "Freitag");
    }

    #[test]
    fn shows_an_instant_on_the_clock_of_a_zone() {
        let at = |text: &str| parse_instant(text).unwrap();
        assert_eq!(zoned_wall(at("2026-07-01T10:00:00Z"), "Europe/Berlin").unwrap(), "2026-07-01T12:00:00");
        assert_eq!(zoned_wall(at("2026-12-01T10:00:00Z"), "Europe/Berlin").unwrap(), "2026-12-01T11:00:00");
        assert_eq!(zoned_wall(at("2026-07-01T10:00:00Z"), "America/New_York").unwrap(), "2026-07-01T06:00:00");
        assert_eq!(zoned_wall(0, "Nowhere/Else"), None);
    }

    #[test]
    fn finds_the_instant_for_a_zones_wall_time_summer_and_winter() {
        assert_eq!(zoned_to_utc("2026-07-01T12:00:00", "Europe/Berlin"), parse_instant("2026-07-01T10:00:00Z"));
        assert_eq!(zoned_to_utc("2026-12-01T11:00:00", "Europe/Berlin"), parse_instant("2026-12-01T10:00:00Z"));
    }

    #[test]
    fn moves_a_time_the_spring_change_skips_to_after_the_gap() {
        let instant = zoned_to_utc("2026-03-29T02:30:00", "Europe/Berlin").unwrap();
        assert_eq!(zoned_wall(instant, "Europe/Berlin").unwrap(), "2026-03-29T03:30:00");
    }

    #[test]
    fn converts_wall_times_between_zones() {
        assert_eq!(
            convert_wall("2026-09-23T09:00:00", "America/New_York", "Europe/Berlin").unwrap(),
            "2026-09-23T15:00:00"
        );
        assert_eq!(
            convert_wall("2026-09-23T09:00:00", "Europe/Berlin", "Europe/Berlin").unwrap(),
            "2026-09-23T09:00:00"
        );
    }

    #[test]
    fn reads_jscalendar_durations() {
        let d = |days, seconds| Some(Duration { days, seconds });
        assert_eq!(parse_duration(Some("PT1H30M")), d(0, 5400));
        assert_eq!(parse_duration(Some("P1D")), d(1, 0));
        assert_eq!(parse_duration(Some("P1W")), d(7, 0));
        assert_eq!(parse_duration(Some("P1DT2H")), d(1, 7200));
        assert_eq!(parse_duration(Some("PT0S")), d(0, 0));
        assert_eq!(parse_duration(Some("1H")), None);
        assert_eq!(parse_duration(Some("P")), None);
        assert_eq!(parse_duration(Some("PT")), None);
        assert_eq!(parse_duration(None), None);
        assert_eq!(parse_duration(Some("PT1M2H")), None);
        assert_eq!(parse_duration(Some("PT1.5S")), d(0, 2));
    }

    #[test]
    fn writes_them_back() {
        assert_eq!(format_duration(Duration { days: 0, seconds: 5400 }), "PT1H30M");
        assert_eq!(format_duration(Duration { days: 2, seconds: 0 }), "P2D");
        assert_eq!(format_duration(Duration { days: 0, seconds: 90000 }), "PT25H");
        assert_eq!(format_duration(Duration { days: 0, seconds: 0 }), "PT0S");
    }

    #[test]
    fn starts_german_weeks_on_monday_and_us_english_ones_on_sunday() {
        assert_eq!(week_start_for("de"), 1);
        assert_eq!(week_start_for("de-AT"), 1);
        assert_eq!(week_start_for("en-US"), 0);
        assert_eq!(week_start_for("en"), 0);
        assert_eq!(week_start_for("en-GB"), 1);
        assert_eq!(week_start_for("ar-AE"), 6);
    }
}
