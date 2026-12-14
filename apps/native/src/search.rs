//! The search's filters to click together: what the "Filter" pill lists, and how a pick changes
//! the search text. The text stays the truth (typing `from:leni` still works); a click only
//! writes the operator for you, and the pills under the field are read back from the text.

use chrono::{Datelike, NaiveDate, TimeDelta};
use uwumail_core::model::ThreadSummary;
use uwumail_core::search_query::{SearchPart, SearchQuery, parse_day, with_search_term};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    From,
    To,
    Subject,
    Phrase,
    Unread,
    Flagged,
    Attachment,
    After,
    Before,
}

/// What the "Filter" pill lists, in its order.
pub const FILTERS: [(Filter, &str); 9] = [
    (Filter::From, "Von …"),
    (Filter::To, "An …"),
    (Filter::Subject, "Betreff …"),
    (Filter::Phrase, "Genauer Wortlaut …"),
    (Filter::Unread, "Ungelesen"),
    (Filter::Flagged, "Markiert"),
    (Filter::Attachment, "Mit Anhang"),
    (Filter::After, "Ab Datum …"),
    (Filter::Before, "Vor Datum …"),
];

impl Filter {
    /// The part a filter without a value stands for; `None` when it asks for one.
    pub fn toggle(self) -> Option<SearchPart> {
        match self {
            Self::Unread => Some(SearchPart::Unread),
            Self::Flagged => Some(SearchPart::Flagged),
            Self::Attachment => Some(SearchPart::Attachment),
            _ => None,
        }
    }

    /// The question's title and the field's placeholder.
    pub fn question(self) -> (&'static str, &'static str) {
        match self {
            Self::From => ("Von wem?", "Name oder Adresse"),
            Self::To => ("An wen?", "Name oder Adresse (An oder Cc)"),
            Self::Subject => ("Was steht im Betreff?", "Wörter aus dem Betreff"),
            Self::Phrase => ("Welcher Wortlaut?", "Genau diese Wörter"),
            Self::After => ("Ab welchem Tag?", "TT.MM.JJJJ"),
            Self::Before => ("Vor welchem Tag?", "TT.MM.JJJJ"),
            _ => ("", ""),
        }
    }

    /// Values to pick instead of typing: `(label, value)`. Addresses from the list's mail, or
    /// days counted back from `today`.
    pub fn suggestions(self, threads: &[ThreadSummary], today: NaiveDate) -> Vec<(String, String)> {
        let day = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
        let back = |days: i64| day(today - TimeDelta::days(days));
        match self {
            Self::From | Self::To => {
                let mut seen = Vec::<String>::new();
                let mut out = Vec::new();
                for address in threads.iter().flat_map(|t| &t.participants) {
                    let email = address.email.to_lowercase();
                    if email.is_empty() || seen.contains(&email) {
                        continue;
                    }
                    seen.push(email);
                    let label = match address.name.as_deref().filter(|n| !n.trim().is_empty()) {
                        Some(name) => format!("{name}  ·  {}", address.email),
                        None => address.email.clone(),
                    };
                    out.push((label, address.email.clone()));
                    if out.len() == 8 {
                        break;
                    }
                }
                out
            }
            Self::After => vec![
                ("Heute".into(), back(0)),
                ("Letzte 7 Tage".into(), back(6)),
                ("Letzte 30 Tage".into(), back(29)),
                ("Dieses Jahr".into(), today.with_ordinal(1).map(day).unwrap_or_default()),
            ],
            Self::Before => vec![
                ("Älter als eine Woche".into(), back(7)),
                ("Älter als ein Monat".into(), back(30)),
                ("Älter als ein Jahr".into(), back(365)),
            ],
            _ => Vec::new(),
        }
    }

    /// The part for a typed or picked value, or what is wrong with it.
    pub fn part(self, value: &str) -> Result<SearchPart, &'static str> {
        let value = value.trim();
        if value.is_empty() {
            return Err("Bitte etwas eingeben.");
        }
        let day = || parse_day(value).ok_or("Das Datum bitte als TT.MM.JJJJ.");
        Ok(match self {
            Self::From => SearchPart::From(value.into()),
            Self::To => SearchPart::To(value.into()),
            Self::Subject => SearchPart::Subject(value.into()),
            Self::Phrase => SearchPart::Word(value.into()),
            Self::After => SearchPart::After(day()?),
            Self::Before => SearchPart::Before(day()?),
            Self::Unread | Self::Flagged | Self::Attachment => return self.toggle().ok_or(""),
        })
    }
}

/// The search with `part` added (a second date replaces the first), written out again.
pub fn with_part(text: &str, part: &SearchPart) -> String {
    SearchQuery::parse(&with_search_term(text, &part.term())).to_text()
}

/// The search with `part` taken out when it is there, else added: the pills that need no value.
pub fn toggled(text: &str, part: &SearchPart) -> String {
    let query = SearchQuery::parse(text);
    match query.parts().iter().position(|p| p == part) {
        Some(index) => query.without(index).to_text(),
        None => with_part(text, part),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_add_and_remove() {
        let text = toggled("rechnung", &SearchPart::Unread);
        assert_eq!(text, "is:unread rechnung");
        assert_eq!(toggled(&text, &SearchPart::Unread), "rechnung");
    }

    #[test]
    fn values_become_operators() {
        let part = Filter::From.part(" Leni Clip ").unwrap();
        assert_eq!(with_part("", &part), r#"from:"Leni Clip""#);
        let after = Filter::After.part("1.12.2026").unwrap();
        let text = with_part("after:2026-01-01", &after);
        assert_eq!(text, "after:2026-12-01");
        assert!(Filter::After.part("gestern").is_err());
        assert!(Filter::Subject.part("  ").is_err());
    }

    #[test]
    fn every_filter_asks_or_toggles() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        for (filter, _) in FILTERS {
            assert!(filter.toggle().is_some() != !filter.question().0.is_empty(), "{filter:?}");
            for (_, value) in filter.suggestions(&[], today) {
                assert!(filter.part(&value).is_ok(), "{filter:?} {value}");
            }
        }
        assert_eq!(Filter::After.suggestions(&[], today)[3].1, "2026-01-01");
    }
}
