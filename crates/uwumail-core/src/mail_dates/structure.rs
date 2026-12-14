//! The parts of a mail's text that are not the mail itself: quoted replies, the header block of a
//! forwarded or replied-to mail, the signature and the legal footer. Dates there are history or
//! boilerplate, not appointments.

use super::words::{Lazy, Re, text::trim};

/// A part of a text, as byte offsets; the end is exclusive.
pub type Range = (usize, usize);

static QUOTE_LINE: Lazy = Lazy::new(|| Re::new(r"^\s*>", "u"));
static REPLY_HEADER: Lazy = Lazy::new(|| {
    Re::new(
        r"^\s*(am|on|le|op|el|il)\s.{0,200}(schrieb|wrote|a écrit|schreef|escribió|ha scritto)[^\n]{0,200}:?\s*$",
        "iu",
    )
});
static ORIGINAL: Lazy = Lazy::new(|| {
    Re::new(
        r"^\s*-{2,}\s*(original message|ursprüngliche nachricht|original-nachricht|originalnachricht|message d'origine)\s*-{2,}\s*$",
        "iu",
    )
});
static FORWARD_MARKER: Lazy = Lazy::new(|| {
    Re::new(
        r"^\s*(-{2,}\s*(forwarded message|weitergeleitete nachricht|nachricht weitergeleitet)\s*-{2,}|begin forwarded message:|anfang der weitergeleiteten (nachricht|e-mail):)\s*$",
        "iu",
    )
});
static HEADER_LINE: Lazy = Lazy::new(|| {
    Re::new(
        r"^\s*\*?(von|from|gesendet|sent|datum|date|an|to|cc|bcc|betreff|subject|antwort an|reply-to)\s*:\*?\s",
        "iu",
    )
});
static FROM_LINE: Lazy = Lazy::new(|| Re::new(r"^\s*\*?(von|from)\s*:\*?\s", "iu"));
static SENT_LINE: Lazy = Lazy::new(|| Re::new(r"^\s*\*?(gesendet|sent|datum|date)\s*:\*?\s", "iu"));
static SIGNATURE: Lazy = Lazy::new(|| Re::new(r"^--\s?$", "u"));
static CLOSING: Lazy = Lazy::new(|| {
    Re::new(
        r"^\s*(mit freundlichen grüßen|mit freundlichem gruß|freundliche grüße|viele grüße|liebe grüße|beste grüße|herzliche grüße|schöne grüße|lg|vg|mfg|best regards|kind regards|warm regards|regards|best wishes|all the best|cheers|sincerely|yours sincerely|yours truly)[,!.]?\s*$",
        "iu",
    )
});
static FOOTER: Lazy = Lazy::new(|| {
    Re::new(
        r"(impressum|handelsregister|registergericht|amtsgericht|hrb\s?\d|hra\s?\d|ust-?id|umsatzsteuer-?id|geschäftsführer|geschäftsführung|vorstand:|aufsichtsrat|sitz der gesellschaft|registered office|company (no|number|registration)|registered in|vat (no|number|reg)|alle rechte vorbehalten|all rights reserved|©|\(c\)\s?\d{4}|unsubscribe|abmelden|abbestellen|austragen|you are receiving|you received this|sie erhalten diese|du erhältst diese|diese e-mail wurde|this email was sent|this e-mail was sent|datenschutzerklärung|privacy policy)",
        "iu",
    )
});

struct Line<'t> {
    start: usize,
    end: usize,
    text: &'t str,
}

fn lines_of(text: &str) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let mut start = 0;
    for part in text.split('\n') {
        lines.push(Line { start, end: start + part.len(), text: part });
        start += part.len() + 1;
    }
    lines
}

/// The index after the header lines (and blank lines) that start at `next`.
fn skip_headers(lines: &[Line<'_>], mut next: usize) -> usize {
    while next < lines.len() && (HEADER_LINE.test(lines[next].text) || trim(lines[next].text).is_empty()) {
        next += 1;
    }
    next
}

/// Ranges of `text` to leave alone. `forward`: the mail forwards another one, whose content is the
/// point; only its header lines go.
pub fn boilerplate(text: &str, forward: bool) -> Vec<Range> {
    let mut ranges = Vec::new();
    let lines = lines_of(text);
    // A closing line or a footer only counts in the lower part of the mail.
    let footer_from = text.len() as f64 * 0.5;
    let signature_from = text.len() as f64 * 0.4;

    let mut index = 0;
    while index < lines.len() {
        let line = &lines[index];
        if QUOTE_LINE.test(line.text) {
            ranges.push((line.start, line.end));
            index += 1;
            continue;
        }
        if FORWARD_MARKER.test(line.text) {
            // The forwarded mail's header lines, then its content.
            let next = skip_headers(&lines, index + 1);
            ranges.push((line.start, lines[next - 1].end));
            index = next;
            continue;
        }
        let outlook_header = FROM_LINE.test(line.text)
            && lines[index + 1..lines.len().min(index + 5)].iter().any(|other| SENT_LINE.test(other.text));
        if ORIGINAL.test(line.text) || outlook_header || REPLY_HEADER.test(line.text) {
            if !forward {
                ranges.push((line.start, text.len()));
                break;
            }
            let next = skip_headers(&lines, index + 1);
            ranges.push((line.start, lines[next - 1].end));
            index = next;
            continue;
        }
        let start = line.start as f64;
        if (SIGNATURE.test(line.text) && !forward)
            || (start >= signature_from && CLOSING.test(line.text) && !forward)
            || (start >= footer_from && FOOTER.test(line.text))
        {
            ranges.push((line.start, text.len()));
            break;
        }
        index += 1;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(text: &str, forward: bool) -> Vec<&str> {
        boilerplate(text, forward).iter().map(|&(from, to)| text[from..to].split('\n').next().unwrap()).collect()
    }

    #[test]
    fn finds_quoted_lines_and_reply_headers() {
        assert_eq!(
            slice("Neu\n> alt\nNeu\nAm 28.09.2026 um 10:15 schrieb Leni:\nalt", false),
            ["> alt", "Am 28.09.2026 um 10:15 schrieb Leni:"]
        );
        assert_eq!(
            slice("Hi\nOn Mon, Sep 28, 2026 at 10:15 AM Leni <leni@wanders.example> wrote:\nold", false),
            ["On Mon, Sep 28, 2026 at 10:15 AM Leni <leni@wanders.example> wrote:"]
        );
    }

    #[test]
    fn finds_outlook_headers() {
        assert_eq!(
            slice("Ok\nVon: Leni\nGesendet: Montag, 28. September 2026 10:15\nAn: Mini\nalt", false),
            ["Von: Leni"]
        );
        assert_eq!(slice("Ok\n-----Original Message-----\nFrom: Leni\nalt", false), ["-----Original Message-----"]);
    }

    #[test]
    fn keeps_a_forwarded_mail_but_not_its_header_lines() {
        let text = "Schau mal\n---------- Forwarded message ---------\nFrom: Kino <kino@kino.example>\nDate: Mon, Sep 28, 2026\nSubject: Tickets\n\nVorstellung am 17.10. um 20 Uhr";
        let ranges = boilerplate(text, true);
        assert_eq!(ranges.len(), 1);
        let header = &text[ranges[0].0..ranges[0].1];
        assert!(!header.contains("Vorstellung"));
        assert!(header.contains("Date: Mon, Sep 28, 2026"));
    }

    #[test]
    fn finds_signatures_and_closings_in_the_lower_part() {
        assert_eq!(slice("Termin steht.\n-- \nLeni, Tel 17.10.", false), ["-- "]);
        assert_eq!(slice(&format!("{}\nViele Grüße\nLeni", "Text. ".repeat(20)), false), ["Viele Grüße"]);
        // A closing word near the top is just a word.
        assert!(slice(&format!("Danke\n{}", "Text. ".repeat(40)), false).is_empty());
    }

    #[test]
    fn finds_legal_footers_in_the_lower_part() {
        assert_eq!(
            slice(
                &format!(
                    "{}\nImpressum: Shop GmbH, Amtsgericht Musterstadt HRB 1234\nStand 01.10.2026",
                    "Angebot. ".repeat(20)
                ),
                false
            ),
            ["Impressum: Shop GmbH, Amtsgericht Musterstadt HRB 1234"]
        );
        assert!(slice(&format!("View in browser | Unsubscribe\n{}", "Deal. ".repeat(20)), false).is_empty());
    }
}
