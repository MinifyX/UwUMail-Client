//! Demo calendars in memory: what the calendar shows without `UWUMAIL_NATIVE_DATA`, and what its
//! tests run against. It answers in `uwumail-core`'s shapes (`CalendarInfo`,
//! `CalendarOccurrence`, `EventInput`) and follows the engine's rules: a repeating event moves as
//! a whole series by as much as the occurrence was moved, one occurrence of a series can be
//! deleted on its own, read-only calendars refuse changes. Repetitions come from
//! `calendar::recurrence`.

use uwumail_core::Error;
use uwumail_core::calendar::dates::{self, MINUTES_PER_DAY, WallTime};
use uwumail_core::calendar::invite::Partstat;
use uwumail_core::calendar::recurrence::expand_recurrence;
use uwumail_core::model::{
    CalendarInfo, CalendarOccurrence, CalendarSharing, EventDeleteScope, EventInput, EventParticipant, Frequency,
    Recurrence, Weekday,
};

pub const ACCOUNT: &str = "demo";
/// The demo's own address, for invitations.
pub const ME: &str = "mini@uwumail.example";

struct Event {
    id: String,
    input: EventInput,
    /// Starts of occurrences deleted on their own.
    excluded: Vec<WallTime>,
    participants: Vec<EventParticipant>,
}

pub struct DemoCalendar {
    pub calendars: Vec<CalendarInfo>,
    events: Vec<Event>,
    next: u32,
}

fn calendar(id: &str, name: &str, color: &str, may_write: bool, sort_order: i64) -> CalendarInfo {
    CalendarInfo {
        id: format!("{ACCOUNT}:{id}"),
        account_id: ACCOUNT.into(),
        name: name.into(),
        color: Some(color.into()),
        is_default: id == "work",
        is_visible: true,
        sort_order,
        may_write,
        may_delete: may_write,
        is_birthdays: false,
        is_local: false,
        sharing: CalendarSharing::default(),
    }
}

fn person(name: &str, email: &str, status: Partstat, organizer: bool) -> EventParticipant {
    EventParticipant { name: name.into(), email: email.into(), status, organizer }
}

impl DemoCalendar {
    /// Calendars and events around `today` (`YYYY-MM-DD`): series of every kind, overlapping
    /// events, one over midnight and one over several days, two with participants.
    pub fn new(today: &str) -> Self {
        let monday = dates::start_of_week(today, 1);
        let at = |days: i64, clock: &str| dates::with_clock(&dates::add_days(&monday, days), clock);
        let day = |days: i64| dates::at_midnight(&dates::add_days(&monday, days));
        let rule = |frequency, interval, by_day: Option<Vec<Weekday>>| {
            Some(Recurrence { frequency, interval, by_day, until: None, count: None })
        };
        let mut demo = Self {
            calendars: vec![
                calendar("work", "Arbeit", "#8b5cf6", true, 0),
                calendar("home", "Privat", "#10b981", true, 1),
                calendar("family", "Familie", "#f59e0b", true, 2),
                calendar("holidays", "Feiertage", "#0ea5e9", false, 3),
            ],
            events: Vec::new(),
            next: 1,
        };
        let mut add = |calendar: &str, title: &str, place: &str, start: WallTime, minutes: i64, all_day, rule| {
            let end = dates::add_minutes(&start, minutes);
            demo.add(EventInput {
                calendar_id: format!("{ACCOUNT}:{calendar}"),
                title: title.into(),
                description: String::new(),
                location: place.into(),
                all_day,
                start,
                end,
                time_zone: None,
                recurrence: rule,
            })
        };
        let workdays = vec![Weekday::Mo, Weekday::Tu, Weekday::We, Weekday::Th, Weekday::Fr];
        add("work", "Daily Stand-up", "Teams", at(-28, "09:15"), 15, false, rule(Frequency::Weekly, 1, Some(workdays)));
        add("work", "Sprint-Review", "Raum Nyu", at(-11, "14:00"), 90, false, rule(Frequency::Weekly, 2, None));
        add("home", "Bouldern", "Kletterhalle", at(-6, "18:30"), 120, false, rule(Frequency::Weekly, 1, None));
        let first = format!("{}-01T00:00:00", today.get(..7).unwrap_or(""));
        add("home", "Miete überweisen", "", first, MINUTES_PER_DAY, true, rule(Frequency::Monthly, 1, None));
        add("family", "Geburtstag Leni", "", day(4), MINUTES_PER_DAY, true, rule(Frequency::Yearly, 1, None));
        let christmas = format!("{}-12-25T00:00:00", today.get(..4).unwrap_or(""));
        add("holidays", "1. Weihnachtstag", "", christmas, MINUTES_PER_DAY, true, rule(Frequency::Yearly, 1, None));
        add("home", "Zahnarzt", "Praxis Dr. Berg", at(1, "08:00"), 45, false, None);
        let customer = add("work", "Kundentermin Lange & Co.", "Videocall", at(1, "10:00"), 60, false, None);
        add("work", "1:1 mit Mia", "Raum 2", at(1, "10:30"), 30, false, None);
        add("home", "Mittagessen mit Tom", "Café Linde", at(2, "12:30"), 60, false, None);
        let release = add("work", "Release 0.14 planen", "Raum Nyu", at(3, "13:00"), 120, false, None);
        add("family", "Nachtzug nach Wien", "Hbf", at(4, "22:10"), 9 * 60, false, None);
        add("family", "Kurzurlaub Wien", "Wien", day(5), 3 * MINUTES_PER_DAY, true, None);
        add("home", "Steuerberater", "Kanzlei Vogt", at(9, "16:00"), 60, false, None);
        add("work", "Weihnachtsfeier", "Restaurant Krone", at(11, "18:00"), 240, false, None);
        demo.set_participants(
            &customer,
            vec![
                person("Jana Lange", "jana@lange.example", Partstat::Accepted, true),
                person("Mini", ME, Partstat::Tentative, false),
            ],
        );
        demo.set_participants(
            &release,
            vec![
                person("Mini", ME, Partstat::Accepted, true),
                person("Mia Sommer", "mia@uwumail.example", Partstat::Accepted, false),
                person("Tom Weber", "tom@uwumail.example", Partstat::NeedsAction, false),
                person("Leni Lange", "leni@uwumail.example", Partstat::Declined, false),
            ],
        );
        demo
    }

    fn add(&mut self, input: EventInput) -> String {
        let id = format!("{ACCOUNT}:E{}", self.next);
        self.next += 1;
        self.events.push(Event { id: id.clone(), input, excluded: Vec::new(), participants: Vec::new() });
        id
    }

    fn set_participants(&mut self, id: &str, participants: Vec<EventParticipant>) {
        if let Some(event) = self.events.iter_mut().find(|e| e.id == id) {
            event.participants = participants;
        }
    }

    fn calendar(&self, id: &str) -> Option<&CalendarInfo> {
        self.calendars.iter().find(|c| c.id == id)
    }

    fn writable(&self, calendar_id: &str) -> Result<(), Error> {
        match self.calendar(calendar_id) {
            Some(calendar) if calendar.may_write => Ok(()),
            Some(_) => Err(Error::invalid("This calendar is read-only.")),
            None => Err(Error::not_found("This calendar no longer exists.")),
        }
    }

    /// Every occurrence that overlaps `[from, to)` (dates), by start.
    pub fn occurrences(&self, from: &str, to: &str) -> Vec<CalendarOccurrence> {
        let (from, to) = (dates::at_midnight(from), dates::at_midnight(to));
        let mut found = Vec::new();
        for event in &self.events {
            let input = &event.input;
            let minutes = dates::diff_minutes(&input.start, &input.end);
            let starts = match &input.recurrence {
                Some(rule) => expand_recurrence(&input.start, minutes, rule, &from, &to),
                None if input.start < to && dates::add_minutes(&input.start, minutes.max(1)) > from => {
                    vec![input.start.clone()]
                }
                None => Vec::new(),
            };
            let calendar = self.calendar(&input.calendar_id);
            for start in starts.into_iter().filter(|s| !event.excluded.contains(s)) {
                let series = input.recurrence.is_some();
                found.push(CalendarOccurrence {
                    id: if series { format!("{}#{start}", event.id) } else { event.id.clone() },
                    event_id: event.id.clone(),
                    account_id: ACCOUNT.into(),
                    calendar_id: input.calendar_id.clone(),
                    title: input.title.clone(),
                    description: input.description.clone(),
                    location: input.location.clone(),
                    all_day: input.all_day,
                    end: dates::add_minutes(&start, minutes),
                    time_zone: input.time_zone.clone(),
                    recurrence: input.recurrence.clone(),
                    recurrence_editable: true,
                    recurrence_id: series.then(|| start.clone()),
                    start,
                    read_only: !calendar.is_some_and(|c| c.may_write),
                    color: calendar.and_then(|c| c.color.clone()),
                    participants: event.participants.clone(),
                    birthday: None,
                    prm: None,
                });
            }
        }
        found.sort_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)).then(a.id.cmp(&b.id)));
        found
    }

    fn checked(input: &EventInput) -> Result<(), Error> {
        let (Some(start), Some(end)) = (dates::wall_ms(&input.start), dates::wall_ms(&input.end)) else {
            return Err(Error::invalid("That date makes no sense."));
        };
        if end < start {
            return Err(Error::invalid("The event ends before it starts."));
        }
        Ok(())
    }

    pub fn create(&mut self, input: EventInput) -> Result<String, Error> {
        self.writable(&input.calendar_id)?;
        Self::checked(&input)?;
        Ok(self.add(input))
    }

    /// Changes an event; for a series shown at `occurrence_start` the whole series moves by as
    /// much as that occurrence moved (like `jscal::patch_for`).
    pub fn update(&mut self, event_id: &str, input: EventInput, occurrence_start: Option<&str>) -> Result<(), Error> {
        Self::checked(&input)?;
        let index = self
            .events
            .iter()
            .position(|e| e.id == event_id)
            .ok_or_else(|| Error::not_found("This event no longer exists."))?;
        self.writable(&self.events[index].input.calendar_id.clone())?;
        self.writable(&input.calendar_id)?;
        let event = &mut self.events[index];
        let mut input = input;
        if let (Some(shown), Some(_)) = (occurrence_start, &event.input.recurrence) {
            let moved = dates::diff_minutes(shown, &input.start);
            let length = dates::diff_minutes(&input.start, &input.end);
            input.start = dates::add_minutes(&event.input.start, moved);
            input.end = dates::add_minutes(&input.start, length);
            // Deleted occurrences move with the series.
            for start in &mut event.excluded {
                *start = dates::add_minutes(start, moved);
            }
        }
        event.input = input;
        Ok(())
    }

    pub fn delete(&mut self, occurrence_id: &str, scope: EventDeleteScope) -> Result<(), Error> {
        let (event_id, start) = match occurrence_id.split_once('#') {
            Some((event, start)) => (event, Some(start)),
            None => (occurrence_id, None),
        };
        let index = self
            .events
            .iter()
            .position(|e| e.id == event_id)
            .ok_or_else(|| Error::not_found("This event no longer exists."))?;
        self.writable(&self.events[index].input.calendar_id.clone())?;
        match (scope, start) {
            (EventDeleteScope::Occurrence, Some(start)) => self.events[index].excluded.push(start.to_string()),
            _ => {
                self.events.remove(index);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(found: &[CalendarOccurrence]) -> Vec<&str> {
        found.iter().map(|o| o.title.as_str()).collect()
    }

    #[test]
    fn a_week_of_demo_events() {
        let demo = DemoCalendar::new("2026-12-14");
        let tuesday = demo.occurrences("2026-12-15", "2026-12-16");
        assert_eq!(
            titles(&tuesday),
            ["Zahnarzt", "Daily Stand-up", "Kundentermin Lange & Co.", "1:1 mit Mia", "Bouldern"]
        );
        let standup = &tuesday[1];
        assert_eq!(standup.id, format!("{}#2026-12-15T09:15:00", standup.event_id));
        assert_eq!(standup.color.as_deref(), Some("#8b5cf6"));
        assert_eq!(tuesday[2].participants.len(), 2);
        let christmas = demo.occurrences("2026-12-25", "2026-12-26");
        assert!(christmas.iter().any(|o| o.title == "1. Weihnachtstag" && o.read_only && o.all_day));
    }

    #[test]
    fn a_series_moves_as_a_whole_and_loses_single_days() {
        let mut demo = DemoCalendar::new("2026-12-14");
        let week = demo.occurrences("2026-12-14", "2026-12-21");
        let standup = week.iter().find(|o| o.title == "Daily Stand-up" && o.start.starts_with("2026-12-16")).unwrap();
        // Wednesday's stand-up half an hour later: every day's moves.
        let mut input = EventInput {
            calendar_id: standup.calendar_id.clone(),
            title: standup.title.clone(),
            description: String::new(),
            location: standup.location.clone(),
            all_day: false,
            start: "2026-12-16T09:45:00".into(),
            end: "2026-12-16T10:00:00".into(),
            time_zone: None,
            recurrence: standup.recurrence.clone(),
        };
        demo.update(&standup.event_id, input.clone(), Some(&standup.start)).unwrap();
        let moved = demo.occurrences("2026-12-14", "2026-12-15");
        assert!(moved.iter().any(|o| o.title == "Daily Stand-up" && o.start == "2026-12-14T09:45:00"));
        // Only Thursday's goes.
        let thursday = format!("{}#2026-12-17T09:45:00", standup.event_id);
        demo.delete(&thursday, EventDeleteScope::Occurrence).unwrap();
        let week = demo.occurrences("2026-12-14", "2026-12-21");
        let days: Vec<_> =
            week.iter().filter(|o| o.title == "Daily Stand-up").map(|o| o.start.get(8..10).unwrap()).collect();
        assert_eq!(days, ["14", "15", "16", "18"]);
        // Ending before it starts is refused, the read-only calendar too.
        input.end = "2026-12-16T09:00:00".into();
        assert!(demo.update(&standup.event_id, input.clone(), None).is_err());
        input.end = "2026-12-16T10:00:00".into();
        input.calendar_id = format!("{ACCOUNT}:holidays");
        assert!(demo.create(input).is_err());
        demo.delete(&standup.id, EventDeleteScope::Series).unwrap();
        assert!(!demo.occurrences("2026-12-14", "2026-12-21").iter().any(|o| o.title == "Daily Stand-up"));
    }
}
