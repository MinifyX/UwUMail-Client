//! Finds dates, times and ranges in plain text, German and English, and resolves them against the
//! day a mail arrived: "morgen 14 Uhr", "am Freitag, 17.10. um 19:30 Uhr", "Oct 6–9",
//! "vom 1. bis 3. November 2026", "10/12/2026 3pm".
//!
//! Rule-based on purpose: small, fast, predictable and without a model reading the mail. Every
//! pattern is linear (no nested quantifiers) and the text is capped, so a mail can't stall the
//! reader. Which of the hits are worth showing is decided in `detect`.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use super::words::text::{ahead, back, collapse_spaces};
use super::words::{DASH, DAY, LB, Lazy, MONTH, RB, Re, WEEKDAY_ANY, WEEKDAY_FULL, YEAR, ZONES, month_of, weekday_of};
use crate::calendar::dates::{DateKey, add_days, date_of, days_in_month, diff_days, weekday as weekday_of_date};

/// More than any real mail says (in bytes); the rest is not looked at.
pub const MAX_TEXT: usize = 100_000;

/// A time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    pub h: u32,
    pub min: u32,
}

/// How a date was written. Decides how much it is trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateKind {
    Iso,
    Textual,
    Numeric,
    /// "17.10" without a closing dot: only with a weekday, a cue word or a time.
    NumericWeak,
    Slash,
    SlashWeak,
    /// heute, morgen, tomorrow …
    RelativeDay,
    /// am Freitag, nächsten Dienstag, next Tuesday …
    Weekday,
}

/// A date the text mentions, resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundDate {
    /// Where in the text (byte offsets), `to` exclusive.
    pub from: usize,
    pub to: usize,
    pub kind: DateKind,
    pub start_date: DateKey,
    /// The last day of a range, inclusive; `None` for a single day.
    pub end_date: Option<DateKey>,
    pub start_time: Option<Clock>,
    pub end_time: Option<Clock>,
    pub time_zone: Option<String>,
    /// The year was written, not inferred.
    pub year_given: bool,
    /// A weekday was written that doesn't fit the date.
    pub weekday_mismatch: bool,
    /// Day and month could be either way round (10/12/2026).
    pub ambiguous: bool,
}

/// How to read 10/12: month first (US) or day first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlashOrder {
    #[serde(rename = "MD")]
    MonthFirst,
    #[serde(rename = "DM")]
    DayFirst,
}

#[derive(Debug, Clone, Copy)]
pub struct ParseOptions<'a> {
    /// When the mail arrived, as a wall time where the reader is. Relative words count from here.
    pub reference: &'a str,
    pub slash_order: SlashOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DatePart {
    y: Option<i64>,
    m: i64,
    d: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    DayFirst,
    MonthFirst,
    Numeric,
    Iso,
    Slash,
    Relative,
}

#[derive(Debug, Clone)]
struct Expr {
    from: usize,
    to: usize,
    kind: DateKind,
    form: Form,
    start: DatePart,
    end: Option<DatePart>,
    weekday: Option<u32>,
    start_time: Option<Clock>,
    end_time: Option<Clock>,
    time_zone: Option<String>,
    ambiguous: bool,
    /// A weak form found its support (weekday, cue word or time).
    supported: bool,
    /// For relative expressions: the resolved day.
    resolved: Option<DateKey>,
    evening: bool,
    /// "this Friday" / "diesen Freitag": on a Friday that is today.
    this_day: bool,
}

fn re(source: &str) -> Re {
    Re::new(source, "iu")
}

static TEXT_DAY_FIRST: Lazy = Lazy::new(|| {
    re(&format!(r"{LB}{DAY}(?:\.|st|nd|rd|th)?\s{{0,3}}(?:of\s{{1,3}})?{}(?:\s{{0,3}},?\s{{0,3}}{YEAR})?", *MONTH))
});
static TEXT_MONTH_FIRST: Lazy = Lazy::new(|| {
    re(&format!(r"{LB}{}\s{{0,3}}{DAY}(?:st|nd|rd|th)?(?![\p{{L}}\d]|[.:]\d)(?:\s{{0,3}},?\s{{0,3}}{YEAR})?", *MONTH))
});
const NOT_AFTER: &str = r"(?<![\p{L}\d.,/:€$£#+])";
static NUMERIC: Lazy = Lazy::new(|| {
    re(&format!(
        r"{NOT_AFTER}{DAY}\.\s?(1[0-2]|0?[1-9])\.(?:\s?{YEAR}|(\d{{2}})(?!\d|\s{{0,2}}(?:uhr|h{RB}|:)))?(?!\d|[.,]\d)"
    ))
});
static NUMERIC_WEAK: Lazy = Lazy::new(|| {
    re(&format!(
        r"{NOT_AFTER}{DAY}\.(1[0-2]|0?[1-9])(?![\d.]|,\d|\s?(?:uhr|h{RB}|%|€|eur|usd|chf|\$|kg|km|mb|gb|cm|mm|m{RB}|l{RB}))"
    ))
});
static ISO: Lazy = Lazy::new(|| {
    re(
        r"(?<![\p{L}\d./_-])((?:19|20)\d{2})-(0[1-9]|1[0-2])-(3[01]|[12]\d|0[1-9])(?:[T ]([01]\d|2[0-3]):([0-5]\d)(?::[0-5]\d(?:\.\d{1,6})?)?(Z)?)?(?![\d-])",
    )
});
static SLASH: Lazy = Lazy::new(|| re(r"(?<![\p{L}\d./:-])(\d{1,2})/(\d{1,2})/((?:19|20)\d{2}|\d{2})(?![\d/]|[.,]\d)"));
static SLASH_WEAK: Lazy = Lazy::new(|| re(r"(?<![\p{L}\d./:-])(\d{1,2})/(\d{1,2})(?![\d/]|[.,]\d|\s?(?:%|€|\$))"));

static WEEKDAY_BEFORE: Lazy =
    Lazy::new(|| re(&format!(r"{LB}{}(?!\p{{L}})\.?\s{{0,2}},?\s{{0,3}}(?:(?:den|der|the)\s{{1,2}})?$", *WEEKDAY_ANY)));
static DAY_BEFORE: Lazy = Lazy::new(|| re(&format!(r"(?<![\p{{L}}\p{{N}}.,/:]){DAY}(\.|st|nd|rd|th)?{DASH}$")));
static DAY_AFTER: Lazy = Lazy::new(|| {
    re(&format!(
        r"^{DASH}{DAY}(?:st|nd|rd|th)?(?![\p{{L}}\d]|[.:]\d|\s{{0,2}}(?:[ap]\.?m|uhr|h{RB}))(?:\s{{0,3}},?\s{{0,3}}{YEAR})?"
    ))
});
/// "zwischen Mi. 22. und Do. 23. Januar": the first day of a range written with "und".
static BETWEEN_DAY_BEFORE: Lazy = Lazy::new(|| {
    let weekday = &*WEEKDAY_ANY;
    re(&format!(
        r"(?<![\p{{L}}])(?:zwischen|zw\.|between)\s{{1,3}}(?:{weekday}\.?,?\s{{1,3}})?{DAY}(?:\.|st|nd|rd|th)?\s{{1,3}}(?:und|and)\s{{1,3}}(?:{weekday}\.?,?\s{{1,3}})?$"
    ))
});
/// Words that make a weak date ("am 17.10") count.
static CUE_BEFORE: Lazy = Lazy::new(|| {
    re(
        r"(?<![\p{L}])(am|vom|bis|ab|zum|seit|den|dem|on|from|until|till|by|due|wann|when|datum|date|termin)\s{0,2}:?\s{1,3}$",
    )
});
static RANGE_BETWEEN: Lazy = Lazy::new(|| re(&format!("^{DASH}$")));
/// "zwischen Fr. 31. Januar und Fr. 7. Februar": "und" joins two dates only after "zwischen".
static RANGE_AND: Lazy = Lazy::new(|| re(r"^\s{1,3}(?:und|and)\s{1,3}$"));
static BETWEEN_BEFORE: Lazy = Lazy::new(|| re(r"(?<![\p{L}])(?:zwischen|zw\.|between)\s{1,3}$"));

static REL_DAY: Lazy = Lazy::new(|| {
    re(&format!(
        r"{LB}(übermorgen|uebermorgen|morgen|heute|today|tonight|tomorrow|(?:the\s{{1,3}})?day\s{{1,3}}after\s{{1,3}}tomorrow){RB}(?:\s{{1,3}}(abend|abends|früh|morgen|vormittag|nachmittag|mittag|nacht|evening|morning|afternoon|night))?"
    ))
});
static REL_WEEKDAY: Lazy = Lazy::new(|| {
    re(&format!(
        r"{LB}(?:(?:am|on)\s{{1,3}}(?=nächst|naechst|kommend|next|coming))?(?:(nächsten|nächste|nächster|naechsten|kommenden|kommende|diesen|dieser|diese|am|next|this\s{{1,3}}coming|this|coming|on)\s{{1,3}})?{}{RB}(?:\s{{1,3}}(abend|abends|früh|morgen|vormittag|nachmittag|mittag|nacht|evening|morning|afternoon|night))?",
        *WEEKDAY_FULL
    ))
});
/// Where "morgen" is the morning or a greeting, or a weekday means every week or the past.
static REL_BLOCKED_BEFORE: Lazy = Lazy::new(|| {
    re(
        r"(?<![\p{L}])(guten|good|am|jeden|jede|every|each|den|dem|von|seit|since|gestern|vorgestern|letzten|letzte|vergangenen|last|past|previous|black|cyber|giving|holy)\s{1,3}$",
    )
});
static EVENING_WORDS: Lazy = Lazy::new(|| re(r"^(abend|abends|nachmittag|nacht|evening|afternoon|night|tonight)$"));

// Times, read at one position (sticky).
static T_AMPM: Lazy = Lazy::new(|| Re::new(r"(1[0-2]|0?[1-9])(?:[:.]([0-5]\d))?\s?([ap])\.?\s?m\.?(?!\p{L})", "iuy"));
static T_H24: Lazy = Lazy::new(|| Re::new(r"([01]?\d|2[0-3])(?:[:.]([0-5]\d))?\s?(?:uhr|h)(?!\p{L})", "iuy"));
static T_COLON: Lazy = Lazy::new(|| Re::new(r"([01]?\d|2[0-3]):([0-5]\d)(?!\d|:\d)", "uy"));
static T_WORD: Lazy = Lazy::new(|| Re::new(r"(noon|midday|midnight|mitternacht)(?!\p{L})", "iuy"));
/// "10.00" without "Uhr": a time only in a range or after "um", "von", "zwischen" … like a lone hour.
static T_DOTTED: Lazy = Lazy::new(|| {
    Re::new(
        r"([01]?\d|2[0-3])\.([0-5]\d)(?![\d.,]|\s?(?:%|€|\$|eur|usd|chf|kg|km|mb|gb|cm|mm|m(?!\p{L})|l(?!\p{L})|v(?!\p{L})|prozent))",
        "iuy",
    )
});
static T_BARE: Lazy = Lazy::new(|| {
    Re::new(
        r"([01]?\d|2[0-3])(?![\d:.,]|\s?(?:%|€|\$|eur|min|std|stunden|hours?|tage?|days?|jahre?|years?|personen|people|leute|x(?!\p{L})|mal|times|euro|dollar|punkte|points|stück|pcs|°|\/))",
        "iuy",
    )
});
static T_DASH: Lazy = Lazy::new(|| Re::new(r"\s{0,3}(?:[-–—‐‑]|bis|to|until|till)\s{0,3}", "iuy"));
/// After "zwischen"/"between", "und"/"and" ends the range too.
static T_DASH_BETWEEN: Lazy = Lazy::new(|| Re::new(r"\s{0,3}(?:[-–—‐‑]|bis|to|until|till|und|and)\s{0,3}", "iuy"));
/// German hours as words, for "halb drei", "Viertel nach zehn", "elf Uhr".
const HOUR_WORDS: &[(&str, u32)] = &[
    ("eins", 1),
    ("ein", 1),
    ("zwei", 2),
    ("drei", 3),
    ("vier", 4),
    ("fünf", 5),
    ("fuenf", 5),
    ("sechs", 6),
    ("sieben", 7),
    ("acht", 8),
    ("neun", 9),
    ("zehn", 10),
    ("elf", 11),
    ("zwölf", 12),
    ("zwoelf", 12),
];
const HOUR_WORD: &str =
    "(zwölf|zwoelf|sieben|sechs|fünf|fuenf|eins|zwei|drei|vier|acht|neun|zehn|elf|ein|1[0-2]|0?[1-9])";
/// "halb drei", "Viertel nach zehn", "Viertel vor acht", "dreiviertel acht".
static T_GERMAN: Lazy = Lazy::new(|| {
    Re::new(
        &format!(
            r"(?:(halb)|(viertel\s{{1,2}}nach)|(viertel\s{{1,2}}vor|dreiviertel|drei\s?viertel))\s{{1,2}}{HOUR_WORD}(?:\s{{0,2}}uhr)?(?!\p{{L}})"
        ),
        "iuy",
    )
});
/// "drei Uhr", "elf Uhr".
static T_HOUR_WORD: Lazy = Lazy::new(|| {
    Re::new(
        r"(zwölf|zwoelf|sieben|sechs|fünf|fuenf|eins|zwei|drei|vier|acht|neun|zehn|elf|ein)\s{1,2}uhr(?!\p{L})",
        "iuy",
    )
});
/// Words after a time that say which half of the day: "drei Uhr nachmittags", "8 Uhr morgens".
static T_DAYPART: Lazy = Lazy::new(|| {
    Re::new(
        r"\s{0,2}(nachmittags|abends|nachts|morgens|vormittags|früh|mittags|in\s{1,2}the\s{1,2}(?:morning|afternoon|evening)|at\s{1,2}night)(?!\p{L})",
        "iuy",
    )
});
/// The academic quarter: "14 Uhr c.t." starts at 14:15, "s.t." on the hour.
static T_ACADEMIC: Lazy = Lazy::new(|| Re::new(r"\s{0,2}([cs])\.\s?t\.?(?!\p{L})", "iuy"));
static T_ZONE: Lazy = Lazy::new(|| {
    Re::new(r"\s{0,2}\(?(MESZ|MEZ|CEST|CET|UTC|GMT|BST|EST|EDT|ET|CST|CDT|CT|MST|MDT|PST|PDT|PT)\)?(?!\p{L})", "uy")
});
/// What may stand between a date and its time: a label on the next line, the time alone on the
/// next line ("Samstag, 17. Oktober<br>10:00 – 16:00 Uhr"), or a comma and a word. Groups 1 to 3:
/// a word that lets a bare hour count.
static TIME_AFTER: Lazy = Lazy::new(|| {
    Re::new(
        r"(?:[ \t]{0,3}\n\s{0,3}(uhrzeit|zeitfenster|lieferzeitfenster|zeitraum|zeit|time|time slot|beginn|start|einlass|doors)[ \t]{0,2}:[ \t]{0,3}(?:(?:um|ab|von|zwischen|zw\.|from|at|between)[ \t]{1,3})?|[ \t]{0,3}\n[ \t]{0,3}(?=\d{1,2}(?:[:.]\d{2}|\s?(?:uhr|[ap]\.?m)))|[ \t]{0,3}\n[ \t]{0,3}(zwischen|zw\.|between|von|from|ab|um|at)[ \t]{1,3}(?=\d)|[ \t]{0,3}[,|·•@/–—-]?[ \t]{0,3}(?:(um|ab|at|from|von|gegen|jeweils|zwischen|zw\.|between|in der zeit (?:von|zwischen)|ca\.?|circa|starting at|beginning at|beginnt um|beginn(?:t)?|starts? at|starts?|einlass(?: ab| um)?|doors(?: open)?(?: at)?)[: \t]{1,3})?)",
        "iuy",
    )
});
static TIME_BEFORE_GAP: Lazy = Lazy::new(|| re(r"^\s{0,3},?\s{0,3}(?:(?:am|on|den|dem|,)\s{1,3}){0,2}$"));
static BARE_OK_BEFORE: Lazy =
    Lazy::new(|| re(r"(?<![\p{L}])(um|at|ab|gegen|von|from|zwischen|zw\.|between|ca\.?|circa)\s{1,3}$"));
/// Right before a time: "zwischen 10 und 12".
static BETWEEN_AT: Lazy = Lazy::new(|| re(r"(?<![\p{L}])(?:zwischen|zw\.|between)\s{1,3}$"));
static KEYWORD_BEFORE: Lazy = Lazy::new(|| re(r"(?<![\p{L}])(um|at|ab|gegen|von|from|zwischen|zw\.|between)\s{1,3}$"));
static NIGHT: Lazy = Lazy::new(|| re("nacht|night"));
static MIDNIGHT: Lazy = Lazy::new(|| re("^(midnight|mitternacht)$"));
static NEXT_MODIFIER: Lazy = Lazy::new(|| Re::new("^(nächste|naechste|kommende|next|coming|this coming)", "u"));
static THIS_MODIFIER: Lazy = Lazy::new(|| Re::new("^(this|diese)", "u"));

#[derive(Debug, Clone, Copy)]
struct ClockHit {
    clock: Clock,
    end: usize,
    /// `Some(true)` for p.m., `Some(false)` for a.m.
    meridiem: Option<bool>,
    bare: bool,
    /// Said in words ("halb drei"): the hour may mean the afternoon.
    spoken: bool,
}

fn int(text: &str) -> i64 {
    text.parse().unwrap_or(0)
}

fn clock(h: i64, min: i64) -> Clock {
    Clock { h: h.max(0) as u32, min: min.max(0) as u32 }
}

fn hour_word(word: &str) -> Option<u32> {
    let word = word.to_lowercase();
    HOUR_WORDS.iter().find(|(name, _)| *name == word).map(|(_, hour)| *hour)
}

fn clock_at(text: &str, at: usize, allow_bare: bool) -> Option<ClockHit> {
    let plain = |clock, end, bare| ClockHit { clock, end, meridiem: None, bare, spoken: false };
    if let Some(m) = T_AMPM.sticky(text, at) {
        let hour = int(m.group_or_empty(1)) % 12;
        let pm = m.group_or_empty(3).eq_ignore_ascii_case("p");
        return Some(ClockHit {
            clock: clock(hour + if pm { 12 } else { 0 }, int(m.group_or_empty(2))),
            end: m.end(),
            meridiem: Some(pm),
            bare: false,
            spoken: false,
        });
    }
    if let Some(m) = T_H24.sticky(text, at).or_else(|| T_COLON.sticky(text, at)) {
        return Some(plain(clock(int(m.group_or_empty(1)), int(m.group_or_empty(2))), m.end(), false));
    }
    if let Some(m) = T_GERMAN.sticky(text, at) {
        let word = m.group_or_empty(4);
        let named = hour_word(word).map_or_else(|| int(word), i64::from);
        // "halb drei" is half past two; without "morgens" an afternoon, as appointments mostly are.
        let mut hour = if m.group(1).is_some() || m.group(3).is_some() { named - 1 } else { named };
        if hour == 0 {
            hour = 12;
        }
        let min = if m.group(1).is_some() {
            30
        } else if m.group(2).is_some() {
            15
        } else {
            45
        };
        return Some(ClockHit { clock: clock(hour, min), end: m.end(), meridiem: None, bare: false, spoken: true });
    }
    if let Some(m) = T_HOUR_WORD.sticky(text, at) {
        let hour = hour_word(m.group_or_empty(1)).unwrap_or(0);
        return Some(ClockHit {
            clock: Clock { h: hour, min: 0 },
            end: m.end(),
            meridiem: None,
            bare: false,
            spoken: true,
        });
    }
    if let Some(m) = T_WORD.sticky(text, at) {
        let midnight = MIDNIGHT.test(m.group_or_empty(1));
        return Some(plain(Clock { h: if midnight { 0 } else { 12 }, min: 0 }, m.end(), false));
    }
    if !allow_bare {
        return None;
    }
    if let Some(m) = T_DOTTED.sticky(text, at) {
        return Some(plain(clock(int(m.group_or_empty(1)), int(m.group_or_empty(2))), m.end(), true));
    }
    T_BARE.sticky(text, at).map(|m| plain(clock(int(m.group_or_empty(1)), 0), m.end(), true))
}

/// A time or time range in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRange {
    pub from: usize,
    pub to: usize,
    pub start: Clock,
    pub end: Option<Clock>,
    pub time_zone: Option<String>,
    /// A lone number ("um 8"): an evening word may still move it to the afternoon.
    pub bare: bool,
}

/// How long a daypart word after a time is, and whether it means later in the day
/// (`Some(true)`), the morning (`Some(false)`) or neither. `None` when none follows.
fn daypart_at(text: &str, at: usize) -> Option<(usize, Option<bool>)> {
    let m = T_DAYPART.sticky(text, at)?;
    let word = collapse_spaces(&m.group_or_empty(1).to_lowercase());
    let later = match word.as_str() {
        "nachmittags" | "abends" | "nachts" | "in the afternoon" | "in the evening" | "at night" => Some(true),
        "morgens" | "vormittags" | "früh" | "in the morning" => Some(false),
        _ => None,
    };
    Some((m.end() - m.start(), later))
}

fn to_afternoon(clock: Clock) -> Clock {
    if clock.h < 12 { Clock { h: clock.h + 12, min: clock.min } } else { clock }
}

/// "19:30", "14–16 Uhr", "3-5pm", "von 14 bis 16 Uhr" (from the number on), "zwischen 10 und 12",
/// "halb drei", "14 Uhr c.t.", with a zone. `at` is a byte offset; `bare_ok` lets a lone number
/// count.
pub fn time_range_at(text: &str, at: usize, bare_ok: bool) -> Option<TimeRange> {
    let between = BETWEEN_AT.test(&text[back(text, at, 12)..at]);
    let first = clock_at(text, at, true)?;
    let mut end = first.end;
    let mut second = None;
    let dash = if between { T_DASH_BETWEEN.sticky(text, end) } else { T_DASH.sticky(text, end) };
    if let Some(dash) = dash.filter(|dash| dash.end() > dash.start()) {
        // "von 10 bis 12", "zwischen 10 und 12": a second lone number counts once the first was asked for.
        second = clock_at(text, dash.end(), !first.bare || bare_ok || between);
        // "10 bis 12 Minuten" is no time at all.
        if second.is_some_and(|second| first.bare && second.bare && !(bare_ok || between)) {
            second = None;
        }
    }
    if let Some(second) = second {
        end = second.end;
    }
    if first.bare && second.is_none() && !bare_ok {
        return None;
    }
    let mut start = first.clock;
    let mut last = second.map(|second| second.clock);
    if let Some(second) = second
        && first.meridiem.is_none()
        && second.meridiem == Some(true)
        && start.h < 12
        && start.h + 12 <= second.clock.h
    {
        // "3-5pm", "11-1pm": the first end takes the afternoon when it still comes first.
        start.h += 12;
    }
    if let Some(academic) = T_ACADEMIC.sticky(text, end) {
        if academic.group_or_empty(1).eq_ignore_ascii_case("c") {
            let minutes = start.h * 60 + start.min + 15;
            start = Clock { h: (minutes / 60) % 24, min: minutes % 60 };
        }
        end = academic.end();
    }
    let daypart = daypart_at(text, end);
    if let Some((length, _)) = daypart {
        end += length;
    }
    let spoken = first.spoken || second.is_some_and(|second| second.spoken);
    let later = daypart.and_then(|(_, later)| later);
    if later == Some(true) && first.meridiem.is_none() {
        // "um 7 Uhr abends", "11 Uhr nachts" (but "2 Uhr nachts" stays at night).
        let length = daypart.map_or(0, |(length, _)| length);
        let night = NIGHT.test(&text[end - length..end]);
        if !(night && start.h < 5) {
            start = to_afternoon(start);
        }
        if let Some(clock) = last
            && second.is_some_and(|second| second.meridiem.is_none())
            && clock.h < 12
            && clock.h + 12 > start.h
        {
            last = Some(to_afternoon(clock));
        }
    } else if spoken && later != Some(false) && first.meridiem.is_none() && (1..=7).contains(&start.h) {
        // "halb drei", "Viertel vor acht": spoken hours up to seven are the afternoon or evening.
        start = to_afternoon(start);
        if let Some(clock) = last
            && clock.h < 12
            && clock.h + 12 > start.h
        {
            last = Some(to_afternoon(clock));
        }
    }
    let mut time_zone = None;
    if let Some(zone) = T_ZONE.sticky(text, end) {
        time_zone = ZONES.get(zone.group_or_empty(1)).map(|zone| zone.to_string());
        end = zone.end();
    }
    Some(TimeRange { from: at, to: end, start, end: last, time_zone, bare: first.bare && second.is_none() })
}

/// The character right before `index`.
fn char_before(text: &str, index: usize) -> Option<char> {
    text[..index].chars().next_back()
}

fn is_time_start(text: &str, index: usize) -> bool {
    if !text.as_bytes()[index].is_ascii_digit() {
        return false;
    }
    match char_before(text, index) {
        None => true,
        Some(c) => !(is_letter(c) || is_number(c) || matches!(c, '.' | ',' | ':' | '/')),
    }
}

/// `\p{L}`.
pub(crate) fn is_letter(c: char) -> bool {
    static LETTER: LazyLock<Re> = LazyLock::new(|| Re::new(r"^\p{L}$", "u"));
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    LETTER.test(c.encode_utf8(&mut [0; 4]))
}

/// `\p{N}`.
fn is_number(c: char) -> bool {
    static NUMBER: LazyLock<Re> = LazyLock::new(|| Re::new(r"^\p{N}$", "u"));
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    NUMBER.test(c.encode_utf8(&mut [0; 4]))
}

/// Every time in the text that stands on its own; a lone number only after "um", "at" …
fn all_times(text: &str) -> Vec<TimeRange> {
    let mut found = Vec::new();
    let mut index = 0;
    while index < text.len() {
        if text.is_char_boundary(index) && is_time_start(text, index) {
            let bare_ok = BARE_OK_BEFORE.test(&text[back(text, index, 10)..index]);
            if let Some(range) = time_range_at(text, index, bare_ok) {
                index = range.to;
                found.push(range);
                continue;
            }
        }
        index += 1;
    }
    found
}

fn date_key(y: i64, m: i64, d: i64) -> Option<DateKey> {
    if !(1..=12).contains(&m) || d < 1 || !(1900..=2199).contains(&y) || d > days_in_month(y, m) {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

fn full_year(value: Option<&str>) -> Option<i64> {
    let value = value.filter(|value| !value.is_empty())?;
    let year = int(value);
    Some(if value.len() == 2 { 2000 + year } else { year })
}

fn expr(from: usize, to: usize, kind: DateKind, form: Form, start: DatePart) -> Expr {
    Expr {
        from,
        to,
        kind,
        form,
        start,
        end: None,
        weekday: None,
        start_time: None,
        end_time: None,
        time_zone: None,
        ambiguous: false,
        supported: kind != DateKind::NumericWeak && kind != DateKind::SlashWeak,
        resolved: None,
        evening: false,
        this_day: false,
    }
}

fn atoms(text: &str, slash_order: SlashOrder) -> Vec<Expr> {
    let mut found = Vec::new();
    for m in TEXT_DAY_FIRST.all(text) {
        let part = DatePart {
            y: full_year(m.group(3)),
            m: i64::from(month_of(m.group_or_empty(2))),
            d: int(m.group_or_empty(1)),
        };
        found.push(expr(m.start(), m.end(), DateKind::Textual, Form::DayFirst, part));
    }
    for m in TEXT_MONTH_FIRST.all(text) {
        let part = DatePart {
            y: full_year(m.group(3)),
            m: i64::from(month_of(m.group_or_empty(1))),
            d: int(m.group_or_empty(2)),
        };
        found.push(expr(m.start(), m.end(), DateKind::Textual, Form::MonthFirst, part));
    }
    for m in NUMERIC.all(text) {
        let part = DatePart {
            y: full_year(m.group(3).or(m.group(4))),
            m: int(m.group_or_empty(2)),
            d: int(m.group_or_empty(1)),
        };
        found.push(expr(m.start(), m.end(), DateKind::Numeric, Form::Numeric, part));
    }
    for m in NUMERIC_WEAK.all(text) {
        let part = DatePart { y: None, m: int(m.group_or_empty(2)), d: int(m.group_or_empty(1)) };
        found.push(expr(m.start(), m.end(), DateKind::NumericWeak, Form::Numeric, part));
    }
    for m in ISO.all(text) {
        let part =
            DatePart { y: Some(int(m.group_or_empty(1))), m: int(m.group_or_empty(2)), d: int(m.group_or_empty(3)) };
        let mut iso = expr(m.start(), m.end(), DateKind::Iso, Form::Iso, part);
        if m.group(4).is_some() {
            iso.start_time = Some(clock(int(m.group_or_empty(4)), int(m.group_or_empty(5))));
            iso.time_zone = m.group(6).map(|_| "Etc/UTC".to_string());
        }
        found.push(iso);
    }
    for (regex, weak) in [(&*SLASH, false), (&*SLASH_WEAK, true)] {
        for m in regex.all(text) {
            let a = int(m.group_or_empty(1));
            let b = int(m.group_or_empty(2));
            if a < 1 || b < 1 || (a > 12 && b > 12) {
                continue;
            }
            let month_first = if a > 12 {
                false
            } else if b > 12 {
                true
            } else {
                slash_order == SlashOrder::MonthFirst
            };
            let part = DatePart {
                y: if weak { None } else { full_year(m.group(3)) },
                m: if month_first { a } else { b },
                d: if month_first { b } else { a },
            };
            let kind = if weak { DateKind::SlashWeak } else { DateKind::Slash };
            let mut slash = expr(m.start(), m.end(), kind, Form::Slash, part);
            slash.ambiguous = a <= 12 && b <= 12 && a != b;
            found.push(slash);
        }
    }

    // The earliest, then the longest; whatever overlaps a kept one goes.
    found.sort_by(|a, b| a.from.cmp(&b.from).then((b.to - b.from).cmp(&(a.to - a.from))));
    let mut kept: Vec<Expr> = Vec::new();
    for expr in found {
        if kept.last().is_some_and(|last| expr.from < last.to) {
            continue;
        }
        kept.push(expr);
    }
    kept
}

/// Slash dates that can only be read one way tell how the others in the same mail are meant.
pub fn slash_order_of(text: &str, fallback: SlashOrder) -> SlashOrder {
    for m in SLASH.all(text) {
        let a = int(m.group_or_empty(1));
        let b = int(m.group_or_empty(2));
        if a > 12 && b <= 12 {
            return SlashOrder::DayFirst;
        }
        if b > 12 && a <= 12 {
            return SlashOrder::MonthFirst;
        }
    }
    fallback
}

/// The day before a range's end: in the month before when it is the larger number.
fn range_start(day: i64, end: DatePart) -> DatePart {
    let DatePart { mut y, mut m, .. } = end;
    if day > end.d {
        m -= 1;
        if m == 0 {
            m = 12;
            y = y.map(|y| y - 1);
        }
    }
    DatePart { y, m, d: day }
}

/// Weekday in front, a first day in front ("6.–9. Okt"), a last day behind ("Oct 6–9").
fn extend(text: &str, exprs: &mut [Expr]) {
    for index in 0..exprs.len() {
        let previous_end = if index > 0 { exprs[index - 1].to } else { 0 };
        let next_from = exprs.get(index + 1).map(|next| next.from);
        let expr = &mut exprs[index];
        let window = |expr: &Expr, count: usize| back(text, expr.from, count).max(previous_end).min(expr.from);
        if expr.form == Form::DayFirst || expr.form == Form::Numeric {
            let wide_start = window(expr, 44);
            let between = BETWEEN_DAY_BEFORE.exec(&text[wide_start..expr.from]);
            let before_start = window(expr, 16);
            let day_before = if between.is_some() { None } else { DAY_BEFORE.exec(&text[before_start..expr.from]) };
            if let Some(between) = between {
                let day = int(between.group_or_empty(2));
                if day != expr.start.d {
                    expr.end = Some(expr.start);
                    expr.start = range_start(day, expr.start);
                    expr.from = wide_start + between.start();
                    expr.supported = true;
                    continue;
                }
            }
            // The German way ("6.–9.10.") needs its dot; "6–9 October" goes without.
            if let Some(m) = day_before
                && (expr.form == Form::DayFirst || m.group(2) == Some("."))
            {
                let day = int(m.group_or_empty(1));
                if day != expr.start.d {
                    expr.end = Some(expr.start);
                    expr.start = range_start(day, expr.start);
                    expr.from = before_start + m.start();
                    expr.supported = true;
                }
            }
        }
        if expr.form == Form::MonthFirst && expr.start.y.is_none() && expr.end.is_none() {
            let limit = next_from.unwrap_or(text.len()).min(ahead(text, expr.to, 24)).max(expr.to);
            if let Some(m) = DAY_AFTER.exec(&text[expr.to..limit])
                && int(m.group_or_empty(1)) > expr.start.d
            {
                let year = full_year(m.group(2));
                expr.end = Some(DatePart { y: year, m: expr.start.m, d: int(m.group_or_empty(1)) });
                if year.is_some() {
                    expr.start.y = year;
                }
                expr.to += m.end();
            }
        }
        let before_start = window(expr, 24);
        if let Some(m) = WEEKDAY_BEFORE.exec(&text[before_start..expr.from])
            && let Some(day) = weekday_of(m.group_or_empty(1))
        {
            expr.weekday = Some(day);
            expr.from = before_start + m.start();
            expr.supported = true;
        }
        if !expr.supported && CUE_BEFORE.test(&text[window(expr, 16)..expr.from]) {
            expr.supported = true;
        }
    }
}

/// Puts times next to their dates: behind first ("17.10. um 19:30"), else in front
/// ("19 Uhr am Freitag").
fn attach_times(text: &str, exprs: &mut [Expr], times: &[TimeRange]) {
    // Times inside a date (an ISO one brings its own) don't count on their own.
    let free: Vec<&TimeRange> =
        times.iter().filter(|time| !exprs.iter().any(|expr| time.from < expr.to && time.to > expr.from)).collect();
    let mut used = vec![false; free.len()];
    for index in 0..exprs.len() {
        let limit = exprs.get(index + 1).map_or(text.len(), |next| next.from);
        let previous_end = if index > 0 { exprs[index - 1].to } else { 0 };
        let expr = &mut exprs[index];
        if expr.start_time.is_some() {
            // An ISO date brings its own start: "2026-10-03 10:00–12:00", "2026-09-29 07:14 UTC".
            let second = T_DASH
                .sticky(text, expr.to)
                .filter(|tail| tail.end() > tail.start())
                .and_then(|tail| clock_at(text, tail.end(), false));
            if let Some(second) = second.filter(|second| second.end <= limit) {
                expr.end_time = Some(second.clock);
                expr.to = second.end;
            }
            if let Some(zone) = T_ZONE.sticky(text, expr.to).filter(|zone| zone.end() <= limit) {
                if let Some(name) = ZONES.get(zone.group_or_empty(1)) {
                    expr.time_zone = Some(name.to_string());
                }
                expr.to = zone.end();
            }
            continue;
        }
        let gap = TIME_AFTER.sticky(text, expr.to);
        let at = gap.as_ref().map_or(expr.to, |gap| gap.end());
        if at < limit {
            let bare_ok = gap.as_ref().is_some_and(|gap| {
                [1, 2, 3].iter().any(|group| gap.group(*group).is_some_and(|word| !word.is_empty()))
            });
            let known = (0..free.len()).find(|&index| free[index].from == at && !used[index]);
            let time = match known {
                Some(index) => Some(free[index].clone()),
                None => time_range_at(text, at, bare_ok),
            };
            if let Some(time) = time.filter(|time| time.to <= limit) {
                if let Some(index) = known {
                    used[index] = true;
                }
                set_time(expr, &time);
                expr.to = time.to;
                continue;
            }
        }
        let before = (0..free.len())
            .rev()
            .find(|&index| free[index].to <= expr.from && free[index].from >= previous_end && !used[index]);
        if let Some(index) = before {
            let time = free[index];
            let gap = &text[time.to..expr.from];
            if gap.chars().count() <= 14 && TIME_BEFORE_GAP.test(gap) {
                used[index] = true;
                set_time(expr, time);
                // "um 19 Uhr am Freitag": the whole phrase is the hit.
                let keyword = KEYWORD_BEFORE.exec(&text[previous_end..time.from]);
                expr.from = keyword.map_or(time.from, |keyword| previous_end + keyword.start());
            }
        }
    }
}

fn set_time(expr: &mut Expr, time: &TimeRange) {
    let mut start = time.start;
    let mut end = time.end;
    // "heute Abend um 8", "tonight at 8": the evening, not the morning.
    if expr.evening && time.bare && start.h < 12 {
        start.h += 12;
    }
    if let Some(clock) = end
        && expr.evening
        && clock.h < 12
        && clock.h + 12 > start.h
    {
        end = Some(Clock { h: clock.h + 12, min: clock.min });
    }
    expr.start_time = Some(start);
    expr.end_time = end;
    if time.time_zone.is_some() {
        expr.time_zone.clone_from(&time.time_zone);
    }
    expr.supported = true;
}

/// "17.10. 19 Uhr – 18.10. 2 Uhr", "30. Okt. – 2. Nov.", "Dec 28, 2026 – Jan 2, 2027".
fn merge_ranges(text: &str, exprs: Vec<Expr>) -> Vec<Expr> {
    let mut merged: Vec<Expr> = Vec::new();
    for expr in exprs {
        if let Some(last) = merged.last_mut()
            && last.end.is_none()
            && expr.end.is_none()
            && last.form != Form::Relative
            && expr.form != Form::Relative
            && last.to <= expr.from
            && (RANGE_BETWEEN.test(&text[last.to..expr.from])
                || (RANGE_AND.test(&text[last.to..expr.from])
                    && BETWEEN_BEFORE.test(&text[back(text, last.from, 12)..last.from])))
        {
            last.end = Some(expr.start);
            last.to = expr.to;
            last.supported |= expr.supported;
            // "Fri, Aug 28 7:00 PM – Sat, Aug 29 2:00 AM CEST": the zone at the end counts for both.
            if last.time_zone.is_none() {
                last.time_zone = expr.time_zone.clone();
            }
            if last.start_time.is_some() && expr.start_time.is_some() {
                last.end_time = expr.start_time;
            } else if last.start_time.is_none() && expr.start_time.is_some() {
                last.start_time = expr.start_time;
                last.end_time = expr.end_time;
            }
            continue;
        }
        merged.push(expr);
    }
    merged
}

fn overlaps_any(from: usize, to: usize, exprs: &[Expr]) -> bool {
    exprs.iter().any(|expr| from < expr.to && to > expr.from)
}

/// "morgen 14 Uhr", "tomorrow at 3pm", "am Freitag", "nächsten Dienstag um 10".
fn relatives(text: &str, exprs: &[Expr], reference: &str) -> Vec<Expr> {
    let mut found = Vec::new();
    let blocked = |index: usize| REL_BLOCKED_BEFORE.test(&text[back(text, index, 14)..index]);

    for m in REL_DAY.all(text) {
        let (from, to) = (m.start(), m.end());
        if overlaps_any(from, to, exprs) || blocked(from) {
            continue;
        }
        let word = collapse_spaces(&m.group_or_empty(1).to_lowercase());
        let offset = if matches!(word.as_str(), "heute" | "today" | "tonight") {
            0
        } else if ["über", "ueber", "after"].iter().any(|part| word.contains(part)) {
            2
        } else {
            1
        };
        let part = match m.group(2) {
            Some(part) => part.to_lowercase(),
            None if word == "tonight" => "tonight".into(),
            None => String::new(),
        };
        found.push(relative(from, to, DateKind::RelativeDay, add_days(reference, offset), EVENING_WORDS.test(&part)));
    }

    for m in REL_WEEKDAY.all(text) {
        let (from, to) = (m.start(), m.end());
        if overlaps_any(from, to, exprs) || blocked(from) {
            continue;
        }
        let modifier = collapse_spaces(&m.group_or_empty(1).to_lowercase());
        let Some(target) = weekday_of(m.group_or_empty(2)) else { continue };
        let mut offset = (i64::from(target) - i64::from(weekday_of_date(reference)) + 7) % 7;
        let next = NEXT_MODIFIER.test(&modifier);
        let mut expr =
            relative(from, to, DateKind::Weekday, reference.to_string(), EVENING_WORDS.test(m.group_or_empty(3)));
        expr.weekday = Some(target);
        // "on Monday" alone is mostly news ("Apple said on Monday"); with a time it's a plan.
        expr.supported = !modifier.is_empty() && modifier != "on";
        // "this Friday" on a Friday is today; "am Freitag" on a Friday usually the next one, unless
        // a time says otherwise (decided once the times are attached).
        if offset == 0 && next {
            offset = 7;
        }
        expr.resolved = Some(add_days(reference, offset));
        expr.this_day = THIS_MODIFIER.test(&modifier);
        found.push(expr);
    }
    found.sort_by_key(|expr| expr.from);
    found
}

fn relative(from: usize, to: usize, kind: DateKind, day: DateKey, evening: bool) -> Expr {
    let part = |range: std::ops::Range<usize>| day.get(range).map_or(0, int);
    let start = DatePart { y: Some(part(0..4)), m: part(5..7), d: part(8..10) };
    let mut expr = expr(from, to, kind, Form::Relative, start);
    expr.supported = false;
    expr.resolved = Some(day);
    expr.evening = evening;
    expr
}

/// The year a date without one most likely means: the next time it comes after the mail, give or
/// take. The key and whether a written weekday doesn't fit it.
fn resolve(part: DatePart, reference: &str, weekday: Option<u32>) -> Option<(DateKey, bool)> {
    let fits = |key: &str| weekday.is_none_or(|day| weekday_of_date(key) == day);
    if let Some(y) = part.y {
        let key = date_key(y, part.m, part.d)?;
        let mismatch = !fits(&key);
        return Some((key, mismatch));
    }
    let year = reference.get(..4).map_or(0, int);
    // Up to two months back still means this year (something that just happened or is running).
    let upcoming: Vec<DateKey> = [year - 1, year, year + 1, year + 2]
        .into_iter()
        .filter_map(|y| date_key(y, part.m, part.d))
        .filter(|key| diff_days(reference, key) >= -60)
        .collect();
    if weekday.is_some()
        && let Some(fitting) = upcoming.iter().find(|key| fits(key) && diff_days(reference, key) <= 400)
    {
        return Some((fitting.clone(), false));
    }
    let key = upcoming.into_iter().next()?;
    let mismatch = !fits(&key);
    Some((key, mismatch))
}

/// Every date the text mentions, resolved against the mail's arrival. Unsorted by worth.
pub fn find_dates(input: &str, options: ParseOptions<'_>) -> Vec<FoundDate> {
    let text = &input[..input.floor_char_boundary(MAX_TEXT)];
    let reference = date_of(options.reference);
    let mut exprs = atoms(text, slash_order_of(text, options.slash_order));
    extend(text, &mut exprs);
    let times = all_times(text);
    let rel = relatives(text, &exprs, &reference);
    let mut with_relatives = exprs;
    with_relatives.extend(rel);
    with_relatives.sort_by_key(|expr| expr.from);
    attach_times(text, &mut with_relatives, &times);
    let merged = merge_ranges(text, with_relatives);

    let reference_clock = |range: std::ops::Range<usize>| options.reference.get(range).map_or(0, int);
    let mut results = Vec::new();
    for expr in merged {
        if !expr.supported {
            continue;
        }
        // A day word alone ("heute", "tomorrow") says too little; with a time it's an appointment.
        if expr.kind == DateKind::RelativeDay && expr.start_time.is_none() {
            continue;
        }
        let start_date;
        let mut mismatch = false;
        if expr.form == Form::Relative {
            let mut day = expr.resolved.clone().unwrap_or_default();
            // "am Freitag" written on a Friday is the next one, unless a time later that day says today.
            if expr.kind == DateKind::Weekday && day == reference && !expr.this_day {
                match expr.start_time {
                    None => day = add_days(&reference, 7),
                    Some(time) => {
                        let clock = i64::from(time.h * 60 + time.min);
                        let now = reference_clock(11..13) * 60 + reference_clock(14..16);
                        if clock <= now {
                            day = add_days(&reference, 7);
                        }
                    }
                }
            }
            start_date = day;
        } else {
            let mut part = expr.start;
            if let Some(end) = expr.end
                && part.y.is_none()
                && let Some(end_year) = end.y
            {
                // "30. Dez. – 2. Jan. 2027": the start lies in the year before.
                let later = part.m > end.m || (part.m == end.m && part.d > end.d);
                part.y = Some(end_year - i64::from(later));
            }
            let Some((key, wrong_day)) = resolve(part, &reference, expr.weekday) else { continue };
            start_date = key;
            mismatch = wrong_day;
        }
        let mut end_date = None;
        if let Some(end) = expr.end {
            let y = end.y.unwrap_or_else(|| int(&start_date[..4]));
            let mut key = date_key(y, end.m, end.d);
            if key.as_ref().is_some_and(|key| *key < start_date) && end.y.is_none() {
                key = date_key(y + 1, end.m, end.d);
            }
            let Some(key) = key else { continue };
            if key < start_date || diff_days(&start_date, &key) > 366 {
                continue;
            }
            end_date = (key != start_date).then_some(key);
        }
        results.push(FoundDate {
            from: expr.from,
            to: expr.to,
            kind: expr.kind,
            start_date,
            end_date,
            start_time: expr.start_time,
            end_time: expr.end_time,
            time_zone: expr.time_zone,
            year_given: expr.form == Form::Relative || expr.start.y.is_some(),
            weekday_mismatch: mismatch,
            ambiguous: expr.ambiguous,
        });
    }
    results
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    // A Tuesday morning.
    const REFERENCE: &str = "2026-09-29T10:00:00";
    const MD: SlashOrder = SlashOrder::MonthFirst;
    const DM: SlashOrder = SlashOrder::DayFirst;

    fn clock_text(clock: Clock) -> String {
        format!("{:02}:{:02}", clock.h, clock.min)
    }

    fn summary(hit: &FoundDate) -> String {
        let days = match &hit.end_date {
            Some(end) => format!("{}..{end}", hit.start_date),
            None => hit.start_date.clone(),
        };
        let time = match hit.start_time {
            Some(start) => {
                let end = hit.end_time.map(|end| format!("-{}", clock_text(end))).unwrap_or_default();
                format!(" {}{end}", clock_text(start))
            }
            None => String::new(),
        };
        format!("{days}{time}")
    }

    fn find_with(text: &str, reference: &str, slash_order: SlashOrder) -> Vec<FoundDate> {
        find_dates(text, ParseOptions { reference, slash_order })
    }

    fn find(text: &str) -> Vec<FoundDate> {
        find_with(text, REFERENCE, DM)
    }

    /// The one hit in the text: "2026-10-06..2026-10-09 19:30-22:00", the text it covers, the hit.
    fn one_with(text: &str, reference: &str, slash_order: SlashOrder) -> (String, String, FoundDate) {
        let hits = find_with(text, reference, slash_order);
        assert_eq!(hits.len(), 1, "{text}: {hits:?}");
        let hit = hits.into_iter().next().unwrap();
        (summary(&hit), text[hit.from..hit.to].to_string(), hit)
    }

    fn one(text: &str) -> (String, String, FoundDate) {
        one_with(text, REFERENCE, DM)
    }

    fn when(text: &str) -> String {
        one(text).0
    }

    #[test]
    fn german_dates() {
        for (text, expected) in [
            ("am 17.10.2026", "2026-10-17"),
            ("am 17.10.", "2026-10-17"),
            ("am 1.10.", "2026-10-01"),
            ("Stichtag 01.02.2027", "2027-02-01"),
            ("bis 6.10.26 bitte", "2026-10-06"),
            ("am 17. 10. 2026", "2026-10-17"),
            ("am 6. Oktober", "2026-10-06"),
            ("am 6. Okt.", "2026-10-06"),
            ("am 6.Okt", "2026-10-06"),
            ("am 6 Okt 2027", "2027-10-06"),
            ("am 3. März", "2027-03-03"),
            ("am 3. Mär.", "2027-03-03"),
            ("am 12. Jänner", "2027-01-12"),
            ("Am 1. Mai geschlossen", "2027-05-01"),
            ("am 24. Dezember 2026", "2026-12-24"),
        ] {
            assert_eq!(when(text), expected, "{text}");
        }
    }

    #[test]
    fn german_ranges() {
        for (text, expected, covered) in [
            ("Prime Day deals vom 6. – 9. Okt", "2026-10-06..2026-10-09", "6. – 9. Okt"),
            ("vom 1. bis 3. November 2026", "2026-11-01..2026-11-03", "1. bis 3. November 2026"),
            ("6.–9.10.", "2026-10-06..2026-10-09", "6.–9.10."),
            ("vom 6.-9.10.2026", "2026-10-06..2026-10-09", "6.-9.10.2026"),
            ("17.10. - 19.10.", "2026-10-17..2026-10-19", "17.10. - 19.10."),
            ("12.10.-14.10.", "2026-10-12..2026-10-14", "12.10.-14.10."),
            ("30. Okt. – 2. Nov.", "2026-10-30..2026-11-02", "30. Okt. – 2. Nov."),
            ("30.–2.11.", "2026-10-30..2026-11-02", "30.–2.11."),
            ("28.12.2026–2.1.2027", "2026-12-28..2027-01-02", "28.12.2026–2.1.2027"),
            ("30. Dez. – 2. Jan. 2027", "2026-12-30..2027-01-02", "30. Dez. – 2. Jan. 2027"),
            ("30. Dez. – 2. Jan.", "2026-12-30..2027-01-02", "30. Dez. – 2. Jan."),
            ("vom 17.10. bis zum 19.10.", "2026-10-17..2026-10-19", "17.10. bis zum 19.10."),
        ] {
            let (found, text_covered, _) = one(text);
            assert_eq!(found, expected, "{text}");
            assert_eq!(text_covered, covered, "{text}");
        }
    }

    #[test]
    fn german_dates_with_time() {
        for (text, expected, covered) in [
            ("am Freitag, 16.10. um 19:30 Uhr", "2026-10-16 19:30", "Freitag, 16.10. um 19:30 Uhr"),
            ("Fr., 16.10., 19:30–22:00 Uhr", "2026-10-16 19:30-22:00", "Fr., 16.10., 19:30–22:00 Uhr"),
            ("Sa 17.10. 20 Uhr", "2026-10-17 20:00", "Sa 17.10. 20 Uhr"),
            ("am 17.10. von 14 bis 16 Uhr", "2026-10-17 14:00-16:00", "17.10. von 14 bis 16 Uhr"),
            ("am 17.10. 14–16 Uhr", "2026-10-17 14:00-16:00", "17.10. 14–16 Uhr"),
            ("am 17.10. ab 19.30 Uhr", "2026-10-17 19:30", "17.10. ab 19.30 Uhr"),
            ("am 17.10. um 9", "2026-10-17 09:00", "17.10. um 9"),
            ("14–16 Uhr am 3.11.", "2026-11-03 14:00-16:00", "14–16 Uhr am 3.11."),
            ("um 19 Uhr am Freitag, den 16.10.", "2026-10-16 19:00", "um 19 Uhr am Freitag, den 16.10."),
            ("17.10. 19 Uhr – 18.10. 2 Uhr", "2026-10-17..2026-10-18 19:00-02:00", "17.10. 19 Uhr – 18.10. 2 Uhr"),
            ("Datum: 17.10.2026\nUhrzeit: 19:30", "2026-10-17 19:30", "17.10.2026\nUhrzeit: 19:30"),
            ("Einlass 17.10., Beginn: 20 Uhr", "2026-10-17 20:00", "17.10., Beginn: 20 Uhr"),
            ("am 17.10. um 20 Uhr MESZ", "2026-10-17 20:00", "17.10. um 20 Uhr MESZ"),
            (
                "Samstag, 17. Oktober 2026\n10:00 – 16:00 Uhr",
                "2026-10-17 10:00-16:00",
                "Samstag, 17. Oktober 2026\n10:00 – 16:00 Uhr",
            ),
        ] {
            let (found, text_covered, _) = one(text);
            assert_eq!(found, expected, "{text}");
            assert_eq!(text_covered, covered, "{text}");
        }
    }

    #[test]
    fn reads_the_zone_behind_a_time() {
        assert_eq!(one("am 17.10. um 20 Uhr MESZ").2.time_zone.as_deref(), Some("Europe/Berlin"));
        assert_eq!(one("am 17.10. um 20 Uhr").2.time_zone, None);
    }

    #[test]
    fn takes_a_weak_date_only_with_support() {
        assert!(find("Version 17.10 ist da").is_empty());
        assert!(find("Werte 3.5 und 4.2").is_empty());
        assert_eq!(when("am 17.10 geht's los"), "2026-10-17");
        assert_eq!(when("Sa 17.10"), "2026-10-17");
        assert_eq!(when("17.10 um 18 Uhr"), "2026-10-17 18:00");
    }

    #[test]
    fn english_dates() {
        for (text, expected) in [
            ("on October 6", "2026-10-06"),
            ("on Oct 6th", "2026-10-06"),
            ("on Oct. 6, 2027", "2027-10-06"),
            ("on 6 October 2026", "2026-10-06"),
            ("on the 6th of October", "2026-10-06"),
            ("on May 5", "2027-05-05"),
            ("due Sept 30", "2026-09-30"),
            ("Friday, October 16", "2026-10-16"),
        ] {
            assert_eq!(when(text), expected, "{text}");
        }
    }

    #[test]
    fn english_ranges() {
        for (text, expected, covered) in [
            ("Oct 6–9", "2026-10-06..2026-10-09", "Oct 6–9"),
            ("Oct 6-9, 2027", "2027-10-06..2027-10-09", "Oct 6-9, 2027"),
            ("October 30 – November 2", "2026-10-30..2026-11-02", "October 30 – November 2"),
            ("Dec 28, 2026 – Jan 2, 2027", "2026-12-28..2027-01-02", "Dec 28, 2026 – Jan 2, 2027"),
            ("6–9 October", "2026-10-06..2026-10-09", "6–9 October"),
            ("from Oct 6 to Oct 9", "2026-10-06..2026-10-09", "Oct 6 to Oct 9"),
            ("Oct 6 through 9", "2026-10-06..2026-10-09", "Oct 6 through 9"),
        ] {
            let (found, text_covered, _) = one(text);
            assert_eq!(found, expected, "{text}");
            assert_eq!(text_covered, covered, "{text}");
        }
    }

    #[test]
    fn english_dates_with_time() {
        for (text, expected) in [
            ("October 6th, 2026 from 3-5pm", "2026-10-06 15:00-17:00"),
            ("Oct 6 at 3:30 p.m.", "2026-10-06 15:30"),
            ("Oct 6 at 11am", "2026-10-06 11:00"),
            ("Oct 6, 11-1pm", "2026-10-06 11:00-13:00"),
            ("Oct 6 at noon", "2026-10-06 12:00"),
            ("Oct 6 at 12am", "2026-10-06 00:00"),
            ("Oct 6 at 12pm", "2026-10-06 12:00"),
            ("3pm on Oct 6", "2026-10-06 15:00"),
            ("2026-10-06T14:00", "2026-10-06 14:00"),
            ("2026-10-06 14:00", "2026-10-06 14:00"),
            ("Oct 6, 9:00 - 17:00", "2026-10-06 09:00-17:00"),
        ] {
            assert_eq!(when(text), expected, "{text}");
        }
    }

    #[test]
    fn reads_us_zones() {
        assert_eq!(one("Oct 6 at 3pm PT").2.time_zone.as_deref(), Some("America/Los_Angeles"));
        assert_eq!(one("Oct 6 at 3pm ET").2.time_zone.as_deref(), Some("America/New_York"));
        assert_eq!(one("2026-10-06T14:00:00Z").2.time_zone.as_deref(), Some("Etc/UTC"));
    }

    #[test]
    fn does_not_take_the_english_may_for_a_month_without_a_day() {
        assert!(find("You may want to join us").is_empty());
        assert!(find("You may 2x your points").is_empty());
    }

    #[test]
    fn reads_slash_dates_the_way_the_mails_order_says() {
        assert_eq!(one_with("10/12/2026 3pm", REFERENCE, MD).0, "2026-10-12 15:00");
        assert_eq!(one_with("10/12/2026 3pm", REFERENCE, DM).0, "2026-12-10 15:00");
    }

    #[test]
    fn marks_slash_dates_ambiguous_only_when_both_ways_work() {
        assert!(one_with("10/12/2026", REFERENCE, MD).2.ambiguous);
        assert!(!one_with("25/10/2026", REFERENCE, MD).2.ambiguous);
        assert_eq!(one_with("25/10/2026", REFERENCE, MD).0, "2026-10-25");
        assert_eq!(one_with("10/25/2026", REFERENCE, DM).0, "2026-10-25");
    }

    #[test]
    fn follows_an_unambiguous_slash_date_elsewhere_in_the_same_mail() {
        assert_eq!(slash_order_of("on 10/25/2026 and 11/03/2026", DM), MD);
        assert_eq!(slash_order_of("am 25/10/2026", MD), DM);
        let hits = find_with("First 10/25/2026, then 11/03/2026", REFERENCE, DM);
        let days: Vec<&str> = hits.iter().map(|hit| hit.start_date.as_str()).collect();
        assert_eq!(days, ["2026-10-25", "2026-11-03"]);
    }

    #[test]
    fn needs_a_year_a_weekday_or_a_cue_for_day_and_month_alone() {
        assert!(find("mix 1/2 cup of flour").is_empty());
        assert_eq!(one_with("on 10/12", REFERENCE, MD).0, "2026-10-12");
        assert_eq!(one_with("Fri 10/16", REFERENCE, MD).0, "2026-10-16");
    }

    #[test]
    fn reads_two_digit_years() {
        assert_eq!(one_with("10/12/26", REFERENCE, MD).0, "2026-10-12");
    }

    #[test]
    fn relative_days() {
        for (text, expected) in [
            ("morgen 14 Uhr", "2026-09-30 14:00"),
            ("morgen um 14 Uhr", "2026-09-30 14:00"),
            ("Morgen um 9:30", "2026-09-30 09:30"),
            ("übermorgen um 10 Uhr", "2026-10-01 10:00"),
            ("heute um 18 Uhr", "2026-09-29 18:00"),
            ("heute Abend um 8", "2026-09-29 20:00"),
            ("heute Morgen um 9 Uhr", "2026-09-29 09:00"),
            ("tomorrow at 3pm", "2026-09-30 15:00"),
            ("tomorrow morning at 9", "2026-09-30 09:00"),
            ("tonight at 8", "2026-09-29 20:00"),
            ("the day after tomorrow at 10am", "2026-10-01 10:00"),
            ("today 5-6pm", "2026-09-29 17:00-18:00"),
        ] {
            assert_eq!(when(text), expected, "{text}");
        }
    }

    #[test]
    fn relative_weekdays() {
        for (text, expected) in [
            ("nächsten Dienstag", "2026-10-06"),
            ("kommenden Freitag", "2026-10-02"),
            ("am Freitag", "2026-10-02"),
            ("am Dienstag", "2026-10-06"),
            ("diesen Dienstag um 18 Uhr", "2026-09-29 18:00"),
            ("next Tuesday", "2026-10-06"),
            ("this Friday", "2026-10-02"),
            ("on Monday at 10", "2026-10-05 10:00"),
            ("Wir wollen Freitag ab 19 Uhr zocken", "2026-10-02 19:00"),
            ("Friday at 7pm", "2026-10-02 19:00"),
            ("am Dienstag um 9 Uhr", "2026-10-06 09:00"),
            ("am Dienstag um 18 Uhr", "2026-09-29 18:00"),
        ] {
            assert_eq!(when(text), expected, "{text}");
        }
        // One word in German; not a weekday the finder takes.
        assert!(find("Samstagabend um 8").is_empty());
    }

    #[test]
    fn counts_from_the_mail_not_from_today() {
        assert_eq!(one_with("morgen 14 Uhr", "2025-03-10T08:00:00", DM).0, "2025-03-11 14:00");
        assert_eq!(one_with("nächsten Dienstag", "2025-03-10T08:00:00", DM).0, "2025-03-11");
    }

    #[test]
    fn ignores_greetings_habits_and_the_past() {
        for text in [
            "Guten Morgen, um 10 Uhr ist das Meeting",
            "Good morning, see you at 3pm",
            "heute",
            "tomorrow",
            "Freitag",
            "letzten Freitag",
            "last Friday",
            "jeden Freitag um 18 Uhr",
            "every Monday at 9am",
            "Black Friday",
            "Cyber Monday deals",
            "freitags ab 18 Uhr",
            "on Fridays at 5pm",
        ] {
            assert!(find(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn takes_the_next_time_the_date_comes_after_the_mail() {
        assert_eq!(one_with("am 5. Januar", "2026-12-20T10:00:00", DM).0, "2027-01-05");
        assert_eq!(one_with("am 5. Januar", "2026-01-02T10:00:00", DM).0, "2026-01-05");
    }

    #[test]
    fn keeps_a_date_shortly_before_the_mail_in_the_same_year() {
        assert_eq!(when("am 20.9."), "2026-09-20");
        assert_eq!(when("am 20.5."), "2027-05-20");
    }

    #[test]
    fn uses_the_weekday_to_pick_the_year() {
        // 16 Oct 2026 is a Friday; 17 Oct 2027 a Sunday.
        assert_eq!(when("Freitag, 16.10."), "2026-10-16");
        assert_eq!(when("So., 17.10."), "2027-10-17");
        assert!(!one("So., 17.10.").2.weekday_mismatch);
    }

    #[test]
    fn flags_a_weekday_that_doesnt_fit_a_written_year() {
        assert!(one("Freitag, 17.10.2026").2.weekday_mismatch);
        assert!(!one("Samstag, 17.10.2026").2.weekday_mismatch);
    }

    #[test]
    fn leaves_out_dates_that_dont_exist() {
        assert!(find("am 31.11.2026").is_empty());
        assert!(find("am 30. Februar").is_empty());
        assert_eq!(one_with("am 29.2.", "2027-12-01T10:00:00", DM).0, "2028-02-29");
    }

    #[test]
    fn what_is_no_date() {
        for text in [
            "IP 192.0.2.10 blockiert",
            "Version 1.2.3 ist da",
            "Kosten: 12,10 €",
            "Preis 12.10 €",
            "um 10.30 Uhr",
            "Tel. 0171/1234567",
            "Punkte: 3:1",
            "Seite 2 von 12",
            "Oktober 2026",
            "Ab 20 Personen",
            "Deal: 2-3 Tage",
        ] {
            assert!(find(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn times() {
        for (text, h, min, end_hour) in [
            ("19:30", 19, 30, None),
            ("19 Uhr", 19, 0, None),
            ("19.30 Uhr", 19, 30, None),
            ("7pm", 19, 0, None),
            ("7:15 a.m.", 7, 15, None),
            ("14–16 Uhr", 14, 0, Some(16)),
            ("3-5pm", 15, 0, Some(17)),
        ] {
            let range = time_range_at(text, 0, false).unwrap();
            assert_eq!(range.start, Clock { h, min }, "{text}");
            assert_eq!(range.end.map(|end| end.h), end_hour, "{text}");
        }
    }

    #[test]
    fn takes_a_lone_number_only_after_um_or_at() {
        assert_eq!(time_range_at("20 Personen", 0, false), None);
        assert_eq!(time_range_at("8", 0, true).map(|range| range.start), Some(Clock { h: 8, min: 0 }));
    }

    #[test]
    fn stays_fast_on_long_runs_of_digits_and_dots() {
        let text = format!("{} {} {}", "1.".repeat(20_000), "9".repeat(20_000), "12/".repeat(10_000));
        let started = Instant::now();
        find(&text);
        // 1.5 s in the app; unoptimised test builds get more room.
        assert!(started.elapsed().as_secs_f64() < 15.0, "{:?}", started.elapsed());
    }
}
