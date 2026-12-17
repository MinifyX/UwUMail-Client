//! Expanding the recurrences the event editor can describe ([`Recurrence`]), ported from the
//! desktop app's `lib/recurrence.ts`. Follows RFC 5545: weeks start on Monday, and a monthly or
//! yearly date that doesn't exist in a month (the 31st, February 29) is skipped there, not moved.

use super::dates::{
    DateKey, WallTime, add_days, add_months, date_of, days_in_month, diff_minutes, start_of_week, weekday,
};
use crate::model::{Frequency, Recurrence, Weekday};

/// In the order a week runs through them (Monday first).
pub const WEEKDAYS: [Weekday; 7] =
    [Weekday::Mo, Weekday::Tu, Weekday::We, Weekday::Th, Weekday::Fr, Weekday::Sa, Weekday::Su];

/// The weekday of a date, as the rule names it.
pub fn weekday_of(date: &str) -> Weekday {
    [Weekday::Su, Weekday::Mo, Weekday::Tu, Weekday::We, Weekday::Th, Weekday::Fr, Weekday::Sa]
        [weekday(date) as usize % 7]
}

/// Enough for years of daily events; a rule that never ends stops being looked at after that.
const MAX_STEPS: i64 = 20_000;

fn number(text: &str) -> i64 {
    text.parse().unwrap_or(0)
}

/// The candidates of one step of the rule, in order.
fn candidates(step: i64, first: &DateKey, time: &str, rule: &Recurrence) -> Vec<WallTime> {
    let interval = i64::from(rule.interval.max(1));
    let day = number(first.get(8..10).unwrap_or(""));
    match rule.frequency {
        Frequency::Daily => vec![add_days(first, step * interval) + time],
        Frequency::Weekly => {
            let own = [weekday_of(first)];
            let days: &[Weekday] = match &rule.by_day {
                Some(days) if !days.is_empty() => days,
                _ => &own,
            };
            let week = add_days(&start_of_week(first, 1), step * 7 * interval);
            WEEKDAYS
                .iter()
                .enumerate()
                .filter(|(_, name)| days.contains(name))
                .map(|(index, _)| add_days(&week, index as i64))
                .filter(|date| date >= first)
                .map(|date| date + time)
                .collect()
        }
        Frequency::Monthly => {
            let month = add_months(&format!("{}-01", first.get(..7).unwrap_or("")), step * interval);
            let year = number(month.get(..4).unwrap_or(""));
            if day <= days_in_month(year, number(month.get(5..7).unwrap_or(""))) {
                vec![format!("{}{}{time}", month.get(..8).unwrap_or(""), first.get(8..).unwrap_or(""))]
            } else {
                Vec::new()
            }
        }
        Frequency::Yearly => {
            let year = number(first.get(..4).unwrap_or("")) + step * interval;
            let month = number(first.get(5..7).unwrap_or(""));
            if day <= days_in_month(year, month) {
                vec![format!("{year:04}{}{time}", first.get(4..).unwrap_or(""))]
            } else {
                Vec::new()
            }
        }
    }
}

/// The starts of every occurrence that overlaps `[from, to)`: the event's own start counts as the
/// first one, `count` counts from there, `until` is a date and includes that whole day.
pub fn expand_recurrence(start: &str, duration_minutes: i64, rule: &Recurrence, from: &str, to: &str) -> Vec<WallTime> {
    let time = start.get(10..).unwrap_or("");
    let first = date_of(start);
    let mut found = Vec::new();
    let mut seen: u64 = 0;
    for step in 0..MAX_STEPS {
        for occurrence in candidates(step, &first, time, rule) {
            if occurrence.as_str() >= to {
                return found;
            }
            if rule.until.as_deref().is_some_and(|until| date_of(&occurrence).as_str() > until) {
                return found;
            }
            seen += 1;
            if rule.count.is_some_and(|count| seen > u64::from(count)) {
                return found;
            }
            if diff_minutes(from, &occurrence) + duration_minutes.max(1) > 0 {
                found.push(occurrence);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(frequency: Frequency) -> Recurrence {
        Recurrence { frequency, interval: 1, by_day: None, until: None, count: None }
    }

    #[test]
    fn repeats_weekly_on_the_starts_weekday() {
        assert_eq!(
            expand_recurrence(
                "2026-09-01T18:30:00",
                60,
                &rule(Frequency::Weekly),
                "2026-09-01T00:00:00",
                "2026-09-30T00:00:00"
            ),
            [
                "2026-09-01T18:30:00",
                "2026-09-08T18:30:00",
                "2026-09-15T18:30:00",
                "2026-09-22T18:30:00",
                "2026-09-29T18:30:00",
            ]
        );
    }

    #[test]
    fn repeats_on_several_weekdays_every_other_week_from_monday_based_weeks() {
        // Starts on a Wednesday: the Monday of that first week is before the start and doesn't count.
        let every_other =
            Recurrence { interval: 2, by_day: Some(vec![Weekday::Mo, Weekday::We]), ..rule(Frequency::Weekly) };
        assert_eq!(
            expand_recurrence("2026-09-02T09:00:00", 30, &every_other, "2026-09-01T00:00:00", "2026-10-01T00:00:00"),
            [
                "2026-09-02T09:00:00",
                "2026-09-14T09:00:00",
                "2026-09-16T09:00:00",
                "2026-09-28T09:00:00",
                "2026-09-30T09:00:00",
            ]
        );
    }

    #[test]
    fn stops_after_count_occurrences_counted_from_the_very_first() {
        let three = Recurrence { count: Some(3), ..rule(Frequency::Daily) };
        assert_eq!(
            expand_recurrence("2026-09-01T08:00:00", 15, &three, "2026-09-02T00:00:00", "2026-09-30T00:00:00"),
            ["2026-09-02T08:00:00", "2026-09-03T08:00:00"]
        );
    }

    #[test]
    fn includes_the_whole_until_day() {
        let until = Recurrence { interval: 3, until: Some("2026-09-07".into()), ..rule(Frequency::Daily) };
        assert_eq!(
            expand_recurrence("2026-09-01T23:00:00", 30, &until, "2026-09-01T00:00:00", "2026-09-30T00:00:00"),
            ["2026-09-01T23:00:00", "2026-09-04T23:00:00", "2026-09-07T23:00:00"]
        );
    }

    #[test]
    fn skips_months_without_the_day_instead_of_moving_it() {
        assert_eq!(
            expand_recurrence(
                "2026-01-31T10:00:00",
                60,
                &rule(Frequency::Monthly),
                "2026-01-01T00:00:00",
                "2026-06-01T00:00:00"
            ),
            ["2026-01-31T10:00:00", "2026-03-31T10:00:00", "2026-05-31T10:00:00"]
        );
        assert_eq!(
            expand_recurrence(
                "2028-02-29T00:00:00",
                1440,
                &rule(Frequency::Yearly),
                "2028-01-01T00:00:00",
                "2033-01-01T00:00:00"
            ),
            ["2028-02-29T00:00:00", "2032-02-29T00:00:00"]
        );
    }

    #[test]
    fn keeps_an_occurrence_that_started_before_the_range_but_still_runs_into_it() {
        assert_eq!(
            expand_recurrence(
                "2026-09-20T23:00:00",
                120,
                &rule(Frequency::Daily),
                "2026-09-21T00:00:00",
                "2026-09-22T00:00:00"
            ),
            ["2026-09-20T23:00:00", "2026-09-21T23:00:00"]
        );
    }

    #[test]
    fn names_weekdays_like_the_rule_does() {
        assert_eq!(weekday_of("2026-09-23"), Weekday::We);
        assert_eq!(weekday_of("2026-09-27"), Weekday::Su);
    }

    #[test]
    fn reads_and_writes_the_apps_wire_format() {
        let json = r#"{"frequency":"weekly","interval":2,"byDay":["mo","we"],"until":"2026-12-31","count":null}"#;
        let parsed: Recurrence = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.by_day, Some(vec![Weekday::Mo, Weekday::We]));
        assert_eq!(serde_json::to_string(&parsed).unwrap(), json);
    }
}
