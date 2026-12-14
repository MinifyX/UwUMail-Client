//! The search field's little language: `from:` `to:` `subject:` `has:attachment` `is:unread`
//! `is:flagged` `before:YYYY-MM-DD` `after:YYYY-MM-DD`, `"exact phrases"` and free words.
//!
//! One parser for every place that searches: the local store (full-text index and columns),
//! IMAP `SEARCH` and JMAP `Email/query`. Anything that isn't a known operator with a valid value
//! (`foo:bar`, `before:someday`) is searched for as text, so nothing typed is silently dropped.
//!
//! The page keeps a copy of the parser (apps/desktop/src/lib/searchQuery.ts) for the help in the
//! search field and the demo backend; this one is the reference. [`SEARCH_OPERATORS`],
//! [`SearchQuery::matches`] and [`with_search_term`] are what that copy has besides.

use chrono::{NaiveDate, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};

/// What a search asks for. Every part must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Free words and quoted phrases (a phrase keeps its spaces).
    pub words: Vec<String>,
    pub from: Vec<String>,
    /// To or Cc.
    pub to: Vec<String>,
    pub subject: Vec<String>,
    pub has_attachment: bool,
    pub unread: bool,
    pub flagged: bool,
    /// Mail from before this day (local time), the day itself not included.
    pub before: Option<NaiveDate>,
    /// Mail from this day (local time) on.
    pub after: Option<NaiveDate>,
}

/// An operator the search field's help lists, with an example to insert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SearchOperator {
    pub key: &'static str,
    pub example: &'static str,
}

/// The operators the help lists, in its order.
pub const SEARCH_OPERATORS: [SearchOperator; 9] = [
    SearchOperator { key: "from", example: "from:" },
    SearchOperator { key: "to", example: "to:" },
    SearchOperator { key: "subject", example: "subject:" },
    SearchOperator { key: "phrase", example: "\"\"" },
    SearchOperator { key: "hasAttachment", example: "has:attachment" },
    SearchOperator { key: "unread", example: "is:unread" },
    SearchOperator { key: "flagged", example: "is:flagged" },
    SearchOperator { key: "after", example: "after:" },
    SearchOperator { key: "before", example: "before:" },
];

/// A mail as the demo backend searches it: plain text, no index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Searchable {
    pub subject: String,
    pub from: String,
    pub to: String,
    pub body: String,
    /// ISO date.
    pub date: String,
    pub seen: bool,
    pub flagged: bool,
    pub attachments: u32,
}

/// The search text with `term` added at the end, one space apart.
pub fn with_search_term(search: &str, term: &str) -> String {
    // Whitespace as the page's `\s` sees it.
    let trimmed = search.trim_end_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    if trimmed.is_empty() { term.to_string() } else { format!("{trimmed} {term}") }
}

/// Epoch milliseconds of an ISO date: with an offset, without one as local time in `zone`, or a
/// bare day as UTC midnight (how a browser's `Date` reads them).
fn epoch_millis<Tz: TimeZone>(date: &str, zone: &Tz) -> Option<i64> {
    if let Ok(time) = chrono::DateTime::parse_from_rfc3339(date) {
        return Some(time.timestamp_millis());
    }
    if let Ok(local) = NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M"))
    {
        return zone.from_local_datetime(&local).earliest().map(|time| time.timestamp_millis());
    }
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(day.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis())
}

/// Longest value kept per term; a search field has no business holding more.
const TERM_MAX: usize = 200;
/// Terms kept per search, so a pasted novel can't become a huge query.
const TERMS_MAX: usize = 32;

/// Splits the input into terms: `word`, `"a phrase"`, `op:value`, `op:"a value"`. An unclosed
/// quote runs to the end.
fn terms(input: &str) -> Vec<(Option<String>, String)> {
    let mut terms = Vec::new();
    let mut chars = input.chars().peekable();
    let quoted = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        let mut value = String::new();
        for c in chars.by_ref() {
            if c == '"' {
                break;
            }
            value.push(c);
        }
        value
    };
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            terms.push((None, quoted(&mut chars)));
            continue;
        }
        let mut word = String::new();
        let mut operator = None;
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            chars.next();
            if c == ':' && operator.is_none() && !word.is_empty() && word.chars().all(|c| c.is_ascii_alphabetic()) {
                operator = Some(std::mem::take(&mut word));
                if chars.peek() == Some(&'"') {
                    chars.next();
                    word = quoted(&mut chars);
                    break;
                }
                continue;
            }
            word.push(c);
        }
        terms.push((operator, word));
    }
    terms
}

/// `YYYY-MM-DD` exactly (four-digit year, as the page's parser takes it), so IMAP and JMAP get
/// dates they can read.
fn date(value: &str) -> Option<NaiveDate> {
    let bytes = value.as_bytes();
    let shape = bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| if i == 4 || i == 7 { *b == b'-' } else { b.is_ascii_digit() });
    shape.then(|| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()).flatten()
}

impl SearchQuery {
    pub fn parse(input: &str) -> Self {
        let mut query = Self::default();
        for (operator, value) in terms(input).into_iter().take(TERMS_MAX) {
            let value: String =
                value.chars().map(|c| if c.is_control() { ' ' } else { c }).take(TERM_MAX).collect::<String>();
            let value = value.trim().to_string();
            let lower = value.to_lowercase();
            let known = match operator.as_deref().map(str::to_ascii_lowercase).as_deref() {
                None => false,
                Some("from") if !value.is_empty() => {
                    query.from.push(value.clone());
                    true
                }
                Some("to") if !value.is_empty() => {
                    query.to.push(value.clone());
                    true
                }
                Some("subject") if !value.is_empty() => {
                    query.subject.push(value.clone());
                    true
                }
                Some("has") if matches!(lower.as_str(), "attachment" | "attachments") => {
                    query.has_attachment = true;
                    true
                }
                Some("is") if lower == "unread" => {
                    query.unread = true;
                    true
                }
                Some("is") if matches!(lower.as_str(), "flagged" | "starred") => {
                    query.flagged = true;
                    true
                }
                Some("before") => date(&value).map(|day| query.before = Some(day)).is_some(),
                Some("after") => date(&value).map(|day| query.after = Some(day)).is_some(),
                Some(_) => false,
            };
            if known {
                continue;
            }
            // Not an operator after all: the whole term is text.
            let text = match operator {
                Some(operator) => format!("{operator}:{value}"),
                None => value,
            };
            if !text.trim().is_empty() {
                query.words.push(text);
            }
        }
        query
    }

    /// Nothing to look for at all.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Only text: no operator that a list filter or a date would cover.
    pub fn has_text(&self) -> bool {
        !(self.words.is_empty() && self.from.is_empty() && self.to.is_empty() && self.subject.is_empty())
    }

    /// The FTS5 query for the text parts, every term a prefix: `leni from:shop` →
    /// `"leni"* sender : "shop"*`. Quotes inside terms are dropped, so the input can't break out.
    pub fn fts(&self) -> Option<String> {
        let phrase = |text: &str| {
            let clean = text.replace('"', " ");
            let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
            (!clean.is_empty()).then(|| format!("\"{clean}\"*"))
        };
        let mut parts: Vec<String> = self.words.iter().filter_map(|w| phrase(w)).collect();
        for (column, values) in [("sender", &self.from), ("recipients", &self.to), ("subject", &self.subject)] {
            parts.extend(values.iter().filter_map(|v| phrase(v)).map(|p| format!("{column} : {p}")));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// The `before:`/`after:` days as Unix seconds in `zone`: mail is older than the first, and
    /// not older than the second.
    pub fn bounds<Tz: TimeZone>(&self, zone: &Tz) -> (Option<i64>, Option<i64>) {
        let start = |day: NaiveDate| {
            let midnight = day.and_hms_opt(0, 0, 0)?;
            // A day that starts in a time change starts at its first existing moment.
            zone.from_local_datetime(&midnight)
                .earliest()
                .or_else(|| zone.from_local_datetime(&(midnight + chrono::TimeDelta::hours(1))).earliest())
                .map(|time| time.timestamp())
        };
        (self.before.and_then(start), self.after.and_then(start))
    }

    /// Whether a mail matches, by plain substring and the days in `zone` (the demo backend,
    /// which has no index). A date that can't be read matches no `before:` or `after:`.
    pub fn matches<Tz: TimeZone>(&self, mail: &Searchable, zone: &Tz) -> bool {
        let has = |haystack: &str, needle: &str| haystack.to_lowercase().contains(&needle.to_lowercase());
        let all = [mail.subject.as_str(), &mail.from, &mail.to, &mail.body].join("\n");
        let time = epoch_millis(&mail.date, zone);
        let (before, after) = self.bounds(zone);
        self.words.iter().all(|word| has(&all, word))
            && self.from.iter().all(|value| has(&mail.from, value))
            && self.to.iter().all(|value| has(&mail.to, value))
            && self.subject.iter().all(|value| has(&mail.subject, value))
            && (!self.has_attachment || mail.attachments > 0)
            && (!self.unread || !mail.seen)
            && (!self.flagged || mail.flagged)
            && (self.before.is_none() || time.zip(before).is_some_and(|(time, before)| time < before * 1000))
            && (self.after.is_none() || time.zip(after).is_some_and(|(time, after)| time >= after * 1000))
    }

    /// IMAP `SEARCH` criteria. Without any, every message (`ALL`); `has:attachment` has no IMAP
    /// criterion and is checked here afterwards.
    pub fn imap_criteria(&self, quote: impl Fn(&str) -> String) -> String {
        let mut parts = Vec::new();
        parts.extend(self.words.iter().map(|w| format!("TEXT {}", quote(w))));
        parts.extend(self.from.iter().map(|v| format!("FROM {}", quote(v))));
        parts.extend(self.to.iter().map(|v| format!("OR TO {0} CC {0}", quote(v))));
        parts.extend(self.subject.iter().map(|v| format!("SUBJECT {}", quote(v))));
        if self.unread {
            parts.push("UNSEEN".into());
        }
        if self.flagged {
            parts.push("FLAGGED".into());
        }
        let imap_date = |day: NaiveDate| day.format("%-d-%b-%Y").to_string();
        if let Some(day) = self.before {
            parts.push(format!("BEFORE {}", imap_date(day)));
        }
        if let Some(day) = self.after {
            parts.push(format!("SINCE {}", imap_date(day)));
        }
        if parts.is_empty() { "ALL".into() } else { parts.join(" ") }
    }

    /// A JMAP `Email/query` filter, the days in `zone`.
    pub fn jmap_filter<Tz: TimeZone>(&self, mailbox: Option<&str>, zone: &Tz) -> serde_json::Value {
        use serde_json::json;
        let mut conditions = Vec::new();
        conditions.extend(self.words.iter().map(|w| json!({ "text": w })));
        conditions.extend(self.from.iter().map(|v| json!({ "from": v })));
        conditions
            .extend(self.to.iter().map(|v| json!({ "operator": "OR", "conditions": [{ "to": v }, { "cc": v }] })));
        conditions.extend(self.subject.iter().map(|v| json!({ "subject": v })));
        if self.has_attachment {
            conditions.push(json!({ "hasAttachment": true }));
        }
        if self.unread {
            conditions.push(json!({ "notKeyword": "$seen" }));
        }
        if self.flagged {
            conditions.push(json!({ "hasKeyword": "$flagged" }));
        }
        let utc = |seconds: i64| {
            chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        };
        let (before, after) = self.bounds(zone);
        if let Some(before) = before.and_then(utc) {
            conditions.push(json!({ "before": before }));
        }
        if let Some(after) = after.and_then(utc) {
            conditions.push(json!({ "after": after }));
        }
        if let Some(mailbox) = mailbox {
            conditions.push(json!({ "inMailbox": mailbox }));
        }
        match conditions.len() {
            0 => json!({}),
            1 => conditions.remove(0),
            _ => json!({ "operator": "AND", "conditions": conditions }),
        }
    }
}

/// One piece of a search as the search field's chips show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchPart {
    Unread,
    Flagged,
    Attachment,
    From(String),
    To(String),
    Subject(String),
    After(NaiveDate),
    Before(NaiveDate),
    Word(String),
}

/// `"value"` when it has to be quoted to come back as one term; a value can't hold a quote.
fn quote_if(value: &str, needed: bool) -> String {
    if needed { format!("\"{}\"", value.replace('"', " ")) } else { value.to_string() }
}

impl SearchPart {
    /// The text the parser reads back as this part.
    pub fn term(&self) -> String {
        let value = |v: &str| quote_if(v, v.contains(char::is_whitespace) || v.contains('"'));
        match self {
            Self::Unread => "is:unread".into(),
            Self::Flagged => "is:flagged".into(),
            Self::Attachment => "has:attachment".into(),
            Self::From(v) => format!("from:{}", value(v)),
            Self::To(v) => format!("to:{}", value(v)),
            Self::Subject(v) => format!("subject:{}", value(v)),
            Self::After(day) => format!("after:{}", day.format("%Y-%m-%d")),
            Self::Before(day) => format!("before:{}", day.format("%Y-%m-%d")),
            // A known operator in front would read as that operator, a leading quote as a phrase.
            Self::Word(w) => {
                let operator = w.split_once(':').is_some_and(|(front, _)| {
                    ["from", "to", "subject", "has", "is", "before", "after"]
                        .contains(&front.to_ascii_lowercase().as_str())
                });
                quote_if(w, w.contains(char::is_whitespace) || operator || w.starts_with('"'))
            }
        }
    }

    /// The chip's text: `Von: Leni`, `Ungelesen`.
    pub fn label(&self) -> String {
        match self {
            Self::Unread => "Ungelesen".into(),
            Self::Flagged => "Markiert".into(),
            Self::Attachment => "Mit Anhang".into(),
            Self::From(v) => format!("Von: {v}"),
            Self::To(v) => format!("An: {v}"),
            Self::Subject(v) => format!("Betreff: {v}"),
            Self::After(day) => format!("Ab {}", day.format("%-d.%-m.%Y")),
            Self::Before(day) => format!("Vor {}", day.format("%-d.%-m.%Y")),
            Self::Word(w) => format!("„{w}“"),
        }
    }
}

/// A day as people type it: `1.12.2026`, `01.12.26` or `2026-12-01`.
pub fn parse_day(text: &str) -> Option<NaiveDate> {
    let text = text.trim();
    if let Some(day) = date(text) {
        return Some(day);
    }
    let mut it = text.trim_end_matches('.').split('.').map(|p| p.trim().parse::<i32>().ok());
    let (d, m, y) = (it.next()??, it.next()??, it.next()??);
    if it.next().is_some() {
        return None;
    }
    let year = if (0..100).contains(&y) { 2000 + y } else { y };
    NaiveDate::from_ymd_opt(year, u32::try_from(m).ok()?, u32::try_from(d).ok()?)
}

impl SearchQuery {
    /// Every piece, in the order the chips show them.
    pub fn parts(&self) -> Vec<SearchPart> {
        let mut parts = Vec::new();
        parts.extend(self.unread.then_some(SearchPart::Unread));
        parts.extend(self.flagged.then_some(SearchPart::Flagged));
        parts.extend(self.has_attachment.then_some(SearchPart::Attachment));
        parts.extend(self.from.iter().cloned().map(SearchPart::From));
        parts.extend(self.to.iter().cloned().map(SearchPart::To));
        parts.extend(self.subject.iter().cloned().map(SearchPart::Subject));
        parts.extend(self.after.map(SearchPart::After));
        parts.extend(self.before.map(SearchPart::Before));
        parts.extend(self.words.iter().cloned().map(SearchPart::Word));
        parts
    }

    /// The search as text again, the way the field shows it.
    pub fn to_text(&self) -> String {
        self.parts().iter().map(SearchPart::term).collect::<Vec<_>>().join(" ")
    }

    /// The search in a sentence: `Ungelesene Mails von „Leni“, mit Anhang, ab dem 1.12.2026`.
    pub fn describe(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let quoted = |values: &[String]| values.iter().map(|v| format!("„{v}“")).collect::<Vec<_>>().join(" und ");
        let mut adjectives = Vec::new();
        if self.unread {
            adjectives.push("ungelesene");
        }
        if self.flagged {
            adjectives.push("markierte");
        }
        let head = if adjectives.is_empty() {
            "Mails".to_string()
        } else {
            let joined = format!("{} Mails", adjectives.join(", "));
            let mut chars = joined.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
        };
        let mut clauses = Vec::new();
        if !self.from.is_empty() {
            clauses.push(format!("von {}", quoted(&self.from)));
        }
        if !self.to.is_empty() {
            clauses.push(format!("an {}", quoted(&self.to)));
        }
        if self.has_attachment {
            clauses.push("mit Anhang".into());
        }
        if !self.subject.is_empty() {
            clauses.push(format!("mit {} im Betreff", quoted(&self.subject)));
        }
        if !self.words.is_empty() {
            clauses.push(format!("mit {}", quoted(&self.words)));
        }
        if let Some(day) = self.after {
            clauses.push(format!("ab dem {}", day.format("%-d.%-m.%Y")));
        }
        if let Some(day) = self.before {
            clauses.push(format!("vor dem {}", day.format("%-d.%-m.%Y")));
        }
        if clauses.is_empty() { head } else { format!("{head} {}", clauses.join(", ")) }
    }

    /// The search without its `index`th part (as [`Self::parts`] counts).
    pub fn without(&self, index: usize) -> Self {
        let mut parts = self.parts();
        if index < parts.len() {
            parts.remove(index);
        }
        Self::parse(&parts.iter().map(SearchPart::term).collect::<Vec<_>>().join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn day(text: &str) -> Option<NaiveDate> {
        date(text)
    }

    #[test]
    fn parts_round_trip_through_text() {
        let input = r#"Rechnung from:"Leni Clip" to:x@x.example subject:"März 2026" has:attachment is:unread is:flagged before:2026-10-01 after:2026-09-01 "genau so" "foo:bar""#;
        let query = SearchQuery::parse(input);
        assert_eq!(SearchQuery::parse(&query.to_text()), query);
        assert_eq!(query.parts().len(), 11);
        assert_eq!(query.parts()[3].label(), "Von: Leni Clip");
        assert_eq!(SearchQuery::parse(r#"label:x "from:x""#).to_text(), r#"label:x "from:x""#);
        // A value typed into a filter field with quotes in it stays one term.
        let odd = SearchPart::From(r#"Leni "Clip""#.into());
        assert_eq!(SearchQuery::parse(&odd.term()).from, vec!["Leni  Clip"]);
    }

    #[test]
    fn without_drops_one_part() {
        let query = SearchQuery::parse("leni is:unread from:shop");
        assert_eq!(query.without(0).to_text(), "from:shop leni");
        assert_eq!(query.without(9), query);
    }

    #[test]
    fn describes_in_german() {
        let query = SearchQuery::parse("is:unread has:attachment from:Leni after:2026-12-01 Rechnung");
        assert_eq!(query.describe(), "Ungelesene Mails von „Leni“, mit Anhang, mit „Rechnung“, ab dem 1.12.2026");
        assert_eq!(SearchQuery::parse("").describe(), "");
        assert_eq!(SearchQuery::parse("is:flagged").describe(), "Markierte Mails");
    }

    #[test]
    fn days_as_typed() {
        assert_eq!(parse_day("1.12.2026"), day("2026-12-01"));
        assert_eq!(parse_day("01.12.26"), day("2026-12-01"));
        assert_eq!(parse_day("2026-12-01"), day("2026-12-01"));
        assert_eq!(parse_day("31.2.2026"), None);
        assert_eq!(parse_day("1.12"), None);
        assert_eq!(parse_day("x"), None);
    }

    #[test]
    fn operators_phrases_and_free_text() {
        let query = SearchQuery::parse(
            r#"Rechnung from:shop@x.example to:"Leni Clip" subject:"März 2026" has:attachment is:unread
               is:Flagged before:2026-10-01 after:2026-09-01 "genau so" rest"#,
        );
        assert_eq!(
            query,
            SearchQuery {
                words: vec!["Rechnung".into(), "genau so".into(), "rest".into()],
                from: vec!["shop@x.example".into()],
                to: vec!["Leni Clip".into()],
                subject: vec!["März 2026".into()],
                has_attachment: true,
                unread: true,
                flagged: true,
                before: day("2026-10-01"),
                after: day("2026-09-01"),
            }
        );
    }

    #[test]
    fn unknown_or_broken_operators_stay_text() {
        let query = SearchQuery::parse("foo:bar before:someday is:great from: http://x.example/a:b");
        assert_eq!(
            query.words,
            vec!["foo:bar", "before:someday", "is:great", "from:", "http://x.example/a:b"],
            "{query:?}"
        );
        assert!(!query.unread && query.before.is_none());
        assert!(SearchQuery::parse("   ").is_empty());
        // An unclosed quote runs to the end.
        assert_eq!(SearchQuery::parse("subject:\"halb offen").subject, vec!["halb offen"]);
        assert_eq!(SearchQuery::parse("\"unbalanced").words, vec!["unbalanced"]);
        assert_eq!(SearchQuery::parse("FROM:Leni").from, vec!["Leni"]);
        // Only YYYY-MM-DD with a four-digit year is a day.
        for odd in
            ["before:+12026-01-01", "before:2026-1-5", "before:-001-01-01", "after:2026-02-30", "after:２０２６-01-01"]
        {
            let query = SearchQuery::parse(odd);
            assert!(query.before.is_none() && query.after.is_none(), "{odd}");
            assert_eq!(query.words.len(), 1, "{odd}");
        }
    }

    #[test]
    fn fts_query_keeps_terms_in_their_columns_and_quotes_out() {
        let query = SearchQuery::parse(r#"leni cl"ip from:shop subject:"a b" "two words""#);
        assert_eq!(query.fts().unwrap(), r#""leni"* "cl ip"* "two words"* sender : "shop"* subject : "a b"*"#);
        assert_eq!(SearchQuery::parse("is:unread").fts(), None);
        assert!(!SearchQuery::parse("is:unread before:2026-01-01").has_text());
    }

    #[test]
    fn days_start_at_local_midnight() {
        let berlin = FixedOffset::east_opt(2 * 3600).unwrap();
        let query = SearchQuery::parse("before:2026-10-02 after:2026-10-01");
        let (before, after) = query.bounds(&berlin);
        let utc = |d: u32| chrono::Utc.with_ymd_and_hms(2026, 9, d, 22, 0, 0).unwrap().timestamp();
        assert_eq!(before, Some(utc(30) + 86_400), "2026-10-01T22:00:00Z");
        assert_eq!(after, Some(utc(30)));
    }

    #[test]
    fn imap_criteria() {
        let quote = |text: &str| format!("\"{text}\"");
        let query = SearchQuery::parse("rechnung from:shop to:leni subject:Mai is:unread is:flagged after:2026-03-05");
        assert_eq!(
            query.imap_criteria(quote),
            r#"TEXT "rechnung" FROM "shop" OR TO "leni" CC "leni" SUBJECT "Mai" UNSEEN FLAGGED SINCE 5-Mar-2026"#
        );
        assert_eq!(SearchQuery::parse("has:attachment").imap_criteria(quote), "ALL");
        assert_eq!(SearchQuery::parse("before:2026-12-24").imap_criteria(quote), "BEFORE 24-Dec-2026");
    }

    #[test]
    fn jmap_filter() {
        let utc = FixedOffset::east_opt(0).unwrap();
        let query = SearchQuery::parse("rechnung has:attachment is:unread before:2026-10-02");
        assert_eq!(
            query.jmap_filter(Some("Inbox"), &utc),
            serde_json::json!({ "operator": "AND", "conditions": [
                { "text": "rechnung" },
                { "hasAttachment": true },
                { "notKeyword": "$seen" },
                { "before": "2026-10-02T00:00:00Z" },
                { "inMailbox": "Inbox" },
            ]})
        );
        assert_eq!(SearchQuery::parse("leni").jmap_filter(None, &utc), serde_json::json!({ "text": "leni" }));
    }

    // The cases of apps/desktop/src/lib/searchQuery.test.ts.

    #[test]
    fn reads_operators_phrases_and_free_text_like_the_page() {
        assert_eq!(
            SearchQuery::parse(
                r#"Leni from:shop@example.com TO:noah subject:"big news" "two words" has:attachment is:unread is:starred after:2026-10-01 before:2026-10-31"#,
            ),
            SearchQuery {
                words: vec!["Leni".into(), "two words".into()],
                from: vec!["shop@example.com".into()],
                to: vec!["noah".into()],
                subject: vec!["big news".into()],
                has_attachment: true,
                unread: true,
                flagged: true,
                before: day("2026-10-31"),
                after: day("2026-10-01"),
            }
        );
    }

    #[test]
    fn keeps_unknown_or_broken_operators_as_text() {
        assert_eq!(
            SearchQuery::parse("foo:bar before:someday after:2026-02-30 is:big from: has:cats").words,
            vec!["foo:bar", "before:someday", "after:2026-02-30", "is:big", "from:", "has:cats"]
        );
    }

    #[test]
    fn matches_mail_by_local_days() {
        let zone = FixedOffset::east_opt(2 * 3600).unwrap();
        let mail = Searchable {
            subject: "Big news".into(),
            from: "Shop <shop@example.com>".into(),
            to: "noah@example.com".into(),
            body: "two words here".into(),
            // 2026-10-10 23:30 local.
            date: "2026-10-10T21:30:00.000Z".into(),
            seen: false,
            flagged: false,
            attachments: 0,
        };
        let matches = |search: &str| SearchQuery::parse(search).matches(&mail, &zone);
        assert!(matches(r#"from:shop "two words" after:2026-10-10 before:2026-10-11"#));
        assert!(!matches("after:2026-10-11"));
        assert!(!matches("has:attachment"));
        assert!(!matches("is:flagged"));
        assert!(matches("is:unread subject:big"));
        // A date without an offset is local; one that can't be read matches no day.
        assert!(
            SearchQuery::parse("after:2026-10-10")
                .matches(&Searchable { date: "2026-10-10T00:00:00".into(), ..mail.clone() }, &zone)
        );
        assert!(
            !SearchQuery::parse("after:2026-10-10").matches(&Searchable { date: "soon".into(), ..mail.clone() }, &zone)
        );
        assert!(SearchQuery::parse("leni").matches(&Searchable { body: "LENI".into(), ..mail }, &zone));
    }

    #[test]
    fn adds_a_term_at_the_end() {
        assert_eq!(with_search_term("", "is:unread"), "is:unread");
        assert_eq!(with_search_term("leni  ", "is:unread"), "leni is:unread");
    }

    #[test]
    fn lists_the_operators_for_the_help() {
        let keys: Vec<&str> = SEARCH_OPERATORS.iter().map(|operator| operator.key).collect();
        assert_eq!(keys, ["from", "to", "subject", "phrase", "hasAttachment", "unread", "flagged", "after", "before"]);
        assert!(SEARCH_OPERATORS.iter().all(|operator| SearchQuery::parse(operator.example).words.len() <= 1));
    }
}
