//! The attachment reminder: before sending, the composer asks when the text speaks of an
//! attachment and none is there (setting `compose.attachmentReminder`). The desktop app does the
//! same in `features/compose/attachmentReminder.ts` and `features/assist/draftText.ts`.
//!
//! Only what the person wrote counts: the quoted mail of a reply or forward (blockquotes, the
//! forwarded part, lines starting with ">") and the signature are left out, so "see attached" in
//! someone else's mail or a footer never asks.

use std::sync::LazyLock;

use super::SIGNATURE_ATTRIBUTE;
use crate::mail_dates::dom::{Handle, parse_body};

/// German and English words for "attached": Anhang, Anhänge, angehängt, anhängen, anbei,
/// beigefügt, beiliegend, Anlage(n); attach, attached, attachment(s), enclosed. Whole words only,
/// so "Anhänger" or "attaché" stay out.
static KEYWORDS: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(
        r"(?iu)(?<![\p{L}\p{N}])(?:anhang|anhangs|anhanges|anhänge|anhängen|angehängt\p{L}*|anbei|beigefügt\p{L}*|beiliegend\p{L}*|anlagen?|attach|attached|attaches|attaching|attachments?|enclosed)(?![\p{L}\p{N}])",
    )
    .expect("a valid pattern")
});

/// Whether sending should ask first: the reminder is on, nothing is attached, and the person's
/// own text speaks of an attachment.
pub fn needs_attachment_reminder(html: &str, attachments: usize, enabled: bool) -> bool {
    enabled && attachments == 0 && mentions_attachment(html)
}

/// Whether the person's own text speaks of an attachment.
pub fn mentions_attachment(html: &str) -> bool {
    KEYWORDS.is_match(&own_written_text(html)).unwrap_or(false)
}

/// The person's own text in a draft, as plain text: no quote, no forwarded mail, no signature.
pub fn own_written_text(html: &str) -> String {
    let body = parse_body(html);
    let nodes = body.children();
    let mut text = String::new();
    for node in &nodes[..own_end(&nodes)] {
        collect(node, &mut text);
    }
    text.lines().filter(|line| !line.trim_start().starts_with('>')).collect::<Vec<_>>().join("\n")
}

/// Where the own text ends among the body's top-level nodes. A reply is laid out as
/// [own text…] [signature] [quote header] <blockquote>, a forward as [own text…] [signature]
/// [---------- header] [forwarded mail…]: own text ends at the first of these.
fn own_end(nodes: &[Handle]) -> usize {
    for (index, node) in nodes.iter().enumerate() {
        let Some(tag) = node.tag() else { continue };
        if node.has_attr(SIGNATURE_ATTRIBUTE) || is_forward_header(&node.text_content()) {
            return index;
        }
        if tag == "blockquote" {
            // The "Am …, … schrieb …:" line right above the quote belongs to it.
            let header = nodes[..index].iter().rposition(|n| n.tag().is_some());
            return match header {
                Some(before) if nodes[before].tag() == Some("p") && !nodes[before].text_content().trim().is_empty() => {
                    before
                }
                _ => index,
            };
        }
    }
    nodes.len()
}

/// `---------- Weitergeleitete Nachricht ----------` and the like: five dashes, then a space.
fn is_forward_header(text: &str) -> bool {
    let text = text.trim();
    let dashes = text.chars().take_while(|&c| c == '-').count();
    dashes >= 5 && text[dashes..].starts_with(char::is_whitespace)
}

/// The text of `node` with line breaks where blocks and `<br>` break it; quotes and signatures
/// inside the own part (an answer written between quoted lines) are skipped.
fn collect(node: &Handle, out: &mut String) {
    match node.tag() {
        None => {
            if let Some(text) = node.text() {
                out.push_str(&text);
            }
        }
        Some("blockquote") => {}
        Some(_) if node.has_attr(SIGNATURE_ATTRIBUTE) => {}
        Some("br") => out.push('\n'),
        Some(tag) => {
            let block = matches!(
                tag,
                "p" | "div" | "li" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr" | "table" | "pre"
            );
            for child in node.children() {
                collect(&child, out);
            }
            if block && !out.ends_with('\n') {
                out.push('\n');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_german_and_english_words_for_attached() {
        for text in [
            "Die Rechnung findest du im Anhang.",
            "Anbei das Protokoll",
            "Ich habe die Datei angehängt",
            "Siehe Anlage",
            "Please find attached the report",
            "The attachment is the summary",
            "Enclosed you'll find the plan",
            "I'll ATTACH it",
        ] {
            assert!(mentions_attachment(&format!("<p>{text}</p>")), "{text}");
        }
    }

    #[test]
    fn leaves_out_look_alikes() {
        for text in ["Ein Anhänger für das Fahrrad", "The attaché arrived", "Anlagenbau ist spannend"] {
            assert!(!mentions_attachment(&format!("<p>{text}</p>")), "{text}");
        }
    }

    #[test]
    fn ignores_the_quote_the_forwarded_mail_and_the_signature() {
        let reply = "<p>Danke!</p><div data-uwu-signature=\"\"><p>Mini – Rechnungen bitte als Anhang</p></div>\
                     <p>Am 1. Oktober schrieb Leni:</p><blockquote><p>Anbei die Datei</p></blockquote>";
        assert!(!mentions_attachment(reply));
        let forward = "<p>FYI</p><p>---------- Forwarded message ----------</p><p>See attached.</p>";
        assert!(!mentions_attachment(forward));
        assert!(!mentions_attachment("<p>&gt; Anbei die Datei<br>Gern!</p>"));
        assert!(!mentions_attachment("<p>Hier die Antwort</p><blockquote>attached</blockquote><p>anbei</p>"));
        // The composer's own forward: the header line ends the own part.
        let ours = "<p>Schau mal</p><p>---------- Weitergeleitete Nachricht ----------<br>Von: Leni</p><p>Anbei</p>";
        assert!(!mentions_attachment(ours));
        assert_eq!(own_written_text(ours).trim(), "Schau mal");
    }

    #[test]
    fn asks_only_when_on_and_nothing_is_attached() {
        let html = "<p>Anbei die Folien</p>";
        assert!(needs_attachment_reminder(html, 0, true));
        assert!(!needs_attachment_reminder(html, 1, true));
        assert!(!needs_attachment_reminder(html, 0, false));
        assert!(!needs_attachment_reminder("<p>Hallo</p>", 0, true));
    }
}
