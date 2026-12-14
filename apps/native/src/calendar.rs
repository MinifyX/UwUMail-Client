//! The calendar page: a month and a week grid, the selected day's events, and the editor for
//! events. The events come from the accounts through `uwumail_core::Engine` when the app runs
//! with `UWUMAIL_NATIVE_DATA` (see `engine`), otherwise from the demo calendars in memory
//! (`demo`). Dates, weeks and repeating events are `uwumail_core::calendar`'s (`dates`,
//! `recurrence`); this module lays them out for `ui/calendar.slint` and turns the editor's fields
//! into an `EventInput`.
//!
//! Like the other UwUMail apps, changing an occurrence of a repeating event changes the whole
//! series (it moves by as much as the occurrence moved); deleting asks whether only that day goes.

mod demo;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use uwumail_core::calendar::dates::{self, DateKey, MINUTES_PER_DAY};
use uwumail_core::calendar::invite::Partstat;
use uwumail_core::model::{
    CalendarInfo, CalendarOccurrence, EventDeleteScope, EventInput, Frequency, Recurrence, Weekday,
};

use crate::engine::{Online, local_zone};
use crate::{AgendaRow, AppWindow, CalendarData, Chip, DayCell, MenuEntry, Participant, TimedEvent, WeekDay};
pub use demo::DemoCalendar;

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
/// The editor's weekday buttons, Monday first.
const WEEK: [Weekday; 7] = [Weekday::Mo, Weekday::Tu, Weekday::We, Weekday::Th, Weekday::Fr, Weekday::Sa, Weekday::Su];
const FREQUENCIES: [Frequency; 4] = [Frequency::Daily, Frequency::Weekly, Frequency::Monthly, Frequency::Yearly];

/// Where the events come from.
pub enum Source {
    Demo(Rc<RefCell<DemoCalendar>>),
    Online(Arc<Online>),
}

/// A change for the source to make.
pub enum Change {
    Create(EventInput),
    /// Event id, the new fields, and where the occurrence the change began from was shown.
    Update(String, EventInput, Option<String>),
    Delete(String, EventDeleteScope),
}

type Loaded = Result<(Vec<CalendarInfo>, Vec<CalendarOccurrence>), uwumail_core::Error>;

impl Source {
    /// The calendars and the occurrences of the days `[from, to)`: right away from the demo,
    /// otherwise later through `done`, on the UI thread.
    fn load(&self, from: &str, to: &str, done: impl FnOnce(Loaded) + Send + 'static) -> Option<Loaded> {
        match self {
            Source::Demo(demo) => {
                let demo = demo.borrow();
                Some(Ok((demo.calendars.clone(), demo.occurrences(from, to))))
            }
            Source::Online(online) => {
                let engine = online.engine.clone();
                let (from, to) = (dates::at_midnight(from), dates::at_midnight(to));
                online.run(
                    async move {
                        let calendars = engine.calendars().await?;
                        let found = engine.calendar_events(&from, &to, &local_zone()).await?;
                        Ok((calendars, found))
                    },
                    done,
                );
                None
            }
        }
    }

    /// Makes `change`: the demo right away, the engine later through `done`, on the UI thread.
    fn change(
        &self,
        change: Change,
        done: impl FnOnce(Result<(), uwumail_core::Error>) + Send + 'static,
    ) -> Option<Result<(), uwumail_core::Error>> {
        match self {
            Source::Demo(demo) => {
                let mut demo = demo.borrow_mut();
                Some(match change {
                    Change::Create(input) => demo.create(input).map(|_| ()),
                    Change::Update(id, input, shown) => demo.update(&id, input, shown.as_deref()),
                    Change::Delete(id, scope) => demo.delete(&id, scope),
                })
            }
            Source::Online(online) => {
                let engine = online.engine.clone();
                online.run(
                    async move {
                        match change {
                            Change::Create(input) => engine.create_event(input).await.map(|_| ()),
                            Change::Update(id, input, shown) => engine.update_event(&id, input, shown.as_deref()).await,
                            Change::Delete(id, scope) => engine.delete_event(&id, scope).await,
                        }
                    },
                    done,
                );
                None
            }
        }
    }
}

/// The days `[from, to)` a month view of `selected` shows.
fn month_range(selected: &str, week_start: u32) -> (DateKey, DateKey) {
    let weeks = dates::month_weeks(selected, week_start);
    let first = weeks.first().and_then(|w| w.first()).cloned().unwrap_or_else(|| selected.to_string());
    let last = weeks.last().and_then(|w| w.last()).cloned().unwrap_or_else(|| selected.to_string());
    (first, dates::add_days(&last, 1))
}

/// An event of `minutes` from `start` touches `[from, to)`; one without length counts as a minute.
fn overlaps(start: &str, minutes: i64, from: &str, to: &str) -> bool {
    start < to && dates::add_minutes(start, minutes.max(1)).as_str() > from
}

/// The occurrence takes place (in part) on `day`.
fn on_day(occurrence: &CalendarOccurrence, day: &str) -> bool {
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

/// `2026-12-14` → `14.12.2026`, as the editor shows dates.
pub fn short_date(day: &str) -> String {
    match (day.get(..4), day.get(5..7), day.get(8..10)) {
        (Some(y), Some(m), Some(d)) => format!("{d}.{m}.{y}"),
        _ => day.to_string(),
    }
}

/// A date as typed: `14.12.2026`, `14.12.26`, `14.12.` (in `year`), or `2026-12-14`.
pub fn parse_date(text: &str, year: &str) -> Option<DateKey> {
    let text = text.trim();
    let (y, m, d) = if let Some((y, rest)) = text.split_once('-') {
        let (m, d) = rest.split_once('-')?;
        (y.to_string(), m, d)
    } else {
        let mut parts = text.split('.');
        let d = parts.next()?;
        let m = parts.next()?;
        let y = match parts.next().map(str::trim).unwrap_or("") {
            "" => year.to_string(),
            y if y.len() == 2 => format!("20{y}"),
            y => y.to_string(),
        };
        (y, m, d)
    };
    let (y, m, d): (i64, i64, i64) = (y.trim().parse().ok()?, m.trim().parse().ok()?, d.trim().parse().ok()?);
    ((1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= dates::days_in_month(y, m))
        .then(|| format!("{y:04}-{m:02}-{d:02}"))
}

/// A time as typed: `9`, `9:30`, `09.30`, `0930`, as `HH:mm`.
pub fn parse_time(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(" Uhr");
    let (h, m) = match text.split_once([':', '.']) {
        Some((h, m)) => (h, m),
        None if text.len() > 2 => text.split_at(text.len() - 2),
        None => (text, "0"),
    };
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// `09:15–09:30`, `ganztägig`, or with the days for what runs past midnight.
fn time_span(occurrence: &CalendarOccurrence, day: &str) -> String {
    if occurrence.all_day {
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

pub(crate) fn answer(status: Partstat) -> &'static str {
    match status {
        Partstat::Accepted => "zugesagt",
        Partstat::Tentative => "vielleicht",
        Partstat::Declined => "abgesagt",
        Partstat::NeedsAction => "noch keine Antwort",
    }
}

/// `#rrggbb` → a colour; UwUMail pink otherwise.
fn color(hex: Option<&str>) -> slint::Color {
    let value = hex.and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()).unwrap_or(0xff4d8d);
    slint::Color::from_argb_encoded(0xff00_0000 | (value & 0x00ff_ffff))
}

/// What the page shows and the events behind it.
pub struct Calendar {
    pub source: Source,
    pub calendars: Vec<CalendarInfo>,
    /// The occurrences of `loaded` (the month grid's days, which hold the week's too).
    pub found: Vec<CalendarOccurrence>,
    pub loaded: Option<(DateKey, DateKey)>,
    pub loading: bool,
    pub today: DateKey,
    pub selected: DateKey,
    /// 0 month, 1 week.
    pub view: i32,
    pub week_start: u32,
    /// The selected day's occurrences (indexes into `found`), in the order of its list.
    pub agenda: Vec<usize>,
    /// The event just changed: its row is selected again in the day's list.
    pub changed: Option<String>,
    /// The occurrence the editor was opened for (`None` for a new event).
    pub editing: Option<CalendarOccurrence>,
    /// The calendars the editor offers (writable ones), in its order.
    pub choices: Vec<String>,
    /// What just happened, for the live region.
    pub said: String,
}

impl Calendar {
    pub fn new(source: Source, today: DateKey) -> Self {
        Self {
            source,
            calendars: Vec::new(),
            found: Vec::new(),
            loaded: None,
            loading: false,
            selected: today.clone(),
            today,
            view: 0,
            week_start: dates::week_start_for("de"),
            agenda: Vec::new(),
            changed: None,
            editing: None,
            choices: Vec::new(),
            said: String::new(),
        }
    }

    /// The demo calendars around `today`.
    pub fn demo(today: DateKey) -> Self {
        Self::new(Source::Demo(Rc::new(RefCell::new(DemoCalendar::new(&today)))), today)
    }

    /// Takes in what the source read for `range`, unless the page moved on since.
    fn take(&mut self, range: (DateKey, DateKey), loaded: Loaded) {
        if month_range(&self.selected, self.week_start) != range {
            return;
        }
        self.loading = false;
        match loaded {
            Ok((calendars, found)) => {
                let shown: Vec<&str> =
                    calendars.iter().filter(|c| c.is_visible).map(|c| c.id.as_str()).collect::<Vec<_>>();
                self.found = found.into_iter().filter(|o| shown.contains(&o.calendar_id.as_str())).collect();
                self.calendars = calendars;
            }
            Err(error) => {
                self.found.clear();
                self.said = format!("Die Termine konnten nicht geladen werden: {error}");
            }
        }
        self.loaded = Some(range);
    }

    /// Loads the days the page shows, if it doesn't have them (or again with `reload`): the
    /// demo's right away, the engine's when they arrive.
    pub fn ensure_loaded(&mut self, reload: bool) {
        let range = month_range(&self.selected, self.week_start);
        if !reload && self.loaded.as_ref() == Some(&range) {
            return;
        }
        self.loading = true;
        let wanted = range.clone();
        let later = move |loaded| with_calendar(|calendar| calendar.take(wanted, loaded));
        if let Some(loaded) = self.source.load(&range.0, &range.1, later) {
            self.take(range, loaded);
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

    fn may_change(&self, occurrence: &CalendarOccurrence) -> bool {
        !occurrence.read_only
            && occurrence.birthday.is_none()
            && occurrence.prm.is_none()
            && self.calendars.iter().any(|c| c.id == occurrence.calendar_id && c.may_write)
    }

    /// The occurrence as the editor would save it unchanged.
    fn input_of(occurrence: &CalendarOccurrence) -> EventInput {
        EventInput {
            calendar_id: occurrence.calendar_id.clone(),
            title: occurrence.title.clone(),
            description: occurrence.description.clone(),
            location: occurrence.location.clone(),
            all_day: occurrence.all_day,
            start: occurrence.start.clone(),
            end: occurrence.end.clone(),
            time_zone: if occurrence.all_day { None } else { Some(local_zone()) },
            recurrence: occurrence.recurrence.clone(),
        }
    }

    /// The change that moves occurrence `index` by days and minutes, and what to say once it's
    /// done; `None` when it can't move.
    pub fn shift(&self, index: usize, days: i64, minutes: i64) -> Option<(Change, String)> {
        let occurrence = self.found.get(index).filter(|o| self.may_change(o))?;
        let minutes = if occurrence.all_day { 0 } else { minutes };
        if days == 0 && minutes == 0 {
            return None;
        }
        let by = days * MINUTES_PER_DAY + minutes;
        let mut input = Self::input_of(occurrence);
        input.start = dates::add_minutes(&occurrence.start, by);
        input.end = dates::add_minutes(&occurrence.end, by);
        let day = dates::date_of(&input.start);
        let what = if occurrence.recurrence.is_some() { "Serie " } else { "" };
        let said = if occurrence.all_day {
            format!("{what}{} verschoben auf {}", occurrence.title, long_day(&day))
        } else {
            format!(
                "{what}{} verschoben auf {}, {} Uhr",
                occurrence.title,
                long_day(&day),
                dates::clock_of(&input.start)
            )
        };
        let shown = occurrence.recurrence.is_some().then(|| occurrence.start.clone());
        Some((Change::Update(occurrence.event_id.clone(), input, shown), said))
    }

    /// The change that makes timed occurrence `index` longer or shorter, at least [`STEP_MINUTES`].
    pub fn stretch(&self, index: usize, minutes: i64) -> Option<(Change, String)> {
        let occurrence = self.found.get(index).filter(|o| self.may_change(o) && !o.all_day)?;
        let length = dates::diff_minutes(&occurrence.start, &occurrence.end);
        let wanted = (length + minutes).max(STEP_MINUTES);
        if wanted == length {
            return None;
        }
        let mut input = Self::input_of(occurrence);
        input.end = dates::add_minutes(&occurrence.start, wanted);
        let said = format!("{} endet jetzt um {} Uhr", occurrence.title, dates::clock_of(&input.end));
        let shown = occurrence.recurrence.is_some().then(|| occurrence.start.clone());
        Some((Change::Update(occurrence.event_id.clone(), input, shown), said))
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

    fn color_of(&self, occurrence: &CalendarOccurrence) -> slint::Color {
        let own = occurrence.color.as_deref();
        let calendar = self.calendars.iter().find(|c| c.id == occurrence.calendar_id).and_then(|c| c.color.as_deref());
        color(own.or(calendar))
    }

    fn calendar_name(&self, occurrence: &CalendarOccurrence) -> &str {
        self.calendars.iter().find(|c| c.id == occurrence.calendar_id).map_or("", |c| c.name.as_str())
    }

    fn chip(&self, occurrence: &CalendarOccurrence, day: &str) -> Chip {
        Chip {
            title: occurrence.title.clone().into(),
            time: if occurrence.all_day || dates::date_of(&occurrence.start) != day {
                SharedString::new()
            } else {
                dates::clock_of(&occurrence.start).into()
            },
            color: self.color_of(occurrence),
        }
    }

    /// Per event: `Termin, 9:15 bis 9:30 Uhr, in Raum 2, Kalender Arbeit, wiederholt sich`.
    fn spoken(&self, occurrence: &CalendarOccurrence, day: &str) -> String {
        let mut said = format!("{}, {}", occurrence.title, time_span(occurrence, day).replace('–', " bis "));
        if !occurrence.all_day {
            said += " Uhr";
        }
        if !occurrence.location.is_empty() {
            said += &format!(", in {}", occurrence.location);
        }
        let calendar = self.calendar_name(occurrence);
        if !calendar.is_empty() {
            said += &format!(", Kalender {calendar}");
        }
        if occurrence.recurrence.is_some() {
            said += ", wiederholt sich";
        }
        if !self.may_change(occurrence) {
            said += ", schreibgeschützt";
        }
        said
    }

    fn on(&self, day: &str) -> impl Iterator<Item = (usize, &CalendarOccurrence)> {
        let day = day.to_string();
        self.found.iter().enumerate().filter(move |(_, o)| on_day(o, &day))
    }

    /// The month grid: whole weeks from the one with the 1st, and the selected cell's index.
    pub fn month(&self) -> (Vec<DayCell>, i32) {
        let days: Vec<DateKey> = dates::month_weeks(&self.selected, self.week_start).into_iter().flatten().collect();
        let month = self.selected.get(..7).unwrap_or("");
        let cells = days
            .iter()
            .map(|day| {
                let mine: Vec<&CalendarOccurrence> = self.on(day).map(|(_, o)| o).collect();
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

    /// The week grid, and the selected day's column.
    pub fn week(&self) -> (Vec<WeekDay>, i32) {
        let first = dates::start_of_week(&self.selected, self.week_start);
        let columns = (0..7)
            .map(|offset| {
                let day = dates::add_days(&first, offset);
                let midnight = dates::at_midnight(&day);
                let mut all_day = Vec::new();
                let mut timed = Vec::new();
                for (id, occurrence) in self.on(&day) {
                    let top = dates::diff_minutes(&midnight, &occurrence.start).max(0);
                    let bottom = dates::diff_minutes(&midnight, &occurrence.end).min(MINUTES_PER_DAY);
                    if occurrence.all_day || (top == 0 && bottom == MINUTES_PER_DAY) {
                        all_day.push(self.chip(occurrence, &day));
                    } else {
                        timed.push((id, occurrence, top, bottom));
                    }
                }
                let spans: Vec<(i64, i64)> = timed.iter().map(|&(_, _, top, bottom)| (top, bottom)).collect();
                let events: Vec<TimedEvent> = timed
                    .iter()
                    .zip(lanes(&spans))
                    .map(|(&(id, occurrence, top, bottom), (lane, count))| TimedEvent {
                        id: id as i32,
                        title: occurrence.title.clone().into(),
                        time: time_span(occurrence, &day).into(),
                        color: self.color_of(occurrence),
                        top: top as i32,
                        length: (bottom - top).max(STEP_MINUTES) as i32,
                        lane: lane as i32,
                        lanes: count as i32,
                        movable: self.may_change(occurrence),
                        spoken: self.spoken(occurrence, &day).into(),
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
        self.agenda = self.on(&day).map(|(index, _)| index).collect();
        self.agenda
            .iter()
            .map(|&index| {
                let occurrence = &self.found[index];
                AgendaRow {
                    id: index as i32,
                    title: occurrence.title.clone().into(),
                    time: time_span(occurrence, &day).into(),
                    place: occurrence.location.clone().into(),
                    color: self.color_of(occurrence),
                    movable: self.may_change(occurrence),
                    spoken: self.spoken(occurrence, &day).into(),
                }
            })
            .collect()
    }
}

/// The editor's fields, as `CalendarData` holds them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Form {
    pub title: String,
    pub all_day: bool,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    /// 0 never, then daily, weekly, monthly, yearly.
    pub repeat: usize,
    pub interval: String,
    /// Monday first.
    pub days: [bool; 7],
    /// 0 never, 1 on a date, 2 after a number of times.
    pub ends: usize,
    pub until: String,
    pub count: String,
    pub calendar: String,
    pub location: String,
    pub description: String,
}

impl Form {
    /// A new event at the next full hour of `day` (9 o'clock on another day than today), an hour long.
    pub fn new_on(day: &str, today: &str, now_minutes: i64, calendar: &str) -> Self {
        let hour = if day == today { (now_minutes / 60 + 1).min(23) } else { 9 };
        let start = dates::at_minutes(day, hour * 60);
        let end = dates::add_minutes(&start, 60);
        Self {
            start_date: short_date(day),
            start_time: dates::clock_of(&start),
            end_date: short_date(&dates::date_of(&end)),
            end_time: dates::clock_of(&end),
            interval: "1".into(),
            days: weekday_flags(day),
            calendar: calendar.into(),
            ..Self::default()
        }
    }

    pub fn of(occurrence: &CalendarOccurrence) -> Self {
        let last = if occurrence.all_day { dates::add_minutes(&occurrence.end, -1) } else { occurrence.end.clone() };
        let rule = occurrence.recurrence.as_ref();
        let mut days = weekday_flags(&occurrence.start);
        if let Some(by) = rule.and_then(|r| r.by_day.as_ref()).filter(|d| !d.is_empty()) {
            days = WEEK.map(|w| by.contains(&w));
        }
        Self {
            title: occurrence.title.clone(),
            all_day: occurrence.all_day,
            start_date: short_date(&dates::date_of(&occurrence.start)),
            start_time: dates::clock_of(&occurrence.start),
            end_date: short_date(&dates::date_of(&last)),
            end_time: dates::clock_of(&occurrence.end),
            repeat: rule.and_then(|r| FREQUENCIES.iter().position(|f| *f == r.frequency)).map_or(0, |i| i + 1),
            interval: rule.map_or(1, |r| r.interval.max(1)).to_string(),
            days,
            ends: match rule {
                Some(Recurrence { until: Some(_), .. }) => 1,
                Some(Recurrence { count: Some(_), .. }) => 2,
                _ => 0,
            },
            until: rule.and_then(|r| r.until.as_deref()).map(short_date).unwrap_or_default(),
            count: rule.and_then(|r| r.count).map(|c| c.to_string()).unwrap_or_default(),
            calendar: occurrence.calendar_id.clone(),
            location: occurrence.location.clone(),
            description: occurrence.description.clone(),
        }
    }

    /// The event the form describes, or what's wrong with it (for the editor's error line).
    pub fn input(&self, zone: &str) -> Result<EventInput, String> {
        let year = dates::date_of(&dates::format_wall(chrono::Local::now().naive_local()));
        let year = year.get(..4).unwrap_or("2026");
        let start_date = parse_date(&self.start_date, year).ok_or("Den Beginn verstehe ich nicht, etwa 14.12.2026.")?;
        let end_date = parse_date(&self.end_date, year).ok_or("Das Ende verstehe ich nicht, etwa 14.12.2026.")?;
        let (start, end) = if self.all_day {
            (dates::at_midnight(&start_date), dates::at_midnight(&dates::add_days(&end_date, 1)))
        } else {
            let start_time =
                parse_time(&self.start_time).ok_or("Die Uhrzeit des Beginns verstehe ich nicht, etwa 9:30.")?;
            let end_time = parse_time(&self.end_time).ok_or("Die Uhrzeit des Endes verstehe ich nicht, etwa 10:30.")?;
            (dates::with_clock(&start_date, &start_time), dates::with_clock(&end_date, &end_time))
        };
        if end < start || (self.all_day && end_date < start_date) {
            return Err("Das Ende liegt vor dem Beginn.".into());
        }
        let recurrence = match self.repeat {
            0 => None,
            n => {
                let interval = self.interval.trim().parse::<u32>().ok().filter(|i| (1..=999).contains(i));
                let interval = interval.ok_or("Wiederholen alle … braucht eine Zahl ab 1.")?;
                let frequency = FREQUENCIES[(n - 1).min(3)];
                let by_day = (frequency == Frequency::Weekly && self.days.iter().any(|d| *d))
                    .then(|| WEEK.iter().zip(self.days).filter(|(_, on)| *on).map(|(day, _)| *day).collect::<Vec<_>>());
                let until = match self.ends {
                    1 => Some(parse_date(&self.until, year).ok_or("Das Ende der Wiederholung verstehe ich nicht.")?),
                    _ => None,
                };
                if until.as_deref().is_some_and(|until| until < start_date.as_str()) {
                    return Err("Die Wiederholung endet vor dem Beginn.".into());
                }
                let count = match self.ends {
                    2 => Some(
                        self.count
                            .trim()
                            .parse::<u32>()
                            .ok()
                            .filter(|c| *c >= 1)
                            .ok_or("Wie oft? Eine Zahl ab 1, bitte.")?,
                    ),
                    _ => None,
                };
                Some(Recurrence { frequency, interval, by_day, until, count })
            }
        };
        Ok(EventInput {
            calendar_id: self.calendar.clone(),
            title: self.title.trim().to_string(),
            description: self.description.clone(),
            location: self.location.trim().to_string(),
            all_day: self.all_day,
            start,
            end,
            time_zone: (!self.all_day).then(|| zone.to_string()),
            recurrence,
        })
    }
}

/// The weekday of `date` alone, Monday first.
fn weekday_flags(date: &str) -> [bool; 7] {
    let index = (dates::weekday(date) as usize + 6) % 7;
    std::array::from_fn(|i| i == index)
}

thread_local! {
    /// The page's state and window; callbacks from Slint and finished engine work meet here.
    static STATE: RefCell<Option<(Calendar, slint::Weak<AppWindow>)>> = const { RefCell::new(None) };
}

/// Runs `f` with the calendar and shows the result in the window.
fn with_calendar(f: impl FnOnce(&mut Calendar)) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some((calendar, weak)) = state.as_mut() else { return };
        f(calendar);
        if let Some(ui) = weak.upgrade() {
            show(&ui, calendar);
        }
    });
}

/// Turns the page's data over to `calendar` and connects the window's callbacks.
pub fn attach(ui: &AppWindow, mut calendar: Calendar) {
    if std::env::var("UWUMAIL_CALENDAR_VIEW").as_deref() == Ok("1") {
        calendar.view = 1;
    }
    // For pictures and tests: the editor for the selected day's event with that title, or "neu".
    if let Ok(title) = std::env::var("UWUMAIL_CALENDAR_OPEN") {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.global::<CalendarData>();
            match data.get_agenda().iter().find(|row| row.title == title.as_str()) {
                Some(row) => data.invoke_open_event(row.id),
                None => data.invoke_new_event(),
            }
        });
    }
    calendar.ensure_loaded(false);
    show(ui, &mut calendar);
    STATE.with(|state| *state.borrow_mut() = Some((calendar, ui.as_weak())));

    let data = ui.global::<CalendarData>();
    // Every move that may show other days loads them.
    let moved = |calendar: &mut Calendar| calendar.ensure_loaded(false);
    data.on_step(move |days| {
        with_calendar(|c| {
            c.step(i64::from(days));
            moved(c);
        })
    });
    data.on_page(move |direction| {
        with_calendar(|c| {
            c.page(i64::from(direction));
            moved(c);
        })
    });
    data.on_go_today(move || {
        with_calendar(|c| {
            c.selected = c.today.clone();
            c.said = format!("Heute, {}", long_day(&c.today));
            moved(c);
        })
    });
    data.on_set_view(|view| with_calendar(|c| c.view = view.clamp(0, 1)));
    data.on_pick(move |key| {
        with_calendar(|c| {
            if key.len() == 10 && dates::wall_ms(&key).is_some() {
                c.selected = key.to_string();
                moved(c);
            }
        })
    });
    data.on_reload(|| with_calendar(|c| c.ensure_loaded(true)));
    data.on_shift(|id, days, minutes| {
        with_calendar(|c| {
            if let Some((change, said)) = c.shift(id as usize, i64::from(days), i64::from(minutes)) {
                apply(c, change, said, None);
            } else if let Some(o) = c.found.get(id as usize).filter(|o| !c.may_change(o)) {
                c.said = format!("{} ist schreibgeschützt", o.title);
            }
        })
    });
    data.on_stretch(|id, minutes| {
        with_calendar(|c| {
            if let Some((change, said)) = c.stretch(id as usize, i64::from(minutes)) {
                apply(c, change, said, None);
            }
        })
    });
    let weak = ui.as_weak();
    data.on_new_event(move || {
        let Some(ui) = weak.upgrade() else { return };
        with_calendar(|c| {
            c.editing = None;
            let now = dates::minutes_of_day(&dates::format_wall(chrono::Local::now().naive_local()));
            let form = Form::new_on(&c.selected, &c.today, now, &default_calendar(c));
            open_editor(&ui, c, &form, None);
        })
    });
    let weak = ui.as_weak();
    data.on_open_event(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        with_calendar(|c| {
            let Some(occurrence) = c.found.get(id as usize).cloned() else { return };
            let form = Form::of(&occurrence);
            open_editor(&ui, c, &form, Some(occurrence));
        })
    });
    let weak = ui.as_weak();
    data.on_save_event(move || {
        let Some(ui) = weak.upgrade() else { return };
        let data = ui.global::<CalendarData>();
        with_calendar(|c| {
            let form = read_form(&data, c);
            match form.input(&local_zone()) {
                Err(problem) => data.set_ed_error(problem.into()),
                Ok(input) => {
                    let said = format!("{} gespeichert", if input.title.is_empty() { "Termin" } else { &input.title });
                    let change = match &c.editing {
                        None => Change::Create(input),
                        Some(o) => {
                            Change::Update(o.event_id.clone(), input, o.recurrence.is_some().then(|| o.start.clone()))
                        }
                    };
                    data.set_ed_busy(true);
                    apply(c, change, said, Some(ui.as_weak()));
                }
            }
        })
    });
    let weak = ui.as_weak();
    data.on_delete_event(move |series| {
        let Some(ui) = weak.upgrade() else { return };
        with_calendar(|c| {
            let Some(o) = c.editing.clone() else { return };
            let scope = if series { EventDeleteScope::Series } else { EventDeleteScope::Occurrence };
            let said = if series && o.recurrence.is_some() {
                format!("Serie {} gelöscht", o.title)
            } else {
                format!("{} gelöscht", o.title)
            };
            ui.global::<CalendarData>().set_ed_busy(true);
            apply(c, Change::Delete(o.id.clone(), scope), said, Some(ui.as_weak()));
        })
    });
    data.on_close_editor(|| {
        with_calendar(|c| c.editing = None);
    });
}

/// What to do once a change is made.
#[derive(Clone)]
struct After {
    said: String,
    /// The changed event, selected again in the day's list.
    event: Option<String>,
    /// Where a moved single event now starts.
    day: Option<DateKey>,
    /// The window, when the change came from the editor (which closes on success).
    editor: Option<slint::Weak<AppWindow>>,
}

/// Hands `change` to the source; once made, says `said`, closes the editor and loads again, or
/// says what went wrong (in the editor, if it is open).
fn apply(calendar: &mut Calendar, change: Change, said: String, editor: Option<slint::Weak<AppWindow>>) {
    let event = match &change {
        Change::Update(id, ..) => Some(id.clone()),
        _ => None,
    };
    let day = match &change {
        Change::Create(input) => Some(dates::date_of(&input.start)),
        // A series stays on the shown day.
        Change::Update(_, input, None) => Some(dates::date_of(&input.start)),
        _ => None,
    };
    let after = After { said, event, day, editor };
    let later = after.clone();
    if let Some(result) = calendar.source.change(change, move |result| with_calendar(|c| finish(c, later, result))) {
        finish(calendar, after, result);
    }
}

fn finish(calendar: &mut Calendar, after: After, result: Result<(), uwumail_core::Error>) {
    if let Some(ui) = after.editor.as_ref().and_then(slint::Weak::upgrade) {
        let data = ui.global::<CalendarData>();
        data.set_ed_busy(false);
        match &result {
            Ok(()) => {
                data.set_ed_open(false);
                calendar.editing = None;
            }
            Err(error) => data.set_ed_error(format!("Das hat nicht geklappt: {error}").into()),
        }
    }
    match result {
        Ok(()) => {
            calendar.said = after.said;
            calendar.changed = after.event;
            if let Some(day) = after.day {
                calendar.selected = day;
            }
            calendar.ensure_loaded(true);
        }
        Err(error) => calendar.said = format!("Das hat nicht geklappt: {error}"),
    }
}
/// The calendar a new event goes into: the default one of those that take events.
fn default_calendar(calendar: &Calendar) -> String {
    calendar
        .calendars
        .iter()
        .filter(|k| k.may_write)
        .max_by_key(|k| k.is_default)
        .map(|k| k.id.clone())
        .unwrap_or_default()
}

/// Opens the editor for a new event filled in from `form` (a date found in a mail), in the
/// default calendar when the form names none. The person checks it and saves.
pub fn open_new(ui: &AppWindow, mut form: Form) {
    with_calendar(|c| {
        c.editing = None;
        if form.calendar.is_empty() {
            form.calendar = default_calendar(c);
        }
        open_editor(ui, c, &form, None);
    });
}

fn open_editor(ui: &AppWindow, calendar: &mut Calendar, form: &Form, occurrence: Option<CalendarOccurrence>) {
    let data = ui.global::<CalendarData>();
    let writable: Vec<&CalendarInfo> = calendar
        .calendars
        .iter()
        .filter(|c| c.may_write || occurrence.as_ref().is_some_and(|o| o.calendar_id == c.id))
        .collect();
    calendar.choices = writable.iter().map(|c| c.id.clone()).collect();
    let entries: Vec<MenuEntry> =
        writable.iter().map(|c| MenuEntry { label: c.name.clone().into(), ..Default::default() }).collect();
    data.set_ed_calendars(ModelRc::new(VecModel::from(entries)));
    data.set_ed_calendar(calendar.choices.iter().position(|id| *id == form.calendar).unwrap_or(0) as i32);
    data.set_ed_new(occurrence.is_none());
    data.set_ed_title(form.title.clone().into());
    data.set_ed_all_day(form.all_day);
    data.set_ed_start_date(form.start_date.clone().into());
    data.set_ed_start_time(form.start_time.clone().into());
    data.set_ed_end_date(form.end_date.clone().into());
    data.set_ed_end_time(form.end_time.clone().into());
    data.set_ed_repeat(form.repeat as i32);
    data.set_ed_interval(form.interval.clone().into());
    data.set_ed_days(ModelRc::new(VecModel::from(form.days.to_vec())));
    data.set_ed_ends(form.ends as i32);
    data.set_ed_until(form.until.clone().into());
    data.set_ed_count(form.count.clone().into());
    data.set_ed_location(form.location.clone().into());
    data.set_ed_description(form.description.clone().into());
    data.set_ed_error(SharedString::new());
    data.set_ed_busy(false);
    let read_only = occurrence.as_ref().is_some_and(|o| !calendar.may_change(o));
    data.set_ed_read_only(read_only);
    data.set_ed_series(occurrence.as_ref().is_some_and(|o| o.recurrence.is_some()));
    data.set_ed_complex(occurrence.as_ref().is_some_and(|o| o.recurrence.is_some() && !o.recurrence_editable));
    let people: Vec<Participant> = occurrence
        .iter()
        .flat_map(|o| &o.participants)
        .map(|p| {
            let name = if p.name.is_empty() { p.email.clone() } else { p.name.clone() };
            let status = if p.organizer { "organisiert".to_string() } else { answer(p.status).to_string() };
            Participant {
                name: name.into(),
                status: status.into(),
                answered: p.organizer || p.status != Partstat::NeedsAction,
            }
        })
        .collect();
    data.set_ed_people(ModelRc::new(VecModel::from(people)));
    data.set_ed_heading(
        match &occurrence {
            None => "Neuer Termin".to_string(),
            Some(o) if read_only => {
                if o.title.is_empty() {
                    "Termin".into()
                } else {
                    o.title.clone()
                }
            }
            Some(_) => "Termin bearbeiten".to_string(),
        }
        .into(),
    );
    calendar.editing = occurrence;
    data.set_ed_open(true);
}

fn read_form(data: &CalendarData<'_>, calendar: &Calendar) -> Form {
    let days: Vec<bool> = data.get_ed_days().iter().collect();
    Form {
        title: data.get_ed_title().into(),
        all_day: data.get_ed_all_day(),
        start_date: data.get_ed_start_date().into(),
        start_time: data.get_ed_start_time().into(),
        end_date: data.get_ed_end_date().into(),
        end_time: data.get_ed_end_time().into(),
        repeat: data.get_ed_repeat().max(0) as usize,
        interval: data.get_ed_interval().into(),
        days: std::array::from_fn(|i| days.get(i).copied().unwrap_or(false)),
        ends: data.get_ed_ends().max(0) as usize,
        until: data.get_ed_until().into(),
        count: data.get_ed_count().into(),
        calendar: calendar.choices.get(data.get_ed_calendar().max(0) as usize).cloned().unwrap_or_default(),
        location: data.get_ed_location().into(),
        description: data.get_ed_description().into(),
    }
}

/// Puts the calendar's state into the page.
fn show(ui: &AppWindow, calendar: &mut Calendar) {
    let data = ui.global::<CalendarData>();
    data.set_view(calendar.view);
    data.set_title(calendar.title().into());
    data.set_loading(calendar.loading);
    let (cells, selected_cell) = calendar.month();
    data.set_month(ModelRc::new(VecModel::from(cells)));
    let (columns, selected_column) = calendar.week();
    data.set_week(ModelRc::new(VecModel::from(columns)));
    data.set_selected(if calendar.view == 0 { selected_cell } else { selected_column });
    let rows = calendar.agenda_rows();
    let count = rows.len() as i32;
    data.set_agenda(ModelRc::new(VecModel::from(rows)));
    // The event just changed stays selected; another day starts without a selection.
    let day = long_day(&calendar.selected);
    let row = match calendar.changed.take() {
        Some(event) => {
            calendar.agenda.iter().position(|&i| calendar.found[i].event_id == event).map_or(-1, |row| row as i32)
        }
        None if data.get_day_title() != day.as_str() => -1,
        None => data.get_agenda_current().min(count - 1),
    };
    data.set_agenda_current(row);
    data.set_day_title(day.into());
    data.set_is_today(calendar.selected == calendar.today);
    data.set_status(std::mem::take(&mut calendar.said).into());
    let now = chrono::Local::now().naive_local();
    let on_screen = calendar.view == 1 && calendar.week_has(&dates::today_key(now));
    data.set_now_minutes(if on_screen { dates::minutes_of_day(&dates::format_wall(now)) as i32 } else { -1 });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar() -> Calendar {
        let mut calendar = Calendar::demo("2026-12-14".into());
        calendar.ensure_loaded(false);
        calendar
    }

    /// Makes a change against the demo directly and loads again.
    fn run(calendar: &mut Calendar, change: Change) {
        calendar.source.change(change, |_| unreachable!("the demo answers right away")).unwrap().unwrap();
        calendar.ensure_loaded(true);
    }

    fn index(calendar: &Calendar, title: &str, day: &str) -> usize {
        calendar.found.iter().position(|o| o.title == title && o.start.starts_with(day)).unwrap()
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
        let mut calendar = calendar();
        let (cells, selected) = calendar.month();
        // December 2026: Monday Nov 30 to Sunday Jan 3, five weeks.
        assert_eq!(cells.len(), 35);
        assert_eq!(cells[0].key, "2026-11-30");
        assert!(!cells[0].in_month && cells[1].in_month);
        assert_eq!(cells[selected as usize].key, "2026-12-14");
        assert!(cells[selected as usize].today);
        assert!(cells[selected as usize].spoken.contains("Montag, 14. Dezember, heute"));
        assert!(cells[1].chips.iter().any(|c| c.title == "Miete überweisen"));
        assert_eq!(calendar.title(), "Dezember 2026");
        calendar.view = 1;
        assert_eq!(calendar.title(), "14.–20. Dezember 2026");
        calendar.page(2);
        assert_eq!(calendar.title(), "28. Dezember 2026 – 3. Januar 2027");
        // Still December's page; January's days are loaded once the selection gets there.
        calendar.ensure_loaded(false);
        assert_eq!(calendar.loaded.as_ref().unwrap().0, "2026-11-30");
        calendar.page(1);
        calendar.ensure_loaded(false);
        assert_eq!(calendar.loaded.as_ref().unwrap().0, "2026-12-28");
    }

    #[test]
    fn the_week_grid_lays_out_the_days() {
        let mut calendar = calendar();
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
    fn single_events_and_series_move() {
        let mut calendar = calendar();
        let dentist = index(&calendar, "Zahnarzt", "2026-12-15");
        let (change, said) = calendar.shift(dentist, 1, 90).unwrap();
        assert_eq!(said, "Zahnarzt verschoben auf Mittwoch, 16. Dezember, 09:30 Uhr");
        run(&mut calendar, change);
        let dentist = index(&calendar, "Zahnarzt", "2026-12-16");
        assert_eq!(calendar.found[dentist].start, "2026-12-16T09:30:00");
        let (change, said) = calendar.stretch(dentist, -60).unwrap();
        assert_eq!(said, "Zahnarzt endet jetzt um 09:45 Uhr");
        run(&mut calendar, change);
        let dentist = index(&calendar, "Zahnarzt", "2026-12-16");
        assert_eq!(calendar.found[dentist].end, "2026-12-16T09:45:00");
        assert!(calendar.stretch(dentist, -15).is_none());
        // Wednesday's stand-up an hour later moves every day's.
        let standup = index(&calendar, "Daily Stand-up", "2026-12-16");
        let (change, said) = calendar.shift(standup, 0, 60).unwrap();
        assert!(said.starts_with("Serie Daily Stand-up verschoben"));
        run(&mut calendar, change);
        assert_eq!(calendar.found[index(&calendar, "Daily Stand-up", "2026-12-14")].start, "2026-12-14T10:15:00");
        // The holidays can't move.
        calendar.selected = "2026-12-25".into();
        let christmas = index(&calendar, "1. Weihnachtstag", "2026-12-25");
        assert!(calendar.shift(christmas, 1, 0).is_none());
    }

    #[test]
    fn the_agenda_follows_the_selection() {
        let mut calendar = calendar();
        calendar.step(1);
        let rows = calendar.agenda_rows();
        let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["Zahnarzt", "Daily Stand-up", "Kundentermin Lange & Co.", "1:1 mit Mia", "Bouldern"]);
        assert_eq!(rows[0].spoken, "Zahnarzt, 08:00 bis 08:45 Uhr, in Praxis Dr. Berg, Kalender Privat");
        assert!(rows[1].spoken.ends_with("wiederholt sich"));
        assert!(rows[0].movable && rows[1].movable);
        assert_eq!(long_day("2026-12-15"), "Dienstag, 15. Dezember");
    }

    #[test]
    fn dates_and_times_as_typed() {
        assert_eq!(parse_date("14.12.2026", "2026").as_deref(), Some("2026-12-14"));
        assert_eq!(parse_date(" 1.2. ", "2027").as_deref(), Some("2027-02-01"));
        assert_eq!(parse_date("3.1.27", "2026").as_deref(), Some("2027-01-03"));
        assert_eq!(parse_date("2026-02-28", "2026").as_deref(), Some("2026-02-28"));
        assert_eq!(parse_date("30.2.2026", "2026"), None);
        assert_eq!(parse_date("morgen", "2026"), None);
        assert_eq!(parse_time("9").as_deref(), Some("09:00"));
        assert_eq!(parse_time("9:30").as_deref(), Some("09:30"));
        assert_eq!(parse_time("14.05 Uhr").as_deref(), Some("14:05"));
        assert_eq!(parse_time("0930").as_deref(), Some("09:30"));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(short_date("2026-12-14"), "14.12.2026");
    }

    #[test]
    fn the_editor_makes_events() {
        let mut calendar = calendar();
        let mut form = Form::new_on("2026-12-16", "2026-12-14", 600, "demo:home");
        assert_eq!((form.start_time.as_str(), form.end_time.as_str()), ("09:00", "10:00"));
        assert_eq!(form.days, [false, false, true, false, false, false, false]);
        form.title = "Yoga".into();
        form.start_time = "18".into();
        form.end_time = "19:15".into();
        form.repeat = 2;
        form.days = [true, false, true, false, false, false, false];
        form.ends = 2;
        form.count = "4".into();
        let input = form.input("Europe/Berlin").unwrap();
        assert_eq!((input.start.as_str(), input.end.as_str()), ("2026-12-16T18:00:00", "2026-12-16T19:15:00"));
        assert_eq!(input.time_zone.as_deref(), Some("Europe/Berlin"));
        let rule = input.recurrence.clone().unwrap();
        assert_eq!(
            (rule.frequency, rule.by_day.clone(), rule.count),
            (Frequency::Weekly, Some(vec![Weekday::Mo, Weekday::We]), Some(4))
        );
        run(&mut calendar, Change::Create(input));
        calendar.page(1);
        calendar.ensure_loaded(false);
        calendar.selected = "2026-12-01".into();
        calendar.ensure_loaded(false);
        let yoga: Vec<_> =
            calendar.found.iter().filter(|o| o.title == "Yoga").map(|o| o.start.get(..10).unwrap()).collect();
        // Wednesday 16th, Monday 21st, Wednesday 23rd, Monday 28th: four times.
        assert_eq!(yoga, ["2026-12-16", "2026-12-21", "2026-12-23", "2026-12-28"]);
        // Read back into the form, it is the same event.
        let first = calendar.found.iter().find(|o| o.title == "Yoga").unwrap();
        let again = Form::of(first);
        assert_eq!((again.repeat, again.ends, again.count.as_str(), again.days), (2, 2, "4", form.days));
        // What doesn't make sense is said, not saved.
        let mut wrong = form.clone();
        wrong.end_time = "17:00".into();
        assert_eq!(wrong.input("UTC").unwrap_err(), "Das Ende liegt vor dem Beginn.");
        wrong = form.clone();
        wrong.start_date = "30.2.".into();
        assert!(wrong.input("UTC").unwrap_err().starts_with("Den Beginn"));
        // All day: the last day is included.
        let mut trip = form.clone();
        trip.all_day = true;
        trip.repeat = 0;
        trip.end_date = "18.12.2026".into();
        let input = trip.input("UTC").unwrap();
        assert_eq!(
            (input.start.as_str(), input.end.as_str(), input.time_zone),
            ("2026-12-16T00:00:00", "2026-12-19T00:00:00", None)
        );
    }

    #[test]
    fn one_day_of_a_series_or_all_of_it_goes() {
        let mut calendar = calendar();
        let bouldern = calendar.found[index(&calendar, "Bouldern", "2026-12-15")].clone();
        run(&mut calendar, Change::Delete(bouldern.id.clone(), EventDeleteScope::Occurrence));
        let left: Vec<_> =
            calendar.found.iter().filter(|o| o.title == "Bouldern").map(|o| o.start.get(..10).unwrap()).collect();
        assert_eq!(left, ["2026-12-08", "2026-12-22", "2026-12-29"]);
        run(&mut calendar, Change::Delete(bouldern.id, EventDeleteScope::Series));
        assert!(!calendar.found.iter().any(|o| o.title == "Bouldern"));
    }

    #[test]
    fn participants_and_their_answers_reach_the_editor() {
        let calendar = calendar();
        let meeting = &calendar.found[index(&calendar, "Kundentermin Lange & Co.", "2026-12-15")];
        assert!(meeting.participants[0].organizer);
        assert_eq!(answer(meeting.participants[1].status), "vielleicht");
    }
}
