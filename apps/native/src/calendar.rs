//! The calendar page: a month and a week grid and the selected day's events, over demo events
//! in memory until the app has accounts online. Dates, weeks and repeating events come from
//! `uwumail_core::calendar` (`dates`, `recurrence`); this module only lays them out for
//! `ui/calendar.slint`.
//!
//! Events that don't repeat can be moved and made longer or shorter: by dragging in the week
//! grid, or with Alt and the arrow keys on the selected day's list (see `CalendarData`).

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::calendar::dates::{self, DateKey, MINUTES_PER_DAY, WallTime};
use uwumail_core::calendar::recurrence::expand_recurrence;
use uwumail_core::model::{Frequency, Recurrence, Weekday};

use crate::{AgendaRow, AppWindow, CalendarData, Chip, DayCell, TimedEvent, WeekDay};

/// The shortest an event can be made, and the step a drag snaps to.
pub const STEP_MINUTES: i64 = 15;
/// Events shown in a month cell before "+n".
const CHIPS_PER_DAY: usize = 3;

const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
/// Sunday first, like `dates::weekday`.
const DAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];

/// A calendar the demo events belong to.
pub struct Book {
    pub name: &'static str,
    pub color: u32,
}

pub const BOOKS: [Book; 3] = [
    Book { name: "Arbeit", color: 0x8b5cf6 },
    Book { name: "Privat", color: 0x10b981 },
    Book { name: "Familie", color: 0xf59e0b },
];

/// A stored event: one occurrence, or a series with its rule.
#[derive(Debug, Clone)]
pub struct Series {
    pub title: String,
    pub location: String,
    pub book: usize,
    pub all_day: bool,
    /// `YYYY-MM-DDTHH:mm:ss`; midnight for all-day events.
    pub start: WallTime,
    /// Whole days for all-day events (1440 a day).
    pub minutes: i64,
    pub recurrence: Option<Recurrence>,
}

/// One time an event takes place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub series: usize,
    pub start: WallTime,
    /// Exclusive.
    pub end: WallTime,
}

/// Every occurrence that overlaps the days `[from, to)`, by start.
pub fn occurrences(series: &[Series], from: &str, to: &str) -> Vec<Occurrence> {
    let (from, to) = (dates::at_midnight(from), dates::at_midnight(to));
    let mut found = Vec::new();
    for (index, event) in series.iter().enumerate() {
        let starts = match &event.recurrence {
            Some(rule) => expand_recurrence(&event.start, event.minutes, rule, &from, &to),
            None if overlaps(&event.start, event.minutes, &from, &to) => vec![event.start.clone()],
            None => Vec::new(),
        };
        found.extend(starts.into_iter().map(|start| Occurrence {
            series: index,
            end: dates::add_minutes(&start, event.minutes),
            start,
        }));
    }
    // All-day events start at midnight and so come first; the longer one first on a tie.
    found.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)).then(a.series.cmp(&b.series)));
    found
}

/// An event of `minutes` from `start` touches `[from, to)`; one without length counts as a minute.
fn overlaps(start: &str, minutes: i64, from: &str, to: &str) -> bool {
    start < to && dates::add_minutes(start, minutes.max(1)).as_str() > from
}

/// The occurrence takes place (in part) on `day`.
fn on_day(occurrence: &Occurrence, day: &str) -> bool {
    let minutes = dates::diff_minutes(&occurrence.start, &occurrence.end);
    overlaps(&occurrence.start, minutes, &dates::at_midnight(day), &dates::at_midnight(&dates::add_days(day, 1)))
}

/// Side by side: per timed event of a day its lane and how many lanes its group of overlapping
/// events needs, in the order given (sorted by start).
pub fn lanes(spans: &[(i64, i64)]) -> Vec<(usize, usize)> {
    let mut placed = vec![(0, 1); spans.len()];
    let mut group_start = 0;
    let mut group_end = i64::MIN;
    let mut lane_ends: Vec<i64> = Vec::new();
    for (index, &(start, end)) in spans.iter().enumerate() {
        if start >= group_end {
            close_group(&mut placed[group_start..index], lane_ends.len());
            group_start = index;
            lane_ends.clear();
        }
        let end = end.max(start + STEP_MINUTES);
        let lane = match lane_ends.iter().position(|&lane_end| lane_end <= start) {
            Some(lane) => {
                lane_ends[lane] = end;
                lane
            }
            None => {
                lane_ends.push(end);
                lane_ends.len() - 1
            }
        };
        placed[index].0 = lane;
        group_end = group_end.max(end);
    }
    close_group(&mut placed[group_start..], lane_ends.len());
    placed
}

fn close_group(group: &mut [(usize, usize)], count: usize) {
    for entry in group {
        entry.1 = count.max(1);
    }
}

/// `2026-12-14` → `Montag, 14. Dezember`.
pub fn long_day(day: &str) -> String {
    format!("{}, {}", DAYS[dates::weekday(day) as usize % 7], day_and_month(day))
}

fn day_and_month(day: &str) -> String {
    format!("{}. {}", day_number(day), month_name(day))
}

fn day_number(day: &str) -> i32 {
    day.get(8..10).and_then(|d| d.parse().ok()).unwrap_or(0)
}

fn month_name(day: &str) -> &'static str {
    let month: usize = day.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    MONTHS[(month.clamp(1, 12)) - 1]
}

fn year(day: &str) -> &str {
    day.get(..4).unwrap_or("")
}

/// `09:15–09:30`, `ganztägig`, or with the days for what runs past midnight.
fn time_span(occurrence: &Occurrence, all_day: bool, day: &str) -> String {
    if all_day {
        return "ganztägig".into();
    }
    let (start, end) = (dates::clock_of(&occurrence.start), dates::clock_of(&occurrence.end));
    let (first, last) = (dates::date_of(&occurrence.start), dates::date_of(&dates::add_minutes(&occurrence.end, -1)));
    if first == last {
        format!("{start}–{end}")
    } else if first == day {
        format!("ab {start}")
    } else if last == day {
        format!("bis {end}")
    } else {
        "ganztägig".into()
    }
}

/// `9:15 bis 9:30 Uhr` for screen readers.
fn spoken_span(occurrence: &Occurrence, all_day: bool, day: &str) -> String {
    time_span(occurrence, all_day, day).replace('–', " bis ") + if all_day { "" } else { " Uhr" }
}

fn color(hex: u32) -> slint::Color {
    slint::Color::from_argb_encoded(0xff00_0000 | hex)
}

/// What the page shows and the events behind it.
pub struct Calendar {
    pub series: Vec<Series>,
    pub today: DateKey,
    pub selected: DateKey,
    /// 0 month, 1 week.
    pub view: i32,
    pub week_start: u32,
    /// The selected day's occurrences, in the order of its list (`AgendaRow::id`).
    pub agenda: Vec<Occurrence>,
    /// The week grid's occurrences (`TimedEvent::id`).
    pub shown: Vec<Occurrence>,
    /// The event just moved or stretched: its row is selected again in the day's list.
    pub changed: Option<usize>,
}

impl Calendar {
    pub fn new(today: DateKey) -> Self {
        Self {
            series: demo_series(&today),
            selected: today.clone(),
            today,
            view: 0,
            week_start: dates::week_start_for("de"),
            agenda: Vec::new(),
            shown: Vec::new(),
            changed: None,
        }
    }

    /// Moves the selection by days; the page follows.
    pub fn step(&mut self, days: i64) {
        self.selected = dates::add_days(&self.selected, days);
    }

    /// The previous or next month or week.
    pub fn page(&mut self, direction: i64) {
        self.selected = match self.view {
            0 => dates::add_months(&self.selected, direction),
            _ => dates::add_days(&self.selected, 7 * direction),
        };
    }

    /// Moves a single event by days and minutes; a series stays where it is. Returns what to say.
    pub fn shift(&mut self, series: usize, days: i64, minutes: i64) -> Option<String> {
        let event = self.series.get_mut(series)?;
        if event.recurrence.is_some() {
            return Some(format!("{} wiederholt sich und lässt sich hier noch nicht verschieben", event.title));
        }
        let minutes = if event.all_day { 0 } else { minutes };
        if days == 0 && minutes == 0 {
            return None;
        }
        event.start = dates::add_minutes(&event.start, days * MINUTES_PER_DAY + minutes);
        let day = dates::date_of(&event.start);
        let said = if event.all_day {
            format!("{} verschoben auf {}", event.title, long_day(&day))
        } else {
            format!("{} verschoben auf {}, {} Uhr", event.title, long_day(&day), dates::clock_of(&event.start))
        };
        self.selected = day;
        self.changed = Some(series);
        Some(said)
    }

    /// Makes a single timed event longer or shorter, at least [`STEP_MINUTES`].
    pub fn stretch(&mut self, series: usize, minutes: i64) -> Option<String> {
        let event = self.series.get_mut(series)?;
        if event.recurrence.is_some() {
            return Some(format!("{} wiederholt sich und lässt sich hier noch nicht ändern", event.title));
        }
        if event.all_day {
            return None;
        }
        let length = (event.minutes + minutes).max(STEP_MINUTES);
        if length == event.minutes {
            return None;
        }
        event.minutes = length;
        self.changed = Some(series);
        Some(format!(
            "{} endet jetzt um {} Uhr",
            event.title,
            dates::clock_of(&dates::add_minutes(&event.start, length))
        ))
    }

    /// The page's title: `Dezember 2026`, or the week's days.
    pub fn title(&self) -> String {
        if self.view == 0 {
            return format!("{} {}", month_name(&self.selected), year(&self.selected));
        }
        let first = dates::start_of_week(&self.selected, self.week_start);
        let last = dates::add_days(&first, 6);
        if month_name(&first) == month_name(&last) {
            format!("{}.–{} {}", day_number(&first), day_and_month(&last), year(&last))
        } else if year(&first) == year(&last) {
            format!("{} – {} {}", day_and_month(&first), day_and_month(&last), year(&last))
        } else {
            format!("{} {} – {} {}", day_and_month(&first), year(&first), day_and_month(&last), year(&last))
        }
    }

    fn chip(&self, occurrence: &Occurrence, day: &str) -> Chip {
        let event = &self.series[occurrence.series];
        Chip {
            title: event.title.clone().into(),
            time: if event.all_day || dates::date_of(&occurrence.start) != day {
                SharedString::new()
            } else {
                dates::clock_of(&occurrence.start).into()
            },
            color: color(BOOKS[event.book].color),
        }
    }

    /// Per event: `Termin, 9:15 bis 9:30 Uhr, in Raum 2, Kalender Arbeit, wiederholt sich`.
    fn spoken(&self, occurrence: &Occurrence, day: &str) -> String {
        let event = &self.series[occurrence.series];
        let mut said = format!("{}, {}", event.title, spoken_span(occurrence, event.all_day, day));
        if !event.location.is_empty() {
            said += &format!(", in {}", event.location);
        }
        said += &format!(", Kalender {}", BOOKS[event.book].name);
        if event.recurrence.is_some() {
            said += ", wiederholt sich";
        }
        said
    }

    /// The month grid: whole weeks from the one with the 1st, and the selected cell's index.
    pub fn month(&self) -> (Vec<DayCell>, i32) {
        let weeks = dates::month_weeks(&self.selected, self.week_start);
        let days: Vec<DateKey> = weeks.into_iter().flatten().collect();
        let (Some(first), Some(last)) = (days.first(), days.last()) else { return (Vec::new(), -1) };
        let found = occurrences(&self.series, first, &dates::add_days(last, 1));
        let month = self.selected.get(..7).unwrap_or("");
        let cells = days
            .iter()
            .map(|day| {
                let mine: Vec<&Occurrence> = found.iter().filter(|o| on_day(o, day)).collect();
                let today = *day == self.today;
                let count = mine.len();
                let mut spoken = long_day(day);
                if today {
                    spoken += ", heute";
                }
                spoken += &match count {
                    0 => ", keine Termine".to_string(),
                    1 => ", 1 Termin".to_string(),
                    n => format!(", {n} Termine"),
                };
                DayCell {
                    key: day.clone().into(),
                    day: day_number(day),
                    in_month: day.starts_with(month),
                    today,
                    chips: ModelRc::new(VecModel::from(
                        mine.iter().take(CHIPS_PER_DAY).map(|o| self.chip(o, day)).collect::<Vec<_>>(),
                    )),
                    more: count.saturating_sub(CHIPS_PER_DAY) as i32,
                    count: count as i32,
                    spoken: spoken.into(),
                }
            })
            .collect();
        let selected = days.iter().position(|d| *d == self.selected).map_or(-1, |i| i as i32);
        (cells, selected)
    }

    /// The week grid, and the selected day's column. Fills `shown`.
    pub fn week(&mut self) -> (Vec<WeekDay>, i32) {
        let first = dates::start_of_week(&self.selected, self.week_start);
        let found = occurrences(&self.series, &first, &dates::add_days(&first, 7));
        self.shown = found.clone();
        let columns = (0..7)
            .map(|offset| {
                let day = dates::add_days(&first, offset);
                let midnight = dates::at_midnight(&day);
                let mut all_day = Vec::new();
                let mut timed = Vec::new();
                for (id, occurrence) in found.iter().enumerate().filter(|(_, o)| on_day(o, &day)) {
                    let event = &self.series[occurrence.series];
                    let top = dates::diff_minutes(&midnight, &occurrence.start).max(0);
                    let bottom = dates::diff_minutes(&midnight, &occurrence.end).min(MINUTES_PER_DAY);
                    if event.all_day || (top == 0 && bottom == MINUTES_PER_DAY) {
                        all_day.push(self.chip(occurrence, &day));
                    } else {
                        timed.push((id, occurrence, top, bottom));
                    }
                }
                let spans: Vec<(i64, i64)> = timed.iter().map(|&(_, _, top, bottom)| (top, bottom)).collect();
                let events: Vec<TimedEvent> = timed
                    .iter()
                    .zip(lanes(&spans))
                    .map(|(&(id, occurrence, top, bottom), (lane, count))| {
                        let event = &self.series[occurrence.series];
                        TimedEvent {
                            id: id as i32,
                            title: event.title.clone().into(),
                            time: time_span(occurrence, false, &day).into(),
                            color: color(BOOKS[event.book].color),
                            top: top as i32,
                            length: (bottom - top).max(STEP_MINUTES) as i32,
                            lane: lane as i32,
                            lanes: count as i32,
                            movable: event.recurrence.is_none(),
                            spoken: self.spoken(occurrence, &day).into(),
                        }
                    })
                    .collect();
                let today = day == self.today;
                let count = all_day.len() + events.len();
                WeekDay {
                    key: day.clone().into(),
                    name: DAYS[dates::weekday(&day) as usize % 7][..2].into(),
                    day: day_number(&day),
                    today,
                    all_day: ModelRc::new(VecModel::from(all_day)),
                    events: ModelRc::new(VecModel::from(events)),
                    spoken: format!(
                        "{}{}, {}",
                        long_day(&day),
                        if today { ", heute" } else { "" },
                        if count == 1 { "1 Termin".to_string() } else { format!("{count} Termine") }
                    )
                    .into(),
                }
            })
            .collect();
        let selected = dates::diff_days(&first, &self.selected) as i32;
        (columns, selected)
    }

    /// The shown week holds `day`.
    pub fn week_has(&self, day: &str) -> bool {
        let first = dates::start_of_week(&self.selected, self.week_start);
        (0..7).contains(&dates::diff_days(&first, day))
    }

    /// The selected day's events. Fills `agenda`.
    pub fn agenda_rows(&mut self) -> Vec<AgendaRow> {
        let day = self.selected.clone();
        self.agenda = occurrences(&self.series, &day, &dates::add_days(&day, 1));
        self.agenda
            .iter()
            .map(|occurrence| {
                let event = &self.series[occurrence.series];
                AgendaRow {
                    title: event.title.clone().into(),
                    time: time_span(occurrence, event.all_day, &day).into(),
                    place: event.location.clone().into(),
                    color: color(BOOKS[event.book].color),
                    movable: event.recurrence.is_none(),
                    spoken: self.spoken(occurrence, &day).into(),
                }
            })
            .collect()
    }
}

/// Demo events around `today`: a few series (daily on workdays, weekly, monthly, yearly) and
/// single events, some of them overlapping, one over several days.
pub fn demo_series(today: &str) -> Vec<Series> {
    let monday = dates::start_of_week(today, 1);
    let at = |days: i64, clock: &str| dates::with_clock(&dates::add_days(&monday, days), clock);
    let workdays = vec![Weekday::Mo, Weekday::Tu, Weekday::We, Weekday::Th, Weekday::Fr];
    let rule = |frequency, by_day: Option<Vec<Weekday>>| {
        Some(Recurrence { frequency, interval: 1, by_day, until: None, count: None })
    };
    let one = |title: &str, location: &str, book, start: WallTime, minutes| Series {
        title: title.into(),
        location: location.into(),
        book,
        all_day: false,
        start,
        minutes,
        recurrence: None,
    };
    vec![
        Series {
            recurrence: rule(Frequency::Weekly, Some(workdays)),
            ..one("Daily Stand-up", "Teams", 0, at(-28, "09:15"), 15)
        },
        Series {
            recurrence: Some(Recurrence {
                frequency: Frequency::Weekly,
                interval: 2,
                by_day: Some(vec![Weekday::Th]),
                until: None,
                count: None,
            }),
            ..one("Sprint-Review", "Raum Nyu", 0, at(-11, "14:00"), 90)
        },
        Series {
            recurrence: rule(Frequency::Weekly, None),
            ..one("Bouldern", "Kletterhalle", 1, at(-6, "18:30"), 120)
        },
        Series {
            all_day: true,
            recurrence: rule(Frequency::Monthly, None),
            ..one("Miete überweisen", "", 1, format!("{}-01T00:00:00", today.get(..7).unwrap_or("")), MINUTES_PER_DAY)
        },
        Series {
            all_day: true,
            recurrence: rule(Frequency::Yearly, None),
            ..one("Geburtstag Leni", "", 2, dates::at_midnight(&dates::add_days(&monday, 4)), MINUTES_PER_DAY)
        },
        one("Zahnarzt", "Praxis Dr. Berg", 1, at(1, "08:00"), 45),
        one("Kundentermin Lange & Co.", "Videocall", 0, at(1, "10:00"), 60),
        one("1:1 mit Mia", "Raum 2", 0, at(1, "10:30"), 30),
        one("Mittagessen mit Tom", "Café Linde", 1, at(2, "12:30"), 60),
        one("Release 0.14 planen", "Raum Nyu", 0, at(3, "13:00"), 120),
        one("Nachtzug nach Wien", "Hbf", 2, at(4, "22:10"), 9 * 60),
        Series {
            all_day: true,
            ..one("Kurzurlaub Wien", "Wien", 2, dates::at_midnight(&dates::add_days(&monday, 5)), 3 * MINUTES_PER_DAY)
        },
        one("Steuerberater", "Kanzlei Vogt", 1, at(9, "16:00"), 60),
        one("Weihnachtsfeier", "Restaurant Krone", 0, at(11, "18:00"), 240),
    ]
}

/// Connects the page to the window and fills it.
pub fn attach(ui: &AppWindow, calendar: Rc<RefCell<Calendar>>) {
    let data = ui.global::<CalendarData>();
    if std::env::var("UWUMAIL_CALENDAR_VIEW").as_deref() == Ok("1") {
        calendar.borrow_mut().view = 1;
    }
    show(ui, &mut calendar.borrow_mut(), "");

    let on = |f: fn(&mut Calendar, i32, i32, i32) -> Option<String>| {
        let (weak, calendar) = (ui.as_weak(), calendar.clone());
        move |a: i32, b: i32, c: i32| {
            let Some(ui) = weak.upgrade() else { return };
            let mut calendar = calendar.borrow_mut();
            let said = f(&mut calendar, a, b, c).unwrap_or_default();
            show(&ui, &mut calendar, &said);
        }
    };
    let step = on(|c, days, _, _| {
        c.step(i64::from(days));
        None
    });
    data.on_step(move |days| step(days, 0, 0));
    let page = on(|c, direction, _, _| {
        c.page(i64::from(direction));
        None
    });
    data.on_page(move |direction| page(direction, 0, 0));
    let today = on(|c, _, _, _| {
        c.selected = c.today.clone();
        Some(format!("Heute, {}", long_day(&c.today)))
    });
    data.on_go_today(move || today(0, 0, 0));
    let view = on(|c, view, _, _| {
        c.view = view.clamp(0, 1);
        None
    });
    data.on_set_view(move |v| view(v, 0, 0));
    let pick = {
        let (weak, calendar) = (ui.as_weak(), calendar.clone());
        move |key: SharedString| {
            let Some(ui) = weak.upgrade() else { return };
            let mut calendar = calendar.borrow_mut();
            if key.len() == 10 && dates::wall_ms(&key).is_some() {
                calendar.selected = key.to_string();
            }
            show(&ui, &mut calendar, "");
        }
    };
    data.on_pick(pick);
    // A week grid event (its `TimedEvent::id`) dragged by days and minutes, or stretched.
    let shift = on(|c, id, days, minutes| {
        let series = c.shown.get(id as usize)?.series;
        c.shift(series, i64::from(days), i64::from(minutes))
    });
    data.on_shift(shift);
    let stretch = on(|c, id, minutes, _| {
        let series = c.shown.get(id as usize)?.series;
        c.stretch(series, i64::from(minutes))
    });
    data.on_stretch(move |id, minutes| stretch(id, minutes, 0));
    // The same from the keyboard, on a row of the selected day's list (`AgendaRow` order).
    let nudge = on(|c, row, days, minutes| {
        let series = c.agenda.get(row as usize)?.series;
        c.shift(series, i64::from(days), i64::from(minutes))
    });
    data.on_nudge(nudge);
    let resize = on(|c, row, minutes, _| {
        let series = c.agenda.get(row as usize)?.series;
        c.stretch(series, i64::from(minutes))
    });
    data.on_resize(move |row, minutes| resize(row, minutes, 0));
}

/// Puts the calendar's state into the page; `said` goes to the live region.
fn show(ui: &AppWindow, calendar: &mut Calendar, said: &str) {
    let data = ui.global::<CalendarData>();
    data.set_view(calendar.view);
    data.set_title(calendar.title().into());
    let (cells, selected_cell) = calendar.month();
    data.set_month(ModelRc::new(VecModel::from(cells)));
    let (columns, selected_column) = calendar.week();
    data.set_week(ModelRc::new(VecModel::from(columns)));
    data.set_selected(if calendar.view == 0 { selected_cell } else { selected_column });

    data.set_is_today(calendar.selected == calendar.today);
    let rows = calendar.agenda_rows();
    let count = rows.len() as i32;
    data.set_agenda(ModelRc::new(VecModel::from(rows)));
    // The event just changed stays selected; another day starts without a selection.
    let day = long_day(&calendar.selected);
    let row = match calendar.changed.take() {
        Some(series) => calendar.agenda.iter().position(|o| o.series == series).map_or(-1, |row| row as i32),
        None if data.get_day_title() != day.as_str() => -1,
        None => data.get_agenda_current().min(count - 1),
    };
    data.set_agenda_current(row);
    data.set_day_title(day.into());
    data.set_status(said.into());
    let now = chrono::Local::now().naive_local();
    let on_screen = calendar.view == 1 && calendar.week_has(&dates::today_key(now));
    data.set_now_minutes(if on_screen { dates::minutes_of_day(&dates::format_wall(now)) as i32 } else { -1 });
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    fn single(start: &str, minutes: i64) -> Series {
        Series {
            title: "x".into(),
            location: String::new(),
            book: 0,
            all_day: false,
            start: start.into(),
            minutes,
            recurrence: None,
        }
    }

    #[test]
    fn single_and_repeating_events_in_a_range() {
        let weekly = Series {
            recurrence: Some(Recurrence {
                frequency: Frequency::Weekly,
                interval: 1,
                by_day: Some(vec![Weekday::Mo, Weekday::Th]),
                until: Some("2026-12-17".into()),
                count: None,
            }),
            ..single("2026-12-01T09:00:00", 30)
        };
        let series = vec![weekly, single("2026-12-15T23:30:00", 60), single("2026-12-31T10:00:00", 60)];
        let found = occurrences(&series, "2026-12-14", "2026-12-21");
        let starts: Vec<_> = found.iter().map(|o| (o.series, o.start.as_str())).collect();
        // Monday and Thursday, the series ends with the 17th; the late event runs into the 16th.
        assert_eq!(starts, [(0, "2026-12-14T09:00:00"), (1, "2026-12-15T23:30:00"), (0, "2026-12-17T09:00:00")]);
        assert!(on_day(&found[1], "2026-12-16"));
        assert!(!on_day(&found[1], "2026-12-17"));
        assert_eq!(time_span(&found[1], false, "2026-12-16"), "bis 00:30");
        assert_eq!(time_span(&found[0], false, "2026-12-14"), "09:00–09:30");
    }

    #[test]
    fn overlapping_events_share_the_width() {
        // 9–10 and 9:30–10:30 overlap; 10:30–11 starts as they end and 12–13 later, so both stand alone.
        assert_eq!(lanes(&[(540, 600), (570, 630), (630, 660), (720, 780)]), [(0, 2), (1, 2), (0, 1), (0, 1)]);
        assert_eq!(lanes(&[]), []);
        // A third event that starts while two overlap takes the lane freed first.
        assert_eq!(lanes(&[(540, 600), (570, 660), (600, 630)]), [(0, 2), (1, 2), (0, 2)]);
        // Without length an event still takes a step, so it does not hide under the next one.
        assert_eq!(lanes(&[(540, 540), (545, 600)]), [(0, 2), (1, 2)]);
    }

    #[test]
    fn the_month_grid_has_whole_weeks_from_monday() {
        let mut calendar = Calendar::new("2026-12-14".into());
        let (cells, selected) = calendar.month();
        // December 2026: Monday Nov 30 to Sunday Jan 3, five weeks.
        assert_eq!(cells.len(), 35);
        assert_eq!(cells[0].key, "2026-11-30");
        assert!(!cells[0].in_month && cells[1].in_month);
        assert_eq!(cells[selected as usize].key, "2026-12-14");
        assert!(cells[selected as usize].today);
        // Monday the 14th: the stand-up; the rent on the 1st.
        assert!(cells[selected as usize].spoken.contains("Montag, 14. Dezember, heute"));
        assert!(cells[1].chips.iter().any(|c| c.title == "Miete überweisen"));
        assert_eq!(calendar.title(), "Dezember 2026");
        calendar.view = 1;
        assert_eq!(calendar.title(), "14.–20. Dezember 2026");
        calendar.page(2);
        assert_eq!(calendar.title(), "28. Dezember 2026 – 3. Januar 2027");
    }

    #[test]
    fn the_week_grid_lays_out_the_days() {
        let mut calendar = Calendar::new("2026-12-14".into());
        calendar.view = 1;
        let (columns, selected) = calendar.week();
        assert_eq!(columns.len(), 7);
        assert_eq!(selected, 0);
        assert_eq!(columns[0].name, "Mo");
        // Tuesday: the dentist, then the customer meeting and the 1:1 side by side.
        let tuesday: Vec<TimedEvent> = columns[1].events.iter().collect();
        let meeting = tuesday.iter().find(|e| e.title.starts_with("Kundentermin")).unwrap();
        let one_on_one = tuesday.iter().find(|e| e.title == "1:1 mit Mia").unwrap();
        assert_eq!((meeting.lanes, one_on_one.lanes), (2, 2));
        assert_ne!(meeting.lane, one_on_one.lane);
        assert_eq!(meeting.top, 600);
        // The night train runs from Friday into Saturday, the weekend trip is all day.
        let friday: Vec<TimedEvent> = columns[4].events.iter().collect();
        let train = friday.iter().find(|e| e.title == "Nachtzug nach Wien").unwrap();
        assert_eq!(train.top + train.length, MINUTES_PER_DAY as i32);
        assert!(columns[5].events.iter().any(|e| e.title == "Nachtzug nach Wien" && e.top == 0));
        assert!(columns[6].all_day.iter().any(|c| c.title == "Kurzurlaub Wien"));
        assert!(columns[4].all_day.iter().any(|c| c.title == "Geburtstag Leni"));
    }

    #[test]
    fn single_events_move_and_series_stay() {
        let mut calendar = Calendar::new("2026-12-14".into());
        let dentist = calendar.series.iter().position(|s| s.title == "Zahnarzt").unwrap();
        let said = calendar.shift(dentist, 1, 90).unwrap();
        assert_eq!(calendar.series[dentist].start, "2026-12-16T09:30:00");
        assert_eq!(said, "Zahnarzt verschoben auf Mittwoch, 16. Dezember, 09:30 Uhr");
        assert_eq!(calendar.selected, "2026-12-16");
        assert_eq!(calendar.stretch(dentist, -60).unwrap(), "Zahnarzt endet jetzt um 09:45 Uhr");
        assert_eq!(calendar.series[dentist].minutes, STEP_MINUTES);
        assert!(calendar.stretch(dentist, -15).is_none());
        let standup = calendar.series.iter().position(|s| s.title == "Daily Stand-up").unwrap();
        let start = calendar.series[standup].start.clone();
        calendar.changed = None;
        assert!(calendar.shift(standup, 1, 0).unwrap().contains("wiederholt sich"));
        assert!(calendar.stretch(standup, 15).unwrap().contains("wiederholt sich"));
        assert_eq!((calendar.series[standup].start.as_str(), calendar.series[standup].minutes), (start.as_str(), 15));
        assert_eq!(calendar.changed, None);
    }

    #[test]
    fn the_agenda_follows_the_selection() {
        let mut calendar = Calendar::new("2026-12-14".into());
        calendar.step(1);
        let rows = calendar.agenda_rows();
        let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["Zahnarzt", "Daily Stand-up", "Kundentermin Lange & Co.", "1:1 mit Mia", "Bouldern"]);
        assert_eq!(rows[0].spoken, "Zahnarzt, 08:00 bis 08:45 Uhr, in Praxis Dr. Berg, Kalender Privat");
        assert!(rows[1].spoken.ends_with("wiederholt sich"));
        assert!(rows[0].movable && !rows[1].movable);
        assert_eq!(long_day("2026-12-15"), "Dienstag, 15. Dezember");
    }
}
