//! Appointments in mail, ported from the desktop app's `lib/dates`: found by rules in the text a
//! reader sees (see `parse` and `detect`), never by sending the mail anywhere. The reader offers
//! them for the calendar.
//!
//! Offsets into texts are byte offsets here (the app counts UTF-16 units); the small windows the
//! rules look at around a hit count characters like the app does.

pub mod detect;
pub mod dom;
pub mod merge;
pub mod parse;
pub mod structure;
pub mod words;

#[cfg(test)]
mod corpus_tests;

pub use detect::{DetectOptions, DetectedEvent, EventSource, MIN_CONFIDENCE, detect_events, subject_title};
pub use dom::Mark;
pub use merge::{AssistEvent, from_assist, merge_events, same_appointment};

use words::{Lazy, Re};

static FORWARDED: Lazy = Lazy::new(|| Re::new(r"^\s*(fwd?|fw|wg|tr|vs|weitergeleitet)\s*:", "iu"));

/// A forwarded mail's quoted part is what it is about.
pub fn is_forward(subject: &str) -> bool {
    FORWARDED.test(subject)
}

/// What the finder knows about a mail besides its text.
#[derive(Debug, Clone, Copy)]
pub struct MailContext<'a> {
    pub subject: &'a str,
    /// When the mail arrived, as a wall time where the reader is.
    pub reference: &'a str,
    /// The reader's locale (`navigator.language`).
    pub locale: &'a str,
}

/// The appointments in a mail's body HTML (already sanitized, or plain text turned into HTML).
pub fn events_in_mail(html: &str, context: MailContext<'_>) -> Vec<DetectedEvent> {
    let forward = is_forward(context.subject);
    let body = dom::parse_body(html);
    let collected = dom::collect_text(&body, forward);
    let mut excluded = collected.excluded.clone();
    excluded.extend(structure::boilerplate(&collected.text, forward));
    let options =
        DetectOptions { excluded: &excluded, ..DetectOptions::new(context.reference, context.subject, context.locale) };
    detect_events(&collected.text, &options)
}

/// The appointments in the text read from a picture. Only its footer is left out.
pub fn events_in_image_text(text: &str, context: MailContext<'_>) -> Vec<DetectedEvent> {
    let excluded = structure::boilerplate(text, false);
    let options = DetectOptions {
        excluded: &excluded,
        source: EventSource::Image,
        max: 10,
        ..DetectOptions::new(context.reference, context.subject, context.locale)
    };
    detect_events(text, &options)
}

/// The same HTML with each hit wrapped for the reader, see [`dom::mark_text`]. `marks` point into
/// the text [`events_in_mail`] read from this very HTML, so both must see the same markup.
pub fn mark_mail(html: &str, subject: &str, marks: &[Mark]) -> String {
    if marks.is_empty() {
        return html.to_string();
    }
    let body = dom::parse_body(html);
    // Only our own marks answer a click: a mail can't bring look-alikes.
    for fake in body.descendants() {
        fake.remove_attr("data-uwu-date");
    }
    let collected = dom::collect_text(&body, is_forward(subject));
    dom::mark_text(&body, &collected, marks);
    body.inner_html()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::dom::{collect_text, mark_text, parse_body};
    use super::*;

    const CONTEXT: MailContext<'static> =
        MailContext { subject: "Newsletter", reference: "2026-09-29T10:00:00", locale: "de-DE" };

    fn marked(html: &str) -> Vec<String> {
        let body = parse_body(html);
        body.descendants()
            .iter()
            .filter(|node| node.has_attr("data-uwu-date"))
            .map(|node| node.text_content())
            .collect()
    }

    #[test]
    fn reads_text_like_it_renders_blocks_on_lines_whitespace_collapsed() {
        let body = parse_body(
            "<h1>Herbst\n   Sale</h1><p>vom   6. –\n 9. Okt</p><table><tr><td>Fr</td><td>16.10.</td></tr></table>",
        );
        assert_eq!(collect_text(&body, false).text, "Herbst Sale\nvom 6. – 9. Okt\nFr 16.10. \n");
    }

    #[test]
    fn leaves_out_what_a_reader_never_sees() {
        let body = parse_body(concat!(
            r#"<div style="display:none">Preheader 1.10.</div><span class="preheader">2.10.</span>"#,
            r#"<div style="font-size:0;line-height:0">3.10.</div><div style="max-height:0;overflow:hidden">4.10.</div>"#,
            r#"<div style="opacity:0">5.10.</div><div hidden>6.10.</div><div style="mso-hide:all">7.10.</div>"#,
            r#"<style>p{color:red}</style><p>Sichtbar</p>"#,
        ));
        assert_eq!(collect_text(&body, false).text.trim(), "Sichtbar");
    }

    #[test]
    fn reports_quotes_and_signatures_except_in_a_forward() {
        let html = r#"<p>Neu</p><blockquote type="cite"><p>Alt</p></blockquote><div class="gmail_signature">Sig</div>"#;
        let excluded = |forward| {
            let collected = collect_text(&parse_body(html), forward);
            collected.excluded.iter().map(|&(from, to)| collected.text[from..to].trim().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(excluded(false), ["Alt", "Sig"]);
        assert_eq!(excluded(true), ["Sig"]);
    }

    #[test]
    fn knows_which_text_is_a_link() {
        let collected = collect_text(&parse_body(r#"<p>am <a href="https://shop.example/">17.10.</a></p>"#), false);
        let linked: Vec<bool> = collected.pieces.iter().map(|piece| piece.linked).collect();
        assert_eq!(linked, [false, true]);
    }

    #[test]
    fn keeps_pre_text_as_it_is() {
        assert_eq!(collect_text(&parse_body("<pre>a\n  b</pre>"), false).text, "a\n  b\n");
    }

    #[test]
    fn wraps_a_hit_spread_over_several_nodes_the_first_part_focusable() {
        let body = parse_body("<p>Deals vom <b>6.</b> –\n  9. Okt!</p>");
        let collected = collect_text(&body, false);
        let from = collected.text.find("6.").unwrap();
        let to = collected.text.find("Okt").unwrap() + 3;
        mark_text(&body, &collected, &[Mark { from, to, index: 0, label: "Termin".into() }]);
        let spans: Vec<_> = body.descendants().into_iter().filter(|node| node.has_attr("data-uwu-date")).collect();
        let texts: Vec<String> = spans.iter().map(|span| span.text_content()).collect();
        assert_eq!(texts, ["6.", " –\n  9. Okt"]);
        assert_eq!(spans[0].attr("tabindex").as_deref(), Some("0"));
        assert_eq!(spans[0].attr("role").as_deref(), Some("button"));
        assert_eq!(spans[0].attr("aria-label").as_deref(), Some("Termin"));
        assert!(!spans[1].has_attr("tabindex"));
        assert_eq!(body.text_content(), "Deals vom 6. –\n  9. Okt!");
    }

    #[test]
    fn wraps_two_hits_in_one_text_node() {
        let body = parse_body("<p>am 1.10. und am 2.10. offen</p>");
        let collected = collect_text(&body, false);
        let first = collected.text.find("1.10.").unwrap();
        let second = collected.text.find("2.10.").unwrap();
        mark_text(
            &body,
            &collected,
            &[
                Mark { from: first, to: first + 5, index: 0, label: "a".into() },
                Mark { from: second, to: second + 5, index: 1, label: "b".into() },
            ],
        );
        let p = body.descendants().into_iter().find(|node| node.tag() == Some("p")).unwrap();
        assert_eq!(
            p.inner_html(),
            r#"am <span class="uwu-date" data-uwu-date="0" tabindex="0" role="button" aria-haspopup="dialog" aria-label="a">1.10.</span> und am <span class="uwu-date" data-uwu-date="1" tabindex="0" role="button" aria-haspopup="dialog" aria-label="b">2.10.</span> offen"#
        );
    }

    #[test]
    fn leaves_links_alone() {
        let body = parse_body(r#"<p>am <a href="https://shop.example/">17.10.</a></p>"#);
        let collected = collect_text(&body, false);
        mark_text(&body, &collected, &[Mark { from: 3, to: 9, index: 0, label: "x".into() }]);
        assert!(!body.descendants().iter().any(|node| node.has_attr("data-uwu-date")));
    }

    #[test]
    fn finds_events_in_html_not_in_hidden_text_quotes_or_the_footer() {
        let html = format!(
            "{}{}{}{}{}",
            r#"<div class="preheader" style="display:none">Nur bis 1.10.!</div>"#,
            "<h2>Herbstfest</h2><p>Sa 17.10. ab 14 Uhr im Stadtpark</p>",
            format_args!("<p>{}</p>", "Mehr Text. ".repeat(30)),
            "<blockquote><p>Letztes Jahr: 18.10. ab 14 Uhr</p></blockquote>",
            "<p>Impressum: Verein e.V., Amtsgericht Musterstadt, Stand 01.10.2026</p>",
        );
        let events = events_in_mail(&html, CONTEXT);
        let found: Vec<(&str, &str, Option<&str>)> = events
            .iter()
            .map(|event| (event.start.as_str(), event.title.as_str(), event.location.as_deref()))
            .collect();
        assert_eq!(found, [("2026-10-17T14:00:00", "Herbstfest", Some("Stadtpark"))]);
    }

    fn mark_for(event: &DetectedEvent) -> Mark {
        Mark { from: event.from as usize, to: event.to as usize, index: 0, label: "Termin".into() }
    }

    #[test]
    fn marks_what_it_found_in_the_same_markup() {
        let html = "<p>Prime Day deals vom 6. – 9. Okt</p>";
        let events = events_in_mail(html, CONTEXT);
        let marked_html = mark_mail(html, CONTEXT.subject, &[mark_for(&events[0])]);
        assert!(marked_html.contains(r#"data-uwu-date="0""#));
        assert_eq!(marked(&marked_html), ["6. – 9. Okt"]);
    }

    #[test]
    fn drops_look_alike_marks_the_mail_brings() {
        let html = r#"<p data-uwu-date="0" class="uwu-date">Klick</p><p>Prime Day deals vom 6. – 9. Okt</p>"#;
        let events = events_in_mail(html, CONTEXT);
        assert_eq!(marked(&mark_mail(html, CONTEXT.subject, &[mark_for(&events[0])])), ["6. – 9. Okt"]);
    }

    #[test]
    fn returns_the_markup_untouched_without_marks() {
        assert_eq!(mark_mail("<p>x</p>", "s", &[]), "<p>x</p>");
    }

    #[test]
    fn reads_forwarded_mails() {
        assert!(is_forward("WG: Einladung"));
        assert!(is_forward("Fwd: Invitation"));
        assert!(!is_forward("Re: Einladung"));
        let html =
            r#"<p>Schau mal</p><blockquote type="cite"><p>Einladung: Lesung am 17.10. um 19 Uhr</p></blockquote>"#;
        assert_eq!(events_in_mail(html, MailContext { subject: "WG: Einladung", ..CONTEXT }).len(), 1);
        assert_eq!(events_in_mail(html, MailContext { subject: "Re: Einladung", ..CONTEXT }).len(), 0);
    }

    #[test]
    fn finds_events_in_text_read_from_a_picture() {
        let events = events_in_image_text("SOMMERFEST\nSa 17.10. 14-18 Uhr\nStadtpark", CONTEXT);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].source, EventSource::Image);
        assert_eq!(events[0].start, "2026-10-17T14:00:00");
        assert_eq!(events[0].end, "2026-10-17T18:00:00");
    }

    /// Distinct dates, one after the other on one line, like inline HTML without block elements gives.
    fn dates_on_one_line(size: usize) -> String {
        let mut text = String::new();
        let mut index = 0;
        while text.len() < size {
            let day = index % 28 + 1;
            let month = (index >> 5) % 12 + 1;
            text.push_str(&format!("Treffen am {day}.{month}. um {}:00 Uhr im Café Linde, ", 10 + index % 10));
            index += 1;
        }
        text
    }

    // The app allows 2 s (3 s for HTML); unoptimised test builds get ten times that.
    const SLOW_BUILD: f64 = 10.0;

    #[test]
    fn stays_fast_on_a_1_mb_single_line_full_of_dates() {
        let text = dates_on_one_line(1_000_000);
        let started = Instant::now();
        let excluded = structure::boilerplate(&text, false);
        let events = detect_events(
            &text,
            &DetectOptions { excluded: &excluded, ..DetectOptions::new(CONTEXT.reference, "Hallo", "de-DE") },
        );
        assert!(!events.is_empty());
        assert!(started.elapsed().as_secs_f64() < 2.0 * SLOW_BUILD, "{:?}", started.elapsed());
    }

    #[test]
    fn stays_fast_on_100_kb_of_dates_followed_by_1_mb_of_padding_on_the_same_line() {
        let text = dates_on_one_line(100_000) + &"x ".repeat(500_000);
        let started = Instant::now();
        detect_events(&text, &DetectOptions::new(CONTEXT.reference, "Hallo", "de-DE"));
        assert!(started.elapsed().as_secs_f64() < 2.0 * SLOW_BUILD, "{:?}", started.elapsed());
    }

    #[test]
    fn stays_fast_for_a_whole_mail_body_of_one_long_paragraph() {
        let html = format!("<p>{}</p>", dates_on_one_line(1_000_000));
        let started = Instant::now();
        events_in_mail(&html, MailContext { subject: "Hallo", ..CONTEXT });
        assert!(started.elapsed().as_secs_f64() < 3.0 * SLOW_BUILD, "{:?}", started.elapsed());
    }
}
