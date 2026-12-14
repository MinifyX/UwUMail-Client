//! Which of the dates in a mail are appointments worth offering, what they are called, where they
//! happen, and how sure the finder is. Keeps false alarms down: order and phone numbers, prices,
//! a document's own date ("Rechnungsdatum"), the mail's own date and anything long past.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::parse::{Clock, DateKind, FoundDate, ParseOptions, SlashOrder, find_dates};
use super::structure::Range;
use super::words::text::{back, collapse_spaces, first_chars, last_chars, slice, split_spaces, trim};
use super::words::{EVENT_CUES, Lazy, Re, is_js_space};
use crate::calendar::dates::{WallTime, add_days, date_of, diff_days, with_clock};

/// Where an appointment was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventSource {
    Text,
    Image,
    Ai,
}

/// An appointment found in a mail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedEvent {
    /// The time range, which also tells the same event found twice apart: `start|end`.
    pub key: String,
    /// Where in the searched text, as byte offsets; `to` exclusive. -1 for the assistant's finds,
    /// which have no place in the text.
    pub from: i64,
    pub to: i64,
    pub text: String,
    pub start: WallTime,
    /// Exclusive, like the calendar: an all-day event ends at midnight after its last day.
    pub end: WallTime,
    pub all_day: bool,
    /// The mail named an end (a range or an end time) rather than the finder assuming one.
    pub end_known: bool,
    pub time_zone: Option<String>,
    /// 0..1
    pub confidence: f64,
    /// Empty when nothing fits; the reader then says "Termin".
    pub title: String,
    pub location: Option<String>,
    /// The sentence the date stands in.
    pub quote: String,
    /// Over before the mail arrived.
    pub past: bool,
    /// Day and month could be the other way round.
    pub ambiguous: bool,
    pub weekday_mismatch: bool,
    pub source: EventSource,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// The assistant confirmed and refined this text hit.
    #[serde(default)]
    pub refined: bool,
    /// A last day to do something ("fällig am", "reply by"), offered as a reminder.
    pub deadline: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct DetectOptions<'a> {
    /// When the mail arrived, as a wall time where the reader is.
    pub reference: &'a str,
    pub subject: &'a str,
    /// The reader's locale (`navigator.language`), for 10/12 in English mails.
    pub locale: &'a str,
    /// Text ranges not to look at: quoted replies, signatures, legal footers.
    pub excluded: &'a [Range],
    pub source: EventSource,
    /// At most this many, the likeliest first in text order.
    pub max: usize,
}

impl<'a> DetectOptions<'a> {
    /// Options with nothing excluded, found in text, at most [`DEFAULT_MAX`].
    pub fn new(reference: &'a str, subject: &'a str, locale: &'a str) -> Self {
        Self { reference, subject, locale, excluded: &[], source: EventSource::Text, max: DEFAULT_MAX }
    }
}

/// Below this, a hit is not shown at all.
pub const MIN_CONFIDENCE: f64 = 0.35;
pub const DEFAULT_MAX: usize = 20;

static DE_WORDS: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(und|der|die|das|nicht|mit|für|ist|wir|ich|uhr|vom|bis|dein|deine|ihr|ihre|eine|einen|auf|wird|sind|auch|oder|noch)(?![\p{L}])",
        "iu",
    )
});
static EN_WORDS: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(the|and|with|for|is|we|you|your|on|at|of|to|this|that|will|are|our|from|be|have|by)(?![\p{L}])",
        "iu",
    )
});

/// A text's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    De,
    En,
}

/// German or English, by the small words that are most common in each; `None` without any.
pub fn guess_language(text: &str) -> Option<Language> {
    let sample = slice(text, 0, 5000);
    let de = DE_WORDS.count(sample);
    let en = EN_WORDS.count(sample);
    if de == 0 && en == 0 {
        return None;
    }
    Some(if de >= en { Language::De } else { Language::En })
}

static BRITISH: Lazy = Lazy::new(|| Re::new("^en-(gb|ie|au|nz|in|za)", "u"));

/// Month first only in American English; a German mail or a British reader means day first.
pub fn slash_order_for(language: Option<Language>, locale: &str) -> SlashOrder {
    if language == Some(Language::De) {
        return SlashOrder::DayFirst;
    }
    let tag = locale.to_lowercase();
    if BRITISH.test(&tag) {
        return SlashOrder::DayFirst;
    }
    if language == Some(Language::En) || tag == "en" || tag.starts_with("en-us") {
        SlashOrder::MonthFirst
    } else {
        SlashOrder::DayFirst
    }
}

/// A number label right before: "Bestellnr. 12.10.2026" is not a date, nor "Tel. 01/12/34".
static NUMBER_LABEL: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(bestell\p{L}*|auftrag\p{L}*|order|rechnungs?\p{L}*|invoice|kunden\p{L}*|customer|konto|account|iban|bic|artikel\p{L}*|sku|tracking|sendungs?\p{L}*|referenz|ref|ticket|nr|no|nummer|number|tel|telefon|phone|fon|fax|mobil|handy|version|v|release|build|kapitel|chapter|seite|page|abschnitt|section|plz|zip|id|§)\s{0,2}[.:#]{0,2}\s{0,3}$",
        "iu",
    )
});
/// A document's own date is no appointment.
static DATE_LABEL: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])((?:rechnungs|bestell|beleg|buchungs|leistungs|ausstellungs|geburts|druck|erstellungs|versand|auftrags|kauf|zahlungseingangs)datum|invoice date|order date|purchase date|date of birth|birthday|geboren|born|issued(?: on)?|statement date|stand|as of|gesendet|sent|erstellt(?: am)?|created(?: on)?|updated(?: on)?|aktualisiert(?: am)?|zuletzt|last|gekauft(?: am)?|bestellt(?: am)?|bezahlt(?: am)?|paid(?: on)?|ordered(?: on)?|seit|since|gestern|yesterday|transaktionsdatum|zeitpunkt|eingegangen am|erhalten am|received on|(?:bestellung|rechnung|auftrag|schreiben|brief|nachricht|e-mail|mail|lieferschein|vertrag|kündigung|widerruf|widerrufs|datum|order|invoice|letter)(?:\s{1,2}(?:nr\.?|nummer|no\.?|#)?\s{0,2}[\p{L}\p{N}#/-]{3,24})? vom)\s{0,2}:?\s{0,3}$",
        "iu",
    )
});
static CURRENCY_NEAR: Lazy = Lazy::new(|| Re::new(r"^\s{0,2}(€|eur|usd|\$|£|chf)|(€|\$|£)\s{0,2}$", "iu"));
/// A group of digits right before: "0171 12.10.20" is a phone number, "Konto 1234 03.10.2026" an
/// account.
static DIGITS_BEFORE: Lazy = Lazy::new(|| Re::new(r"\d{2,}[\s/-]{1,2}$", "u"));
/// A period paid for, as receipts print it: "Sep 17 – Oct 17, 2026" next to "Paid", a month of a
/// subscription. Not something to put in a calendar.
static BILLING: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(paid|bezahlt|receipt|quittung|beleg|rechnung|invoice|abo|abonnement|subscription|plan|zeitraum|period|laufzeit|billing|abrechnung|mitgliedschaft|membership|zahlungsbeleg)",
        "iu",
    )
});

/// Words before a date that make it a last day to act: anywhere in the sentence before it, or
/// ("bis", "by") right in front of it. "due to" is a reason, "gültig ab" a start.
static DEADLINE_BEFORE: Lazy = Lazy::new(|| {
    Re::new(
        r"((?<![\p{L}])(fällig\p{L}*|zahlbar|spätestens|\p{L}*frist\p{L}*|\p{L}*schluss|ablauf\p{L}*|verfällt|abläuft|ausläuft|zahlungsziel|rückmeldung|abgabe|einreichen|deadline|due(?!\s+to)|payable|no later than|expir\p{L}*|last day|reply by|respond by|submit by)(?![\p{L}])|(?<![\p{L}])(bis(\s+(zum|zur|spätestens|einschließlich|einschl\.))?(\s+am)?|by|until|till|before|through)\s{1,3}$)",
        "iu",
    )
});
/// Or right after: "… am 15.10. ab." / "expires on …" is before, "… verfällt" after.
static DEADLINE_AFTER: Lazy = Lazy::new(|| {
    Re::new(r"^[\s,]{0,3}((um\s+[\d:.]+\s*(uhr)?\s*)?(abläuft|ausläuft|verfällt|ab|aus)[.!]|fällig|is due)", "iu")
});

/// Whether the sentence around a date makes it a deadline: the text `before` it in its sentence,
/// and what comes `after` it.
pub fn is_deadline(before: &str, after: &str) -> bool {
    DEADLINE_BEFORE.test(last_chars(before, 80)) || DEADLINE_AFTER.test(first_chars(after, 40))
}

const STOP_EDGE: &str = "am um vom von bis ab zum zur den dem der die das des ist sind wird werden findet statt beginnt startet läuft endet gilt \
jeweils ca circa bereits schon noch nur und oder and or but on at from to until till the is are will be starts start begins \
runs ends takes place happens held a an this next kommenden nächsten diesen im in bei for of \
fällig zahlbar spätestens bitte please due by zwischen zw between ab gegen vor nach sollte soll muss wurde";

fn is_stop_edge(word: &str) -> bool {
    STOP_EDGE.split(' ').any(|stop| stop == word)
}

static LEADING_WORDS: Lazy = Lazy::new(|| {
    Re::new(
        r"^(der|die|das|dem|den|des|ein|eine|einen|the|a|an|our|unser|unsere|unseren|unserem|your|dein|deine|ihr|ihre)\s+",
        "iu",
    )
});
static NOT_A_TITLE: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(ich|du|wir|ihr|uns|euch|mich|dich|mir|dir|i|you|we|us|me|they|them|he|she|er|es|man|ihnen|sie|lass|let's|lets|kannst|können|könnt|could|can|please|bitte|hast|hat|habe|haben|have|has|hi|hallo|hey|liebe|lieber|dear|danke|thanks|thank)(?![\p{L}])",
        "iu",
    )
});
/// Words that name a field, not an event: "Datum", "Betrag", "UTC".
static FIELD_WORDS: Lazy = Lazy::new(|| {
    Re::new(
        r"^(datum|date|zeit|time|uhrzeit|zeitpunkt|zeitraum|zeitfenster|termin|wann|when|utc|gmt|mez|mesz|cet|cest|betrag|summe|gesamt|gesamtbetrag|rechnungsbetrag|endbetrag|zahlbetrag|total|amount|preis|price|kosten|cost|fällig|due|zahlbar|status|info|hinweis|note|details?)$",
        "iu",
    )
});
/// An amount of money anywhere in a candidate: "49,90 €", "EUR 12.50", "$5".
static MONEY: Lazy =
    Lazy::new(|| Re::new(r"(\d[\d.,]*\s?(€|eur|usd|chf|\$|£)(?!\p{L}))|((€|\$|£|eur|usd)\s?\d)", "iu"));
/// Things a title never contains: a link, an address, a date of its own.
static NOT_IN_TITLE: Lazy = Lazy::new(|| {
    Re::new(
        r"(https?://|www\.|@\S+\.|\d{1,2}\.\s?\d{1,2}\.|(?<![\p{L}])(montag|dienstag|mittwoch|donnerstag|freitag|samstag|sonntag|monday|tuesday|wednesday|thursday|friday|saturday|sunday)(?![\p{L}]))",
        "iu",
    )
});
/// "Betrag: 49,90 €": a field and its value, not a heading.
static FIELD_LINE: Lazy = Lazy::new(|| Re::new(r"^[\p{L}\p{N} .&/-]{1,30}:\s*\S", "u"));
static GREETING: Lazy =
    Lazy::new(|| Re::new(r"^(hallo|hi|hey|liebe|lieber|dear|moin|servus|guten|good|sehr geehrte)", "iu"));
static TITLE_LABEL: Lazy =
    Lazy::new(|| Re::new(r"^\s*(was|what|titel|title|event|veranstaltung|anlass|thema|topic)\s*:\s*(.{2,120})$", "iu"));
static PLACE_LABEL: Lazy = Lazy::new(|| {
    Re::new(
        r"^\s*(ort|wo|location|where|venue|adresse|address|treffpunkt|place|veranstaltungsort|raum|room)\s*:\s*(.{2,160})$",
        "iu",
    )
});
static PLACE_AFTER: Lazy = Lazy::new(|| {
    Re::new(
        r"^[\s,]{0,3}(?:im|in der|in dem|in|at the|at|bei|beim|auf dem|auf der|an der|am)\s+((?:\p{Lu}[\p{L}\p{N}'’&.-]*)(?:\s+(?:\p{Lu}[\p{L}\p{N}'’&.-]*|\d+[a-z]?|an der|am|in|der|of|the|de|&)){0,5})",
        "u",
    )
});
/// A place anywhere in the sentence: "liest Leni im Café Lindenblüte". Only the surer words: German
/// writes every noun with a capital, so "in", "bei" or "am" would take "bei Fragen" for a place.
static PLACE_IN: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(?:im|in der|in dem|at the|at)\s+((?:\p{Lu}[\p{L}\p{N}'’&.-]*)(?:\s+(?:\p{Lu}[\p{L}\p{N}'’&.-]*|\d+[a-z]?|an der|am|in|der|of|the|de|&)){0,5})",
        "u",
    )
});
/// "im Anhang", "in der Regel", "at the Moment" … look like places and aren't.
static NOT_A_PLACE: Lazy = Lazy::new(|| {
    Re::new(
        r"^(anhang|anlage|voraus|vorfeld|rahmen|namen|auftrag|allgemeinen|übrigen|laufe|nachgang|moment|detail|details|einzelnen|grunde|sinne|prinzip|zuge|falle|regel|zwischenzeit|nähe|lage|zukunft|vergangenheit|woche|mail|e-mail|nachricht|betreff|kalender|shop|newsletter|kundenkonto|konto|browser|internet|app|team|jahr|monat|januar|februar|märz|april|mai|juni|juli|august|september|oktober|november|dezember|january|february|march|may|june|july|october|december|montag|dienstag|mittwoch|donnerstag|freitag|samstag|sonntag|monday|tuesday|wednesday|thursday|friday|saturday|sunday|end|moment|latest|earliest|least|same|time|beginning|start)$",
        "iu",
    )
});
/// Places too vague to name on their own: "im Dorf", "im Garten", "in Kraft".
static GENERIC_PLACE: Lazy = Lazy::new(|| {
    Re::new(
        r"^(dorf|stadt|garten|hof|haus|hause|büro|buero|office|wald|park|zentrum|center|centre|kraft|einsatz|gange|betrieb|anschluss|folgenden|homeoffice|urlaub|keller|flur|saal|raum|room|kalender|home|town|city|village|garden|house|hof|zimmer|kürze|kuerze|ordnung|sachen|bezug|form|ganzen|großen|wesentlichen|voraus|vorfeld)$",
        "iu",
    )
});
static REPLY_PREFIX: Lazy = Lazy::new(|| Re::new(r"^\s*((re|aw|wg|fwd?|fw|antw|tr|sv|vs)\s*(\[\d+\])?\s*:\s*)+", "iu"));
const MAX_TITLE: usize = 80;

/// How far around a hit its "line" reaches at most (in bytes). Inline HTML without block elements
/// reads as one line; looking at all of it for every hit made a crafted mail cost hits × length.
const LINE_WINDOW: usize = 1000;
/// At most this many hits are looked at closer, in text order.
const MAX_HITS: usize = 400;

fn line_bounds(text: &str, from: usize, to: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    let floor = text.floor_char_boundary(from.saturating_sub(LINE_WINDOW));
    let mut start = from;
    while start > floor && bytes[start - 1] != b'\n' {
        start -= 1;
    }
    let ceiling = text.ceil_char_boundary((to + LINE_WINDOW).min(text.len()));
    let mut end = to;
    while end < ceiling && bytes[end] != b'\n' {
        end += 1;
    }
    (start, end)
}

/// "Dr.", "Str.", "z.B.": a dot that doesn't end the sentence.
static ABBREVIATION: Lazy = Lazy::new(|| {
    Re::new(
        r"(?<![\p{L}])(dr|prof|str|nr|st|hr|fr|frau|herr|ca|bzw|bspw|inkl|evtl|ggf|vgl|usw|mr|mrs|ms|jr|sr|no|z\.b|u\.a|\p{Lu})$",
        "iu",
    )
});

/// Whether the dot at `dot` ends a sentence. A dot after a digit belongs to a date.
fn ends_sentence(text: &str, dot: usize) -> bool {
    if text[..dot].chars().next_back().is_some_and(|c| c.is_ascii_digit()) {
        return false;
    }
    !ABBREVIATION.test(&text[back(text, dot, 6)..dot])
}

/// The sentence around a hit, inside its line.
fn sentence_bounds(text: &str, from: usize, to: usize) -> (usize, usize) {
    let (line_start, line_end) = line_bounds(text, from, to);
    let mut start = line_start;
    for (offset, at) in text[line_start..from].char_indices().rev() {
        let index = line_start + offset;
        if index <= line_start {
            break;
        }
        let Some(previous) = text[..index].chars().next_back() else { break };
        if matches!(previous, '.' | '!' | '?') && is_js_space(at) && (previous != '.' || ends_sentence(text, index - 1))
        {
            start = index;
            break;
        }
    }
    let mut end = line_end;
    for (offset, c) in text[to..line_end].char_indices() {
        let index = to + offset;
        if matches!(c, '.' | '!' | '?')
            && text[index + 1..].chars().next().is_none_or(|next| index + 1 >= line_end || is_js_space(next))
            && (c != '.' || ends_sentence(text, index))
        {
            end = index + 1;
            break;
        }
    }
    (start, end)
}

fn words(text: &str) -> Vec<&str> {
    split_spaces(text).into_iter().filter(|word| !word.is_empty()).collect()
}

static QUOTES_AND_BRACKETS: Lazy = Lazy::new(|| Re::new(r#"[„“"«»()\[\]]"#, "u"));
static EDGE_PUNCTUATION: Lazy = Lazy::new(|| Re::new(r"^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$", "u"));
static TRIM_ENDS: Lazy = Lazy::new(|| Re::new(r"^[^\p{L}\p{N}]+|[\s,:;–—-]+$", "u"));

/// Drops joining words and punctuation at both ends: "Prime Day deals vom" → "Prime Day deals".
fn trim_edges(text: &str) -> String {
    let spaced = QUOTES_AND_BRACKETS.replace_all(text, " ");
    let mut parts = words(&spaced);
    let clean = |word: &str| EDGE_PUNCTUATION.replace_all(&word.to_lowercase(), "");
    let stop = |word: &str| {
        let word = clean(word);
        is_stop_edge(&word) || word.is_empty()
    };
    while parts.first().is_some_and(|word| stop(word)) {
        parts.remove(0);
    }
    while parts.last().is_some_and(|word| stop(word)) {
        parts.pop();
    }
    let joined = TRIM_ENDS.replace_all(&parts.join(" "), "");
    trim(&LEADING_WORDS.replace_first(&joined, "")).to_string()
}

static TWO_LETTERS: Lazy = Lazy::new(|| Re::new(r"\p{L}{2}", "u"));
static NOT_LETTERS: Lazy = Lazy::new(|| Re::new(r"[^\p{L}]", "u"));
static THREE_CAPITALS: Lazy = Lazy::new(|| Re::new(r"\p{Lu}{3}", "u"));
static WORD_START: Lazy = Lazy::new(|| Re::new(r"(^|[\s-])(\p{L})", "u"));

/// The first character in upper case.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn as_title(candidate: &str) -> Option<String> {
    let text = trim_edges(candidate);
    let count = words(&text).len();
    if count == 0 || count > 8 || text.chars().count() < 3 || !TWO_LETTERS.test(&text) || NOT_A_TITLE.test(&text) {
        return None;
    }
    if MONEY.test(candidate) || NOT_IN_TITLE.test(&text) {
        return None;
    }
    if words(&text).iter().all(|word| FIELD_WORDS.test(&NOT_LETTERS.replace_all(word, ""))) {
        return None;
    }
    // A poster's "HERBSTFEST" reads as "Herbstfest" in a calendar.
    let shouting = text == text.to_uppercase() && THREE_CAPITALS.test(&text);
    let cased = if shouting {
        let lower = text.to_lowercase();
        let mut out = String::with_capacity(lower.len());
        let mut last = 0;
        for hit in WORD_START.all(&lower) {
            let letter = hit.group_start(2).unwrap_or(hit.start());
            out.push_str(&lower[last..letter]);
            out.extend(hit.group_or_empty(2).chars().flat_map(char::to_uppercase));
            last = hit.end();
        }
        out.push_str(&lower[last..]);
        out
    } else {
        text
    };
    let title = if cased.chars().count() > MAX_TITLE {
        let cut: String = cased.chars().take(MAX_TITLE - 1).collect();
        format!("{}…", cut.trim_end_matches(is_js_space))
    } else {
        cased
    };
    Some(capitalized(&title))
}

static END_PUNCTUATION: Lazy = Lazy::new(|| Re::new(r"[?!]+\s*$", "u"));

/// The subject without "Re:" and without the dates in it: "Spieleabend am Freitag?" → "Spieleabend".
pub fn subject_title(subject: &str, reference: &str, locale: &str) -> String {
    let mut text = REPLY_PREFIX.replace_first(subject, "");
    let slash_order = slash_order_for(guess_language(&text), locale);
    let mut found = find_dates(&text, ParseOptions { reference, slash_order });
    found.sort_by_key(|hit| std::cmp::Reverse(hit.from));
    for hit in found {
        text = format!("{} {}", &text[..hit.from], &text[hit.to..]);
    }
    // "am" before a removed weekday, "?" at the end.
    trim_edges(&END_PUNCTUATION.replace_first(&text, ""))
}

/// Up to `count` lines before and after the hit's line.
fn nearby_lines(text: &str, from: usize, to: usize, count: usize) -> (Vec<&str>, Vec<&str>) {
    let (start, end) = line_bounds(text, from, to);
    let before: Vec<&str> = slice(text, start.saturating_sub(600), start.saturating_sub(1)).split('\n').collect();
    let before = before[before.len().saturating_sub(count)..].to_vec();
    let after = slice(text, end + 1, end + 600).split('\n').take(count).collect();
    (before, after)
}

static VERB_IN_FRONT: Lazy = Lazy::new(|| {
    Re::new(r"^[\s,:–—-]*(?:(?:ist|sind|wird|findet|gibt es|gibt's|is|there is|we have|haben wir)\s+)+", "iu")
});
static PLACE_BEHIND: Lazy =
    Lazy::new(|| Re::new(r"\s(?:im|in der|in dem|in|at the|at|auf dem|auf der|bei|beim|statt)(?:\s.*)?$", "su"));
static NAME_START: Lazy = Lazy::new(|| Re::new(r"^[\s,:–—-]*(\p{Lu}|\d)", "u"));
static LINE_ENDS_LABEL: Lazy = Lazy::new(|| Re::new(r"[,:]$", "u"));

fn title_for(text: &str, hit: &FoundDate, subject: &str) -> String {
    let (start, end) = sentence_bounds(text, hit.from, hit.to);
    let (before, after) = nearby_lines(text, hit.from, hit.to, 4);
    for line in before.iter().rev().chain(after.iter()) {
        if let Some(label) = TITLE_LABEL.exec(line)
            && let Some(title) = as_title(label.group_or_empty(2))
        {
            return title;
        }
    }
    if let Some(left) = as_title(&text[start..hit.from]) {
        return left;
    }
    // What follows only names the thing when it starts like a name ("… Sommerfest im Park").
    let right_text = PLACE_AFTER.replace_first(&text[hit.to..end.max(hit.to)], " ");
    // "… ist Flohmarkt im Hof": the name, without the verb in front or the place behind.
    let right_text = VERB_IN_FRONT.replace_first(&right_text, " ");
    let right_text = PLACE_BEHIND.replace_first(&right_text, "");
    if NAME_START.test(&right_text)
        && let Some(right) = as_title(&right_text)
    {
        return right;
    }
    // A short line just above: the heading of the block the date stands in.
    for line in before.iter().rev().take(2) {
        let trimmed = trim(line);
        if trimmed.is_empty() {
            continue;
        }
        if LINE_ENDS_LABEL.test(trimmed) || GREETING.test(trimmed) || FIELD_LINE.test(trimmed) {
            break;
        }
        if let Some(heading) = as_title(trimmed)
            && trimmed.encode_utf16().count() <= 60
        {
            return heading;
        }
        break;
    }
    subject.to_string()
}

static TRAILING_LIST_MARKS: Lazy = Lazy::new(|| Re::new(r"[.;,]+$", "u"));
static TRAILING_MARKS: Lazy = Lazy::new(|| Re::new(r"[,;:]+$", "u"));
static TRAILING_DOT: Lazy = Lazy::new(|| Re::new(r"(?<!\p{Lu}\p{Ll}?)\.$", "u"));

/// A place name as the patterns read it, without the marks around it.
fn place_name(raw: &str) -> String {
    TRAILING_DOT.replace_first(&TRAILING_MARKS.replace_first(trim(raw), ""), "")
}

fn location_for(text: &str, hit: &FoundDate) -> Option<String> {
    let (before, after) = nearby_lines(text, hit.from, hit.to, 4);
    let (start, end) = line_bounds(text, hit.from, hit.to);
    let own_line = &text[start..end];
    for line in std::iter::once(&own_line).chain(after.iter()).chain(before.iter().rev()) {
        if let Some(label) = PLACE_LABEL.exec(line) {
            return Some(TRAILING_LIST_MARKS.replace_first(trim(label.group_or_empty(2)), ""));
        }
    }
    let (sentence_start, sentence_end) = sentence_bounds(text, hit.from, hit.to);
    if let Some(place) = PLACE_AFTER.exec(&text[hit.to..sentence_end.max(hit.to)]) {
        let name = place_name(place.group_or_empty(1));
        if is_place(&name) {
            return Some(name);
        }
    }
    // Elsewhere in the sentence, as long as it isn't one of the phrases that only look like a place.
    let sentence = format!("{} {}", &text[sentence_start..hit.from], &text[hit.to..sentence_end.max(hit.to)]);
    for place in PLACE_IN.all(&sentence) {
        let name = place_name(place.group_or_empty(1));
        if is_place(&name) {
            return Some(name);
        }
    }
    None
}

static TRAILING_PUNCTUATION: Lazy = Lazy::new(|| Re::new(r"[.,;:]+$", "u"));

/// A name worth putting in the place field: not a phrase like "im Anhang", nor a bare "im Dorf".
fn is_place(name: &str) -> bool {
    let parts = split_spaces(name);
    let first = TRAILING_PUNCTUATION.replace_first(parts[0], "");
    if NOT_A_PLACE.test(&first) {
        return false;
    }
    !(parts.len() == 1 && GENERIC_PLACE.test(&first))
}

fn quote_for(text: &str, hit: &FoundDate) -> String {
    let (start, end) = sentence_bounds(text, hit.from, hit.to);
    let quote = trim(&collapse_spaces(&text[start..end])).to_string();
    if quote.chars().count() <= 240 {
        return quote;
    }
    let lead = text[start..hit.from].chars().count().saturating_sub(100);
    let part: String = text[start..].chars().skip(lead).take(230).collect();
    format!("{}{}…", if lead > 0 { "…" } else { "" }, trim(&collapse_spaces(&part)))
}

fn clock_text(clock: Clock) -> String {
    format!("{:02}:{:02}", clock.h, clock.min)
}

struct Times {
    start: WallTime,
    end: WallTime,
    all_day: bool,
    end_known: bool,
}

fn wall_times(hit: &FoundDate) -> Times {
    let last_day = hit.end_date.as_deref().unwrap_or(&hit.start_date);
    let Some(start_time) = hit.start_time else {
        return Times {
            start: format!("{}T00:00:00", hit.start_date),
            end: format!("{}T00:00:00", add_days(last_day, 1)),
            all_day: true,
            end_known: hit.end_date.is_some(),
        };
    };
    let start = with_clock(&hit.start_date, &clock_text(start_time));
    if let Some(end_time) = hit.end_time {
        let mut end = with_clock(last_day, &clock_text(end_time));
        // "22–2 Uhr" goes past midnight.
        if end <= start {
            end = with_clock(&add_days(last_day, 1), &clock_text(end_time));
        }
        return Times { start, end, all_day: false, end_known: true };
    }
    if let Some(end_date) = &hit.end_date {
        let end = with_clock(end_date, &clock_text(start_time));
        return Times { start, end, all_day: false, end_known: true };
    }
    let (hours, min) = (start_time.h + 1, start_time.min);
    let end = if hours >= 24 {
        with_clock(&add_days(&hit.start_date, 1), &clock_text(Clock { h: hours - 24, min }))
    } else {
        with_clock(&hit.start_date, &clock_text(Clock { h: hours, min }))
    };
    Times { start, end, all_day: false, end_known: false }
}

fn base(kind: DateKind) -> f64 {
    match kind {
        DateKind::Iso => 0.85,
        DateKind::Textual => 0.8,
        DateKind::Numeric | DateKind::Slash | DateKind::RelativeDay => 0.7,
        DateKind::NumericWeak | DateKind::Weekday => 0.5,
        DateKind::SlashWeak => 0.45,
    }
}

fn confidence_of(hit: &FoundDate, line: &str) -> f64 {
    let mut score = base(hit.kind);
    if hit.kind == DateKind::Numeric && hit.year_given {
        score += 0.05;
    }
    if hit.start_time.is_some() {
        score += 0.1;
    }
    if hit.end_date.is_some() || hit.end_time.is_some() {
        score += 0.05;
    }
    if EVENT_CUES.test(line) {
        score += 0.1;
    }
    if hit.ambiguous {
        score -= 0.15;
    }
    if hit.weekday_mismatch {
        score -= 0.35;
    }
    (score.clamp(0.0, 1.0) * 100.0 + 0.5).floor() / 100.0
}

/// The ranges sorted and joined, so hits in text order can walk them once.
fn joined(ranges: &[Range]) -> Vec<Range> {
    let mut sorted: Vec<Range> = ranges.iter().copied().filter(|(start, end)| end > start).collect();
    sorted.sort_by_key(|range| range.0);
    let mut out: Vec<Range> = Vec::new();
    for (start, end) in sorted {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

fn is_number_kind(hit: &FoundDate) -> bool {
    matches!(
        hit.kind,
        DateKind::Numeric | DateKind::NumericWeak | DateKind::Slash | DateKind::SlashWeak | DateKind::Iso
    )
}

/// The appointments a text offers, in text order, the same one only once.
pub fn detect_events(text: &str, options: &DetectOptions<'_>) -> Vec<DetectedEvent> {
    let language = guess_language(text);
    let found = find_dates(
        text,
        ParseOptions { reference: options.reference, slash_order: slash_order_for(language, options.locale) },
    );
    let reference_day = date_of(options.reference);
    let subject = subject_title(options.subject, options.reference, options.locale);
    // In the order first found, like a JavaScript Map: a better hit takes the place of the first.
    let mut events: Vec<DetectedEvent> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let excluded = joined(options.excluded);
    let mut next = 0;
    let mut looked = 0;
    for hit in &found {
        // Hits come in text order (by start); a range ending before this one's start is done with.
        while next < excluded.len() && excluded[next].1 <= hit.from {
            next += 1;
        }
        if next < excluded.len() && hit.to > excluded[next].0 {
            continue;
        }
        looked += 1;
        if looked > MAX_HITS {
            break;
        }
        let (line_start, line_end) = line_bounds(text, hit.from, hit.to);
        let before = &text[back(text, hit.from, 40).max(line_start)..hit.from];
        let after = &text[hit.to..super::words::text::ahead(text, hit.to, 8).min(line_end).max(hit.to)];
        if is_number_kind(hit)
            && (NUMBER_LABEL.test(before)
                || CURRENCY_NEAR.test(after)
                || CURRENCY_NEAR.test(before)
                || DIGITS_BEFORE.test(before))
        {
            continue;
        }
        if DATE_LABEL.test(before) {
            continue;
        }
        // The mail's own date, as newsletters print it at the top.
        if hit.start_time.is_none()
            && hit.end_date.is_none()
            && hit.start_date == reference_day
            && hit.kind != DateKind::RelativeDay
        {
            continue;
        }
        if diff_days(&reference_day, &hit.start_date) > 2 * 366 {
            continue;
        }
        let line = &text[line_start..line_end];
        if is_billing_period(hit, &reference_day, line, text) {
            continue;
        }
        let times = wall_times(hit);
        let confidence = confidence_of(hit, line);
        if confidence < MIN_CONFIDENCE {
            continue;
        }
        let key = format!("{}|{}", times.start, times.end);
        let known = by_key.get(&key).copied();
        if known.is_some_and(|index| events[index].confidence >= confidence) {
            continue;
        }
        // A time that already came when the mail arrived, with no end named, is the mail telling
        // what happened ("abgeholt am … um 20:58", "login at 07:14 UTC"), not an appointment.
        let past = if times.all_day {
            date_of(&times.end) <= reference_day
        } else {
            times.end.as_str() <= options.reference || (!times.end_known && times.start.as_str() <= options.reference)
        };
        let event = DetectedEvent {
            key: key.clone(),
            from: hit.from as i64,
            to: hit.to as i64,
            text: text[hit.from..hit.to].to_string(),
            start: times.start,
            end: times.end,
            all_day: times.all_day,
            end_known: times.end_known,
            time_zone: hit.time_zone.clone(),
            confidence,
            title: title_for(text, hit, &subject),
            location: location_for(text, hit),
            quote: quote_for(text, hit),
            past,
            ambiguous: hit.ambiguous,
            weekday_mismatch: hit.weekday_mismatch,
            source: options.source,
            description: None,
            url: None,
            refined: false,
            deadline: deadline_for(text, hit),
        };
        match known {
            Some(index) => events[index] = event,
            None => {
                by_key.insert(key, events.len());
                events.push(event);
            }
        }
    }
    events.sort_by_key(|event| event.from);
    if events.len() <= options.max {
        return events;
    }
    // Too many: the likeliest ones, still in text order.
    let mut by_confidence: Vec<usize> = (0..events.len()).collect();
    by_confidence.sort_by(|&a, &b| events[b].confidence.total_cmp(&events[a].confidence));
    let mut keep = vec![false; events.len()];
    for index in by_confidence.into_iter().take(options.max) {
        keep[index] = true;
    }
    events.into_iter().zip(keep).filter_map(|(event, keep)| keep.then_some(event)).collect()
}

static LABEL_END: Lazy = Lazy::new(|| Re::new(r":\s*$", "u"));

fn deadline_for(text: &str, hit: &FoundDate) -> bool {
    let (start, end) = sentence_bounds(text, hit.from, hit.to);
    // A label on the line above counts too: "Zahlungsziel:\n15.10.2026".
    let (line_start, _) = line_bounds(text, hit.from, hit.to);
    let label =
        if start == line_start { nearby_lines(text, hit.from, hit.to, 1).0.first().copied().unwrap_or("") } else { "" };
    let before = &text[start..hit.from];
    is_deadline(before, &text[hit.to..end.max(hit.to)])
        || (trim(before).is_empty() && LABEL_END.test(label) && is_deadline(label, ""))
}

fn is_billing_period(hit: &FoundDate, reference_day: &str, line: &str, text: &str) -> bool {
    let Some(end_date) = &hit.end_date else { return false };
    if hit.start_time.is_some() || diff_days(&hit.start_date, end_date) < 27 {
        return false;
    }
    let offset = diff_days(reference_day, &hit.start_date);
    if !(-45..=3).contains(&offset) || EVENT_CUES.test(line) {
        return false;
    }
    BILLING.test(slice(text, hit.from.saturating_sub(300), hit.to + 300))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail_dates::structure::boilerplate;

    const REFERENCE: &str = "2026-09-29T10:00:00";

    fn options() -> DetectOptions<'static> {
        DetectOptions::new(REFERENCE, "Hallo", "de-DE")
    }

    fn detect(text: &str) -> Vec<DetectedEvent> {
        detect_events(text, &options())
    }

    fn only_with(text: &str, options: DetectOptions<'_>) -> DetectedEvent {
        let events = detect_events(text, &options);
        assert_eq!(events.len(), 1, "{text}: {events:#?}");
        events.into_iter().next().unwrap()
    }

    fn only(text: &str) -> DetectedEvent {
        only_with(text, options())
    }

    #[test]
    fn turns_a_range_into_an_all_day_event_with_an_exclusive_end() {
        let event = only("Prime Day deals vom 6. – 9. Okt");
        assert_eq!(event.start, "2026-10-06T00:00:00");
        assert_eq!(event.end, "2026-10-10T00:00:00");
        assert!(event.all_day);
        assert!(event.end_known);
        assert_eq!(event.title, "Prime Day deals");
        assert_eq!(event.text, "6. – 9. Okt");
        assert!(!event.past);
    }

    #[test]
    fn doesnt_take_a_lone_leading_conjunction_for_the_title() {
        let event = only_with(
            "And next Tuesday at 6pm we still wanted to call",
            DetectOptions { subject: "Hello", locale: "en-US", ..options() },
        );
        assert_ne!(event.title, "And");
    }

    #[test]
    fn gives_a_time_without_an_end_one_hour() {
        let event = only("Konzert am Freitag, 16.10. um 19:30 Uhr im Café Lindenblüte.");
        assert_eq!(event.start, "2026-10-16T19:30:00");
        assert_eq!(event.end, "2026-10-16T20:30:00");
        assert!(!event.all_day);
        assert!(!event.end_known);
        assert_eq!(event.title, "Konzert");
        assert_eq!(event.location.as_deref(), Some("Café Lindenblüte"));
    }

    #[test]
    fn goes_past_midnight_when_the_end_comes_before_the_start() {
        let event = only("Party am 17.10. von 22 bis 2 Uhr");
        assert_eq!(event.start, "2026-10-17T22:00:00");
        assert_eq!(event.end, "2026-10-18T02:00:00");
    }

    #[test]
    fn keeps_the_zone_the_mail_names() {
        assert_eq!(only("Webinar on Oct 6 at 3pm PT").time_zone.as_deref(), Some("America/Los_Angeles"));
    }

    #[test]
    fn is_surer_about_a_full_date_with_a_time_than_about_a_weekday() {
        let full = only("Termin am 16.10.2026 um 14 Uhr");
        let weekday = only("Treffen wir uns am Freitag?");
        assert!(full.confidence > 0.85);
        assert!(weekday.confidence < full.confidence);
        assert!(weekday.confidence >= 0.35);
    }

    #[test]
    fn trusts_a_date_less_when_its_weekday_doesnt_fit() {
        assert!(only("Freitag, 17.10.2026").confidence < only("Samstag, 17.10.2026").confidence);
    }

    #[test]
    fn lists_every_hit_once_in_text_order() {
        let events = detect(
            "Probe am 12.10. um 18 Uhr.\nGeneralprobe am 14.10. um 18 Uhr.\nPremiere am 16.10. um 20 Uhr.\nNochmal: Premiere am 16.10. um 20 Uhr!",
        );
        let titles: Vec<&str> = events.iter().map(|event| event.title.as_str()).collect();
        assert_eq!(titles, ["Probe", "Generalprobe", "Premiere"]);
    }

    #[test]
    fn keeps_at_most_max_the_likeliest_ones() {
        let text = (1..=30).map(|day| format!("Termin {day}: {day}.10.2026 um 10 Uhr")).collect::<Vec<_>>().join("\n");
        assert_eq!(detect_events(&text, &DetectOptions { max: 5, ..options() }).len(), 5);
        assert_eq!(detect(&text).len(), 20);
    }

    #[test]
    fn marks_what_was_over_before_the_mail_came() {
        assert!(only("Das Treffen am 25.9. war super, danke!").past);
        assert!(only("heute um 8 Uhr").past);
        assert!(!only("heute um 18 Uhr").past);
    }

    #[test]
    fn marks_ambiguous_slash_dates_and_trusts_them_less() {
        let event = only_with("Meeting 10/12/2026 3pm", DetectOptions { locale: "en-US", ..options() });
        assert_eq!(event.start, "2026-10-12T15:00:00");
        assert!(event.ambiguous);
        let british = only_with("The meeting is on 10/12/2026 at 3pm", DetectOptions { locale: "en-GB", ..options() });
        assert_eq!(british.start, "2026-12-10T15:00:00");
        let german =
            only_with("Das Meeting ist am 10/12/2026 um 15 Uhr", DetectOptions { locale: "en-US", ..options() });
        assert_eq!(german.start, "2026-12-10T15:00:00");
    }

    #[test]
    fn false_alarms() {
        for text in [
            "Bestellnummer: 12.10.2026",
            "Order no. 10/12/2026",
            "Tel.: 12.10.20",
            "Rechnungsdatum: 12.10.2026",
            "Invoice date: Oct 12, 2026",
            "Ihre Bestellung vom 12.09.2026 ist unterwegs",
            "Stand: 01.10.2026",
            "Kunden-Nr. 17.10.2026",
            "Gesendet: 28.09.2026",
            "Preis: 12.10 €",
            "Das kostet €12.10.",
            "Version 2.10.",
            "Kapitel 3.4.",
        ] {
            assert!(detect(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn skips_the_mails_own_date() {
        assert!(detect("Newsletter vom 29.09.2026\nHallo!").is_empty());
        assert!(detect("Newsletter 29.09.2026").is_empty());
        // With a time it is an appointment today.
        assert_eq!(detect("Heute, 29.09.2026 um 18 Uhr: Lesung").len(), 1);
    }

    #[test]
    fn skips_dates_more_than_two_years_out() {
        assert!(detect("Garantie bis 31.12.2031").is_empty());
    }

    #[test]
    fn leaves_out_excluded_ranges() {
        let text = "Neu: Termin am 16.10. um 10 Uhr\n> Alter Termin am 20.10. um 10 Uhr";
        let excluded = boilerplate(text, false);
        let events = detect_events(text, &DetectOptions { excluded: &excluded, ..options() });
        let starts: Vec<&str> = events.iter().map(|event| event.start.as_str()).collect();
        assert_eq!(starts, ["2026-10-16T10:00:00"]);
    }

    #[test]
    fn titles() {
        for (text, title) in [
            ("Prime Day deals vom 6. – 9. Okt", "Prime Day deals"),
            ("Das Sommerfest findet am 17.10. statt.", "Sommerfest"),
            ("The webinar starts on Oct 6 at 3pm.", "Webinar"),
            ("Unser Flohmarkt: Sa 17.10. ab 9 Uhr", "Flohmarkt"),
            ("Was: Lesung mit Mia\nWann: 17.10. um 19 Uhr", "Lesung mit Mia"),
            ("Herbstfest\nSa 17.10. ab 14 Uhr im Stadtpark", "Herbstfest"),
        ] {
            assert_eq!(only(text).title, title, "{text}");
        }
    }

    #[test]
    fn uses_the_subject_without_its_dates_when_the_sentence_names_nothing() {
        let event = only_with(
            "Wir wollen Freitag ab 19 Uhr zocken.",
            DetectOptions { subject: "Re: Spieleabend am Freitag?", ..options() },
        );
        assert_eq!(event.title, "Spieleabend");
    }

    #[test]
    fn does_not_take_a_greeting_for_a_heading() {
        let event = only_with(
            "Hallo Mini,\nkannst du am 17.10. um 10 Uhr?",
            DetectOptions { subject: "Kurze Frage", ..options() },
        );
        assert_eq!(event.title, "Kurze Frage");
    }

    #[test]
    fn cleans_subjects() {
        assert_eq!(subject_title("AW: WG: Grillen am Samstag, 17.10.!", REFERENCE, "de-DE"), "Grillen");
        assert_eq!(subject_title("Fwd: Webinar on Oct 6", REFERENCE, "en-US"), "Webinar");
        // Nothing but a date: no title at all rather than the date again.
        assert_eq!(subject_title("Re: am 17.10.", REFERENCE, "de-DE"), "");
    }

    #[test]
    fn places() {
        for (text, place) in [
            ("Lesung am 17.10. um 19 Uhr\nOrt: Stadtbibliothek, Raum 2", "Stadtbibliothek, Raum 2"),
            ("Where: Main Hall\nWhen: Oct 6 at 3pm", "Main Hall"),
            ("Treffen am 17.10. um 19 Uhr im Café Lindenblüte", "Café Lindenblüte"),
            ("Meetup on Oct 6 at 6pm at the Grand Hall", "Grand Hall"),
            ("Am Freitag, 16.10. um 19:30 Uhr liest Leni im Café Lindenblüte aus ihrem Buch.", "Café Lindenblüte"),
            ("Leni reads at Café Lindenblüte on Friday, October 16 at 7:30pm.", "Café Lindenblüte"),
        ] {
            assert_eq!(only(text).location.as_deref(), Some(place), "{text}");
        }
    }

    #[test]
    fn finds_no_place_where_none_is_said() {
        assert_eq!(only("Termin am 17.10. um 19 Uhr").location, None);
    }

    #[test]
    fn takes_no_everyday_phrase_for_a_place() {
        for text in [
            "Im Anhang die Einladung für den 17.10. um 19 Uhr.",
            "Die Party am 17.10. um 19 Uhr steht in der Regel fest.",
            "Bei Fragen zum Termin am 17.10. um 19 Uhr melde dich.",
            "The call on Oct 6 at 3pm is at the Moment still on.",
        ] {
            assert_eq!(only(text).location, None, "{text}");
        }
    }

    #[test]
    fn writes_a_posters_shouting_title_like_a_name() {
        assert_eq!(only("HERBSTFEST\nSa 17.10. · 14–18 Uhr").title, "Herbstfest");
        assert_eq!(only("SUMMER OPEN-AIR\nSat Oct 17 · 2–6pm").title, "Summer Open-Air");
    }

    #[test]
    fn quotes_the_sentence_the_date_stands_in() {
        let event = only("Hallo! Das Sommerfest ist am 17.10. um 14 Uhr. Bring Kuchen mit.");
        assert_eq!(event.quote, "Das Sommerfest ist am 17.10. um 14 Uhr.");
    }

    #[test]
    fn keeps_quotes_short_for_long_lines() {
        let event = only(&format!("{}am 17.10. um 14 Uhr {}", "bla ".repeat(100), "bla ".repeat(100)));
        assert!(event.quote.chars().count() <= 240);
        assert!(event.quote.contains("17.10."));
    }

    #[test]
    fn guesses_german_and_english() {
        assert_eq!(guess_language("Wir sehen uns am Freitag und bringen die Snacks mit"), Some(Language::De));
        assert_eq!(guess_language("We will see you on Friday and bring the snacks"), Some(Language::En));
        assert_eq!(guess_language("12345"), None);
    }

    #[test]
    fn orders_slash_dates_by_language_and_region() {
        use SlashOrder::{DayFirst, MonthFirst};
        assert_eq!(slash_order_for(Some(Language::De), "en-US"), DayFirst);
        assert_eq!(slash_order_for(Some(Language::En), "en-US"), MonthFirst);
        assert_eq!(slash_order_for(Some(Language::En), "de-DE"), MonthFirst);
        assert_eq!(slash_order_for(Some(Language::En), "en-GB"), DayFirst);
        assert_eq!(slash_order_for(None, "en-US"), MonthFirst);
        assert_eq!(slash_order_for(None, "fr-FR"), DayFirst);
    }

    #[test]
    fn writes_the_apps_wire_format() {
        let event = only("Party am 17.10. von 22 bis 2 Uhr");
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["allDay"], false);
        assert_eq!(json["endKnown"], true);
        assert_eq!(json["source"], "text");
        assert_eq!(json["weekdayMismatch"], false);
    }
}
