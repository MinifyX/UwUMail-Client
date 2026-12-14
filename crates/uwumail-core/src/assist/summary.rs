//! A summary's text as a reader shows it: the model writes a sentence or two and then the points
//! as `- ` lines (see `prompts`). Works on a half-streamed text too, so the card can grow with it.

/// A summary split for showing: the leading sentences, then the points as a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SummaryParts {
    pub lead: Vec<String>,
    pub points: Vec<String>,
}

/// Splits a summary into its lead and its points. Blank lines go; a line after the first point
/// that is not marked as one counts as a point too (models leave the marker off now and then).
pub fn summary_parts(text: &str) -> SummaryParts {
    let mut parts = SummaryParts::default();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match point(line) {
            Some(point) => parts.points.push(point.to_string()),
            None if parts.points.is_empty() => parts.lead.push(line.to_string()),
            None => parts.points.push(line.to_string()),
        }
    }
    parts
}

/// The text of a `- `, `• ` or `* ` line.
fn point(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(['-', '•', '*'])?;
    let text = rest.trim_start();
    (text.len() < rest.len() && !text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lead_then_points() {
        let parts =
            summary_parts("Leni fragt nach Freitag.\r\n\n- Treffen um 18 Uhr\n• Café am Markt\n* Antwort bis Do\n");
        assert_eq!(parts.lead, ["Leni fragt nach Freitag."]);
        assert_eq!(parts.points, ["Treffen um 18 Uhr", "Café am Markt", "Antwort bis Do"]);
    }

    #[test]
    fn unmarked_lines_after_a_point_are_points() {
        let parts = summary_parts("Kurz.\n- eins\nzwei");
        assert_eq!(parts.lead, ["Kurz."]);
        assert_eq!(parts.points, ["eins", "zwei"]);
    }

    #[test]
    fn half_streamed_and_odd_lines() {
        assert_eq!(summary_parts(""), SummaryParts::default());
        // A marker without its text yet, or a dash inside a word, is no point.
        let parts = summary_parts("Satz eins\n-");
        assert_eq!(parts.lead, ["Satz eins", "-"]);
        assert!(parts.points.is_empty());
        assert_eq!(summary_parts("-5 Grad").lead, ["-5 Grad"]);
    }
}
