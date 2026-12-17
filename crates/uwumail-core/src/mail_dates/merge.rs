//! The appointments of one mail from all three places together: the rules on its text, the rules on
//! the text in its pictures, and (only when the person asked for it) the assistant's reading. The
//! same appointment found twice shows once, with the best of what each side knew.

use serde::{Deserialize, Serialize};

use super::detect::{DetectedEvent, EventSource, is_deadline};
use crate::calendar::dates::{WallTime, date_of, diff_minutes, is_wall_time};

/// Somebody the assistant read as taking part.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AssistEventParticipant {
    pub name: String,
    pub email: String,
}

/// An appointment, deadline or trip the assistant read out of a mail. `start` and `end` are JMAP
/// LocalDateTimes (`2026-10-06T09:30:00`); all-day events start at `T00:00:00` and end the day
/// after the last one. `time_zone` is `None` when the mail names none (use the person's).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistEvent {
    pub title: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub time_zone: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
    /// Only ever an `https` address that is in the mail.
    pub url: Option<String>,
    #[serde(default)]
    pub participants: Vec<AssistEventParticipant>,
    /// 0 to 1.
    pub confidence: f64,
    /// The text it was read from, as it stands in the mail.
    pub quote: String,
}

/// `2026-10-06T00:00` or with seconds, as the assistant may write it; `None` when it's no wall time.
fn wall(value: &str) -> Option<WallTime> {
    let b = value.as_bytes();
    let short = b.len() == 16
        && b.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 => *byte == b':',
            _ => byte.is_ascii_digit(),
        });
    let full = if short { format!("{value}:00") } else { value.chars().take(19).collect() };
    is_wall_time(&full).then_some(full)
}

/// Bounds on what the assistant hands over, however it answered.
const MAX_TITLE: usize = 500;
const MAX_FIELD: usize = 2000;
const MAX_URL: usize = 2048;

/// Cut by characters, so nothing multi-byte is split.
fn clip(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

/// Only an `https` address counts; anything else (`javascript:`, `http:`, `data:`) is dropped.
pub fn safe_url(value: Option<&str>) -> Option<String> {
    let value = value.filter(|value| !value.is_empty() && value.encode_utf16().count() <= MAX_URL)?;
    let url = url::Url::parse(value).ok()?;
    (url.scheme() == "https").then(|| value.to_string())
}

/// An appointment the assistant read, in the finder's shape. It has no place in the text.
pub fn from_assist(event: &AssistEvent, reference: &str) -> Option<DetectedEvent> {
    let start = wall(&event.start)?;
    let end = wall(&event.end)?;
    if end < start {
        return None;
    }
    let all_day = event.all_day;
    let past = if all_day { date_of(&end) <= date_of(reference) } else { end.as_str() <= reference };
    Some(DetectedEvent {
        key: format!("{start}|{end}"),
        from: -1,
        to: -1,
        text: clip(&event.quote, MAX_FIELD),
        start,
        end,
        all_day,
        end_known: true,
        time_zone: event.time_zone.clone(),
        confidence: event.confidence.clamp(0.0, 1.0),
        title: clip(super::words::text::trim(&event.title), MAX_TITLE),
        location: event.location.as_deref().filter(|location| !location.is_empty()).map(|l| clip(l, MAX_TITLE)),
        quote: clip(&event.quote, MAX_FIELD),
        past,
        ambiguous: false,
        weekday_mismatch: false,
        source: EventSource::Ai,
        description: event.description.as_deref().filter(|text| !text.is_empty()).map(|text| clip(text, MAX_FIELD)),
        url: safe_url(event.url.as_deref()),
        refined: false,
        deadline: is_deadline(&format!("{} {}", event.title, event.quote), ""),
    })
}

/// Two finds of the same appointment: the same first day, and the same start time unless one of
/// them only knows the day.
pub fn same_appointment(a: &DetectedEvent, b: &DetectedEvent) -> bool {
    if date_of(&a.start) != date_of(&b.start) {
        return false;
    }
    a.all_day || b.all_day || a.start == b.start
}

/// The fields that say when.
#[derive(Debug, Clone)]
struct Times {
    key: String,
    start: WallTime,
    end: WallTime,
    all_day: bool,
    end_known: bool,
    time_zone: Option<String>,
    past: bool,
}

fn times_of(event: &DetectedEvent) -> Times {
    Times {
        key: event.key.clone(),
        start: event.start.clone(),
        end: event.end.clone(),
        all_day: event.all_day,
        end_known: event.end_known,
        time_zone: event.time_zone.clone(),
        past: event.past,
    }
}

fn with_times(event: &DetectedEvent, times: Times) -> DetectedEvent {
    DetectedEvent {
        key: times.key,
        start: times.start,
        end: times.end,
        all_day: times.all_day,
        end_known: times.end_known,
        time_zone: times.time_zone,
        past: times.past,
        ..event.clone()
    }
}

fn days(event: &DetectedEvent) -> f64 {
    diff_minutes(&event.start, &event.end) as f64 / 1440.0
}

/// Whose times count when two finds are the same appointment. Times always beat a bare day,
/// whichever side found them: "zwischen 10:00 und 12:00" never turns into an all-day event because
/// the other side only saw the date, and a time the other side read is never thrown away for a
/// day. Otherwise `preferred` (the assistant) wins, but keeps an end the rules read when it only
/// assumed one (an hour) or knows fewer days.
fn pick_times(known: &DetectedEvent, preferred: &DetectedEvent) -> Times {
    if known.all_day != preferred.all_day {
        return times_of(if known.all_day { preferred } else { known });
    }
    if known.all_day {
        return if known.end_known && days(known) > days(preferred) { times_of(known) } else { times_of(preferred) };
    }
    if known.start == preferred.start
        && known.end_known
        && known.end != preferred.end
        && diff_minutes(&preferred.start, &preferred.end) == 60
    {
        return Times { key: known.key.clone(), end: known.end.clone(), past: known.past, ..times_of(preferred) };
    }
    times_of(preferred)
}

/// Everything found, the same appointment once, in the order it happens. A text hit keeps its
/// place in the text (for the underline); the assistant's reading refines it: its title and place
/// win, and its times unless they know less than the text's (see `pick_times`). Picture hits only
/// add what the text lacks, a time included.
pub fn merge_events(text: &[DetectedEvent], image: &[DetectedEvent], ai: &[DetectedEvent]) -> Vec<DetectedEvent> {
    let mut merged: Vec<DetectedEvent> = text.to_vec();
    for event in image {
        match merged.iter().position(|known| same_appointment(known, event)) {
            None => merged.push(event.clone()),
            Some(index) if merged[index].all_day && !event.all_day => {
                merged[index] = with_times(&merged[index], times_of(event));
            }
            Some(_) => {}
        }
    }
    for event in ai {
        let Some(index) = merged.iter().position(|known| same_appointment(known, event) && !known.refined) else {
            merged.push(event.clone());
            continue;
        };
        let known = &merged[index];
        let times = pick_times(known, event);
        let time_zone = times.time_zone.clone().or_else(|| known.time_zone.clone()).or_else(|| event.time_zone.clone());
        let refined = DetectedEvent {
            time_zone,
            title: if event.title.is_empty() { known.title.clone() } else { event.title.clone() },
            location: event.location.clone().or_else(|| known.location.clone()),
            description: event.description.clone().or_else(|| known.description.clone()),
            url: event.url.clone().or_else(|| known.url.clone()),
            confidence: known.confidence.max(event.confidence),
            // The assistant read the whole sentence: what looked doubtful is settled.
            ambiguous: false,
            weekday_mismatch: false,
            refined: true,
            deadline: known.deadline || event.deadline,
            ..with_times(known, times)
        };
        merged[index] = refined;
    }
    merged.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.end.cmp(&b.end)));
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail_dates::detect::{DetectOptions, detect_events};

    const REFERENCE: &str = "2026-09-29T10:00:00";

    fn context() -> DetectOptions<'static> {
        DetectOptions::new(REFERENCE, "Hallo", "de-DE")
    }

    fn detect(text: &str) -> Vec<DetectedEvent> {
        detect_events(text, &context())
    }

    fn detect_image(text: &str) -> Vec<DetectedEvent> {
        detect_events(text, &DetectOptions { source: EventSource::Image, ..context() })
    }

    fn assist() -> AssistEvent {
        AssistEvent {
            title: "Lesung".into(),
            start: "2026-10-16T19:30:00".into(),
            end: "2026-10-16T21:00:00".into(),
            all_day: false,
            time_zone: None,
            location: None,
            description: None,
            url: None,
            participants: Vec::new(),
            confidence: 0.9,
            quote: "Lesung am Freitag".into(),
        }
    }

    fn ai(event: AssistEvent) -> DetectedEvent {
        from_assist(&event, REFERENCE).unwrap()
    }

    fn all_day(title: &str, start: &str, end: &str) -> AssistEvent {
        AssistEvent { title: title.into(), start: start.into(), end: end.into(), all_day: true, ..assist() }
    }

    fn text_hit() -> Vec<DetectedEvent> {
        detect("Lesung am Freitag, 16.10. um 19:30 Uhr im Café Lindenblüte.")
    }

    fn image_hit() -> Vec<DetectedEvent> {
        detect_image("HERBSTFEST\nSa 17.10. · 14–18 Uhr")
    }

    #[test]
    fn takes_wall_times_with_or_without_seconds() {
        let event = ai(AssistEvent { start: "2026-10-16T19:30".into(), end: "2026-10-16T21:00".into(), ..assist() });
        assert_eq!(event.start, "2026-10-16T19:30:00");
        assert_eq!(event.end, "2026-10-16T21:00:00");
        assert_eq!(event.source, EventSource::Ai);
        assert_eq!(event.from, -1);
        assert!(event.end_known);
        assert!(!event.past);
    }

    #[test]
    fn drops_what_isnt_a_time_or_ends_before_it_starts() {
        assert!(from_assist(&AssistEvent { start: "Freitag".into(), ..assist() }, REFERENCE).is_none());
        assert!(from_assist(&AssistEvent { end: "2026-10-16T18:00:00".into(), ..assist() }, REFERENCE).is_none());
    }

    #[test]
    fn keeps_only_https_links_and_bounds_what_it_says_by_characters() {
        let url = |url: &str| ai(AssistEvent { url: Some(url.into()), ..assist() }).url;
        assert_eq!(url("https://shop.example/tickets").as_deref(), Some("https://shop.example/tickets"));
        for bad in ["javascript:alert(1)", "http://shop.example/", "data:text/html,x", "nonsense", ""] {
            assert_eq!(url(bad), None, "{bad}");
        }
        let long = ai(AssistEvent { title: "🎉".repeat(600), description: Some("é".repeat(3000)), ..assist() });
        assert_eq!(long.title.chars().count(), 500);
        assert!(long.title.ends_with('🎉'));
        assert_eq!(long.description.unwrap().chars().count(), 2000);
    }

    #[test]
    fn knows_an_all_day_event_that_ended_before_the_mail() {
        let event = ai(all_day("Lesung", "2026-09-20T00:00:00", "2026-09-21T00:00:00"));
        assert!(event.past);
    }

    #[test]
    fn lets_the_assistant_refine_a_text_hit_which_keeps_its_place_in_the_text() {
        let text = text_hit();
        let reading = ai(AssistEvent {
            title: "Lesung mit Leni".into(),
            location: Some("Café Lindenblüte, Musterstadt".into()),
            ..assist()
        });
        let merged = merge_events(&text, &[], &[reading]);
        assert_eq!(merged.len(), 1);
        let event = &merged[0];
        assert_eq!(event.from, text[0].from);
        assert_eq!(event.source, EventSource::Text);
        assert!(event.refined);
        assert_eq!(event.title, "Lesung mit Leni");
        assert_eq!(event.end, "2026-10-16T21:00:00");
        assert!(event.end_known);
        assert_eq!(event.location.as_deref(), Some("Café Lindenblüte, Musterstadt"));
    }

    #[test]
    fn adds_what_only_the_picture_or_only_the_assistant_found_in_the_order_it_happens() {
        let reading = ai(all_day("Abgabe", "2026-10-01T00:00:00", "2026-10-02T00:00:00"));
        let merged = merge_events(&text_hit(), &image_hit(), &[reading]);
        let order: Vec<(EventSource, &str)> = merged.iter().map(|event| (event.source, event.start.as_str())).collect();
        assert_eq!(
            order,
            [
                (EventSource::Ai, "2026-10-01T00:00:00"),
                (EventSource::Text, "2026-10-16T19:30:00"),
                (EventSource::Image, "2026-10-17T14:00:00"),
            ]
        );
    }

    #[test]
    fn shows_a_picture_hit_the_text_already_has_only_once() {
        let again = detect_image("Lesung Fr 16.10. 19:30");
        assert_eq!(merge_events(&text_hit(), &again, &[]).len(), 1);
    }

    #[test]
    fn matches_a_day_only_hit_to_a_timed_reading_of_the_same_day() {
        let day = detect("Sommerfest am 16.10.2026");
        let merged = merge_events(&day, &[], &[ai(AssistEvent { title: "Sommerfest".into(), ..assist() })]);
        assert_eq!(merged.len(), 1);
        assert!(!merged[0].all_day);
        assert_eq!(merged[0].start, "2026-10-16T19:30:00");
        assert!(merged[0].refined);
    }

    fn flea_market() -> Vec<DetectedEvent> {
        detect("Flohmarkt am Samstag 03.10.26, zwischen 10:00 und 12:00 im Hof")
    }

    #[test]
    fn keeps_the_texts_time_range_when_the_assistant_only_saw_the_day() {
        let reading = ai(all_day("Flohmarkt", "2026-10-03T00:00:00", "2026-10-04T00:00:00"));
        let merged = merge_events(&flea_market(), &[], &[reading]);
        assert_eq!(merged.len(), 1);
        let event = &merged[0];
        assert_eq!(event.start, "2026-10-03T10:00:00");
        assert_eq!(event.end, "2026-10-03T12:00:00");
        assert!(!event.all_day);
        assert!(event.end_known);
        assert_eq!(event.title, "Flohmarkt");
        assert!(event.refined);
    }

    #[test]
    fn keeps_an_end_the_text_read_when_the_assistant_only_assumed_an_hour() {
        let reading =
            ai(AssistEvent { start: "2026-10-03T10:00:00".into(), end: "2026-10-03T11:00:00".into(), ..assist() });
        let merged = merge_events(&flea_market(), &[], &[reading]);
        assert_eq!(merged[0].end, "2026-10-03T12:00:00");
        assert!(!merged[0].all_day);
    }

    #[test]
    fn takes_the_assistants_own_end_when_it_read_a_different_one() {
        let reading =
            ai(AssistEvent { start: "2026-10-03T10:00:00".into(), end: "2026-10-03T12:30:00".into(), ..assist() });
        assert_eq!(merge_events(&flea_market(), &[], &[reading])[0].end, "2026-10-03T12:30:00");
    }

    #[test]
    fn keeps_several_days_the_text_read_over_the_assistants_single_one() {
        let fair = detect("Messe vom 12. bis 15. Okt. 2026");
        let reading = ai(all_day("Messe", "2026-10-12T00:00:00", "2026-10-13T00:00:00"));
        let event = &merge_events(&fair, &[], &[reading])[0];
        assert_eq!(event.start, "2026-10-12T00:00:00");
        assert_eq!(event.end, "2026-10-16T00:00:00");
        assert!(event.all_day);
        assert_eq!(event.title, "Messe");
    }

    #[test]
    fn lets_a_pictures_time_fill_in_a_day_only_text_hit() {
        let day = detect("Herbstfest am 17.10.2026");
        let merged = merge_events(&day, &image_hit(), &[]);
        assert_eq!(merged.len(), 1);
        let event = &merged[0];
        assert_eq!(event.start, "2026-10-17T14:00:00");
        assert_eq!(event.end, "2026-10-17T18:00:00");
        assert!(!event.all_day);
        assert_eq!(event.source, EventSource::Text);
    }

    #[test]
    fn reads_the_assistants_wire_format() {
        let json = r#"{"title":"Lesung","start":"2026-10-16T19:30:00","end":"2026-10-16T21:00:00","allDay":false,"timeZone":null,"location":null,"description":null,"url":null,"participants":[],"confidence":0.9,"quote":"Lesung am Freitag"}"#;
        let event: AssistEvent = serde_json::from_str(json).unwrap();
        assert_eq!(event, assist());
    }
}
