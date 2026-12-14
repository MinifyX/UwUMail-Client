//! The words the date finder knows, German and English, and the pieces of pattern built from them.
//! Everything is matched case-insensitively and with Unicode word edges: `\b` knows no umlauts.
//!
//! The patterns are the app's JavaScript regular expressions, written the same way; [`Re`] reads
//! them with JavaScript's meaning of `\d`, `\s` and `.` and runs them with `fancy-regex`, which
//! knows look-behind and look-ahead like JavaScript does.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Month names and their abbreviations, 1-based.
pub const MONTHS: &[(&str, u32)] = &[
    ("januar", 1),
    ("jänner", 1),
    ("january", 1),
    ("jan", 1),
    ("jän", 1),
    ("februar", 2),
    ("feber", 2),
    ("february", 2),
    ("feb", 2),
    ("märz", 3),
    ("maerz", 3),
    ("march", 3),
    ("mär", 3),
    ("mrz", 3),
    ("mar", 3),
    ("april", 4),
    ("apr", 4),
    ("mai", 5),
    ("may", 5),
    ("juni", 6),
    ("june", 6),
    ("jun", 6),
    ("juli", 7),
    ("july", 7),
    ("jul", 7),
    ("august", 8),
    ("aug", 8),
    ("september", 9),
    ("sept", 9),
    ("sep", 9),
    ("oktober", 10),
    ("october", 10),
    ("okt", 10),
    ("oct", 10),
    ("november", 11),
    ("nov", 11),
    ("dezember", 12),
    ("december", 12),
    ("dez", 12),
    ("dec", 12),
];

/// Weekdays, 0 is Sunday like `Date.getDay`. Full names only: these may stand on their own.
pub const WEEKDAYS_FULL: &[(&str, u32)] = &[
    ("sonntag", 0),
    ("sunday", 0),
    ("montag", 1),
    ("monday", 1),
    ("dienstag", 2),
    ("tuesday", 2),
    ("mittwoch", 3),
    ("wednesday", 3),
    ("donnerstag", 4),
    ("thursday", 4),
    ("freitag", 5),
    ("friday", 5),
    ("samstag", 6),
    ("sonnabend", 6),
    ("saturday", 6),
];

/// Short forms, only taken right in front of a date ("Fr., 17.10."): "so" and "do" are words too.
pub const WEEKDAYS_SHORT: &[(&str, u32)] = &[
    ("so", 0),
    ("sun", 0),
    ("mo", 1),
    ("mon", 1),
    ("di", 2),
    ("tue", 2),
    ("tues", 2),
    ("mi", 3),
    ("wed", 3),
    ("do", 4),
    ("thu", 4),
    ("thur", 4),
    ("thurs", 4),
    ("fr", 5),
    ("fri", 5),
    ("sa", 6),
    ("sat", 6),
];

/// The words as one alternation, the longest first.
fn by_length<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut words: Vec<&str> = words.collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.encode_utf16().count()));
    words.join("|")
}

/// No letter or digit right before.
pub const LB: &str = r"(?<![\p{L}\p{N}])";
/// No letter or digit right after.
pub const RB: &str = r"(?![\p{L}\p{N}])";
/// A day of the month, 1 to 31, with or without a leading zero.
pub const DAY: &str = r"(3[01]|[12]\d|0?[1-9])";
/// A month name; group 1 is the name. A dot after an abbreviation belongs to it.
pub static MONTH: LazyLock<String> =
    LazyLock::new(|| format!(r"({})(?!\p{{L}})\.?", by_length(MONTHS.iter().map(|(word, _)| *word))));
pub static WEEKDAY_FULL: LazyLock<String> =
    LazyLock::new(|| format!("({})", by_length(WEEKDAYS_FULL.iter().map(|(word, _)| *word))));
pub static WEEKDAY_ANY: LazyLock<String> =
    LazyLock::new(|| format!("({})", by_length(WEEKDAYS_FULL.iter().chain(WEEKDAYS_SHORT).map(|(word, _)| *word))));
/// What joins the two ends of a range.
pub const DASH: &str =
    r"\s{0,3}(?:[-–—‐‑]|bis(?:\s+(?:zum|einschließlich|einschl\.))?|to|through|thru|until|till)\s{0,3}";
/// A four-digit year of this or the last century.
pub const YEAR: &str = r"((?:19|20)\d{2})(?!\d)";

/// Lower case without a dot at the end.
fn bare_word(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.strip_suffix('.').map(str::to_string).unwrap_or(lower)
}

/// The month a name means, 1-based; 0 for none.
pub fn month_of(name: &str) -> u32 {
    let word = bare_word(name);
    MONTHS.iter().find(|(month, _)| *month == word).map_or(0, |(_, number)| *number)
}

/// The weekday a full or short name means, 0 is Sunday.
pub fn weekday_of(name: &str) -> Option<u32> {
    let word = bare_word(name);
    WEEKDAYS_FULL.iter().chain(WEEKDAYS_SHORT).find(|(day, _)| *day == word).map(|(_, number)| *number)
}

/// Zone abbreviations a time may carry, as IANA zones. Matched case-sensitively.
pub static ZONES: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    HashMap::from([
        ("MEZ", "Europe/Berlin"),
        ("MESZ", "Europe/Berlin"),
        ("CET", "Europe/Berlin"),
        ("CEST", "Europe/Berlin"),
        ("UTC", "Etc/UTC"),
        ("GMT", "Etc/UTC"),
        ("BST", "Europe/London"),
        ("EST", "America/New_York"),
        ("EDT", "America/New_York"),
        ("ET", "America/New_York"),
        ("CST", "America/Chicago"),
        ("CDT", "America/Chicago"),
        ("CT", "America/Chicago"),
        ("MST", "America/Denver"),
        ("MDT", "America/Denver"),
        ("PST", "America/Los_Angeles"),
        ("PDT", "America/Los_Angeles"),
        ("PT", "America/Los_Angeles"),
    ])
});

/// Words that make a line about something that happens.
pub static EVENT_CUES: LazyLock<Re> = LazyLock::new(|| {
    Re::new(
        r"(?<![\p{L}])(termin|treffen|meeting|event|veranstaltung|konzert|concert|party|feier|fest|einladung|invitation|invite|appointment|webinar|call|workshop|seminar|konferenz|conference|sale|deals?|aktion|angebot|prime day|lieferung|zustellung|delivery|abholung|pickup|pick-up|frist|deadline|wann|when|uhrzeit|beginn|start|einlass|doors|anmeldung|registration|kurs|course|training|reservierung|reservation|check-in|flug|flight|abfahrt|departure|ankunft|arrival|vorstellung|show|premiere|release|launch|livestream|stream|spieleabend|game night|besprechung|review|interview|sprechstunde|geburtstag|birthday|hochzeit|wedding|essen|dinner|lunch|brunch|frühstück|breakfast)",
        "iu",
    )
});

/// JavaScript's `\s`: Unicode spaces, line ends and the byte order mark.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

const JS_SPACE: &str =
    r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// A JavaScript pattern in Rust's syntax: `\d` is ASCII only, `\s` JavaScript's spaces, and `.`
/// stops at every line end unless `dot_all`.
fn translate(source: &str, dot_all: bool) -> String {
    let mut out = String::with_capacity(source.len() + 32);
    let mut chars = source.chars();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('d') => out.push_str("[0-9]"),
                Some('D') => out.push_str("[^0-9]"),
                Some('s') => out.push_str(&format!("[{JS_SPACE}]")),
                Some('S') => out.push_str(&format!("[^{JS_SPACE}]")),
                Some('/') => out.push('/'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            },
            '[' if !in_class => {
                in_class = true;
                out.push(c);
            }
            ']' if in_class => {
                in_class = false;
                out.push(c);
            }
            '.' if !in_class && !dot_all => out.push_str(r"[^\n\r\x{2028}\x{2029}]"),
            _ => out.push(c),
        }
    }
    out
}

/// One match: where it is and where its groups are.
#[derive(Debug, Clone)]
pub struct Hit<'t> {
    text: &'t str,
    groups: Vec<Option<(usize, usize)>>,
}

impl<'t> Hit<'t> {
    pub fn start(&self) -> usize {
        self.groups[0].map_or(0, |(start, _)| start)
    }

    pub fn end(&self) -> usize {
        self.groups[0].map_or(0, |(_, end)| end)
    }

    /// The whole match.
    pub fn text(&self) -> &'t str {
        &self.text[self.start()..self.end()]
    }

    /// Group `index`, when it took part in the match.
    pub fn group(&self, index: usize) -> Option<&'t str> {
        self.groups.get(index).copied().flatten().map(|(start, end)| &self.text[start..end])
    }

    /// Group `index`, empty when it didn't take part.
    pub fn group_or_empty(&self, index: usize) -> &'t str {
        self.group(index).unwrap_or("")
    }

    /// Where group `index` starts.
    pub fn group_start(&self, index: usize) -> Option<usize> {
        self.groups.get(index).copied().flatten().map(|(start, _)| start)
    }
}

/// A JavaScript regular expression with its flags: `i` ignores case, `s` lets `.` match line
/// ends, `y` (sticky) only matches right at the position [`Re::sticky`] is given. `u` is always on.
pub struct Re {
    regex: fancy_regex::Regex,
}

impl Re {
    /// Panics on a pattern that doesn't compile: they are all constants.
    pub fn new(source: &str, flags: &str) -> Self {
        let mut pattern = String::new();
        if flags.contains('i') {
            pattern.push_str("(?i)");
        }
        let body = translate(source, flags.contains('s'));
        if flags.contains('y') {
            pattern.push_str(&format!("^(?:{body})"));
        } else {
            pattern.push_str(&body);
        }
        let regex = fancy_regex::RegexBuilder::new(&pattern)
            .backtrack_limit(1_000_000)
            .build()
            .unwrap_or_else(|error| panic!("date pattern {source:?}: {error}"));
        Self { regex }
    }

    fn hit<'t>(text: &'t str, captures: fancy_regex::Captures<'t, str>) -> Hit<'t> {
        let groups = (0..captures.len()).map(|index| captures.get(index).map(|m| (m.start(), m.end()))).collect();
        Hit { text, groups }
    }

    /// Whether it matches anywhere. A match that runs out of steps counts as none.
    pub fn test(&self, text: &str) -> bool {
        self.regex.is_match(text).unwrap_or(false)
    }

    /// The first match.
    pub fn exec<'t>(&self, text: &'t str) -> Option<Hit<'t>> {
        self.exec_from(text, 0)
    }

    /// The first match at or after `at`; what comes before still counts for look-behind.
    pub fn exec_from<'t>(&self, text: &'t str, at: usize) -> Option<Hit<'t>> {
        let captures = self.regex.captures_from_pos(text, at).ok()??;
        Some(Self::hit(text, captures))
    }

    /// A match right at `at`, for a pattern made with the `y` flag. Offsets count in `text`.
    pub fn sticky<'t>(&self, text: &'t str, at: usize) -> Option<Hit<'t>> {
        let rest = text.get(at..)?;
        let captures = self.regex.captures(rest).ok()??;
        let mut hit = Self::hit(rest, captures);
        hit.text = text;
        for group in hit.groups.iter_mut().flatten() {
            *group = (group.0 + at, group.1 + at);
        }
        Some(hit)
    }

    /// Every match, like a `g` regex run with `exec` until it finds none.
    pub fn all<'t>(&self, text: &'t str) -> Vec<Hit<'t>> {
        self.regex.captures_iter(text).map_while(Result::ok).map(|captures| Self::hit(text, captures)).collect()
    }

    /// How many matches there are.
    pub fn count(&self, text: &str) -> usize {
        self.regex.find_iter(text).map_while(Result::ok).count()
    }

    /// `text.replace(re, with)` for a regex without `g`: only the first match is replaced.
    pub fn replace_first(&self, text: &str, with: &str) -> String {
        match self.exec(text) {
            Some(hit) => format!("{}{with}{}", &text[..hit.start()], &text[hit.end()..]),
            None => text.to_string(),
        }
    }

    /// `text.replace(re, with)` for a `g` regex: every match is replaced.
    pub fn replace_all(&self, text: &str, with: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for hit in self.all(text) {
            out.push_str(&text[last..hit.start()]);
            out.push_str(with);
            last = hit.end();
        }
        out.push_str(&text[last..]);
        out
    }
}

/// A pattern compiled on first use.
pub type Lazy = LazyLock<Re>;

/// Text helpers counting like the app: a window of n characters, cut where a character starts.
pub mod text {
    /// The position `count` characters before `at` (at most back to the start).
    pub fn back(text: &str, at: usize, count: usize) -> usize {
        text[..at].char_indices().rev().take(count).last().map_or(at, |(index, _)| index)
    }

    /// The position `count` characters after `at` (at most to the end).
    pub fn ahead(text: &str, at: usize, count: usize) -> usize {
        text[at..].char_indices().nth(count).map_or(text.len(), |(index, _)| at + index)
    }

    /// `text[from..to]` with both ends clamped into the text and moved back onto a character.
    pub fn slice(text: &str, from: usize, to: usize) -> &str {
        let to = text.floor_char_boundary(to.min(text.len()));
        let from = text.floor_char_boundary(from.min(to));
        &text[from..to]
    }

    /// The first `count` characters.
    pub fn first_chars(text: &str, count: usize) -> &str {
        &text[..ahead(text, 0, count)]
    }

    /// The last `count` characters.
    pub fn last_chars(text: &str, count: usize) -> &str {
        &text[back(text, text.len(), count)..]
    }

    /// The text with JavaScript's spaces trimmed off both ends.
    pub fn trim(text: &str) -> &str {
        text.trim_matches(super::is_js_space)
    }

    /// `text.split(/\s+/)`: runs of spaces split, empty pieces at the ends stay.
    pub fn split_spaces(text: &str) -> Vec<&str> {
        let mut parts = Vec::new();
        let mut start = 0;
        let mut in_space = false;
        for (index, c) in text.char_indices() {
            if super::is_js_space(c) {
                if !in_space {
                    parts.push(&text[start..index]);
                    in_space = true;
                }
            } else if in_space {
                start = index;
                in_space = false;
            }
        }
        parts.push(if in_space { "" } else { &text[start..] });
        parts
    }

    /// `text.replace(/\s+/g, " ")`.
    pub fn collapse_spaces(text: &str) -> String {
        split_spaces(text).join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::text::*;
    use super::*;

    #[test]
    fn reads_patterns_like_javascript() {
        // \d is ASCII only, \s knows no-break spaces, . stops at line ends.
        assert!(!Re::new(r"^\d$", "u").test("٣"));
        assert!(Re::new(r"^a\sb$", "u").test("a\u{A0}b"));
        assert!(!Re::new(r"^a.b$", "u").test("a\rb"));
        assert!(Re::new(r"^a.b$", "su").test("a\rb"));
        assert!(Re::new(r"(?<![\p{L}])am\s$", "iu").test("Gut, AM "));
        assert_eq!(Re::new(r"\d+", "y").sticky("ab12", 2).map(|hit| (hit.start(), hit.end())), Some((2, 4)));
        assert!(Re::new(r"\d+", "y").sticky("ab12", 1).is_none());
    }

    #[test]
    fn counts_windows_in_characters() {
        let text = "aäbc";
        assert_eq!(back(text, text.len(), 3), 1);
        assert_eq!(ahead(text, 0, 2), 3);
        assert_eq!(last_chars(text, 3), "äbc");
        assert_eq!(slice(text, 0, 2), "a");
        assert_eq!(split_spaces(" a  b "), ["", "a", "b", ""]);
        assert_eq!(collapse_spaces("a \n b"), "a b");
    }

    #[test]
    fn knows_month_and_weekday_names() {
        assert_eq!(month_of("Okt."), 10);
        assert_eq!(month_of("März"), 3);
        assert_eq!(month_of("nope"), 0);
        assert_eq!(weekday_of("Fr."), Some(5));
        assert_eq!(weekday_of("Sonnabend"), Some(6));
        assert_eq!(weekday_of("Monat"), None);
    }
}
