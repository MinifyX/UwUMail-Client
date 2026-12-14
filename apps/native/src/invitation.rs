//! A mail's invitation (or cancellation, or someone's answer) as a card for the reader, and the
//! answer to it: `uwumail_core`'s `Engine::mail_invitation` and `respond_to_invitation`, as the
//! desktop app's `MailInvitationCard` shows them. The reader puts an `InvitationCard`
//! (ui/invitation.slint) above the mail's body and calls [`load`] and [`respond`].

use std::sync::Arc;

use chrono::{DateTime, Local};
use uwumail_core::calendar::dates;
use uwumail_core::calendar::invite::{InvitePlace, MailScheduling, Method, Partstat, Revision};
use uwumail_core::model::Message;

use crate::Invitation;
use crate::calendar::{answer, long_day};
use crate::engine::Online;

/// The answers the card offers, in its order (1, 2, 3); 0 is none yet.
const ANSWERS: [Partstat; 3] = [Partstat::Accepted, Partstat::Tentative, Partstat::Declined];

/// `2026-09-20T07:00:00Z` (shown in the device's zone), `2026-09-20` or a wall time, as said.
fn when(start: Option<&str>, end: Option<&str>, all_day: bool) -> String {
    let Some(start) = start.map(local_wall) else { return String::new() };
    let day = long_day(&dates::date_of(&start));
    let end = end.map(local_wall);
    if all_day {
        // The end of an all-day event is the day after its last.
        let last = end.map(|e| dates::add_days(&dates::date_of(&e), -1)).filter(|l| *l > dates::date_of(&start));
        return match last {
            Some(last) => format!("{day} bis {}, ganztägig", long_day(&last)),
            None => format!("{day}, ganztägig"),
        };
    }
    match end {
        Some(end) if dates::date_of(&end) == dates::date_of(&start) => {
            format!("{day}, {}–{} Uhr", dates::clock_of(&start), dates::clock_of(&end))
        }
        Some(end) => format!(
            "{day}, {} Uhr bis {}, {} Uhr",
            dates::clock_of(&start),
            long_day(&dates::date_of(&end)),
            dates::clock_of(&end)
        ),
        None => format!("{day}, {} Uhr", dates::clock_of(&start)),
    }
}

/// A wall time on this device: UTC times are moved into the local zone, dates get midnight.
fn local_wall(value: &str) -> String {
    if let Ok(at) = DateTime::parse_from_rfc3339(value) {
        return dates::format_wall(at.with_timezone(&Local).naive_local());
    }
    if value.len() == 10 { dates::at_midnight(value) } else { value.get(..19).unwrap_or(value).to_string() }
}

/// What the card shows of `s`.
pub fn card(s: &MailScheduling) -> Invitation {
    let reply = s.kind == "reply";
    let heading = if reply {
        let who = s.attendee.clone().unwrap_or_else(|| s.sender.clone());
        match s.status {
            Partstat::NeedsAction => format!("Antwort von {who}"),
            status => format!("{who} hat {}", answer(status)),
        }
    } else if s.cancelled || s.method == Method::Cancel {
        "Termin abgesagt".to_string()
    } else if s.revision == Revision::Update {
        "Geänderte Einladung".to_string()
    } else {
        "Einladung".to_string()
    };
    let mut notes = Vec::new();
    if !s.verified {
        notes.push(format!("Vorsicht: {} ist nicht der Organisator dieses Termins.", s.sender));
    } else if !s.sender_confirmed {
        notes.push(format!("Der Absender {} ist nicht bestätigt.", s.sender));
    }
    if s.revision == Revision::Outdated {
        notes.push("Der Kalender hat schon eine neuere Fassung dieses Termins.".into());
    }
    if s.occurrence.is_some() {
        notes.push("Es geht um einen einzelnen Tag einer Serie.".into());
    } else if s.repeats {
        notes.push("Der Termin wiederholt sich.".into());
    }
    let by = match s.place {
        InvitePlace::Server => "Der UwUMail-Server sagt dem Organisator Bescheid.",
        InvitePlace::Microsoft => "Microsoft sagt dem Organisator Bescheid.",
        InvitePlace::Google => "Google sagt dem Organisator Bescheid.",
        InvitePlace::Calendar | InvitePlace::Device => "Die Antwort geht per Mail an den Organisator.",
    };
    let mut people: Vec<String> = s
        .attendees
        .iter()
        .map(|p| {
            let name = p.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| p.email.clone());
            format!("{name} ({})", answer(p.status))
        })
        .collect();
    if s.more_attendees > 0 {
        people.push(format!("und {} weitere", s.more_attendees));
    }
    let status = ANSWERS.iter().position(|a| *a == s.status).map_or(0, |i| i as i32 + 1);
    let title = if s.title.is_empty() { "Termin".to_string() } else { s.title.clone() };
    let when = when(s.start.as_deref(), s.end.as_deref(), s.all_day);
    let spoken = [heading.as_str(), title.as_str(), when.as_str(), s.location.as_str()]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    Invitation {
        shown: true,
        heading: heading.into(),
        title: title.into(),
        when: when.into(),
        place: s.location.clone().into(),
        organizer: s.organizer.clone().map(|o| format!("Von {o}")).unwrap_or_default().into(),
        people: people.join(", ").into(),
        note: notes.join(" ").into(),
        warning: !s.verified,
        cancelled: s.cancelled || s.method == Method::Cancel,
        can_answer: s.can_answer && !reply,
        can_comment: s.can_comment,
        answered: if reply { 0 } else { status },
        answered_by: if s.can_answer { by.into() } else { Default::default() },
        in_calendar: s.in_calendar,
        spoken: spoken.into(),
    }
}

/// Whether a mail may hold an invitation, as the desktop app's `carriesInvitation`: a calendar
/// part or an `.ics` file. Only those are asked about, drafts never.
pub fn carries(message: &Message) -> bool {
    !message.flags.draft
        && message.attachments.iter().any(|a| {
            let mime = a.mime_type.to_ascii_lowercase();
            mime.starts_with("text/calendar")
                || mime.starts_with("application/ics")
                || a.filename.to_ascii_lowercase().ends_with(".ics")
        })
}

/// The newest mail of a conversation that may hold an invitation.
pub fn newest_carrying(messages: &[Message]) -> Option<&Message> {
    messages.iter().filter(|m| carries(m)).max_by(|a, b| a.date.cmp(&b.date))
}

/// The mail's invitation, if it holds one, on the event loop.
pub fn load(online: &Arc<Online>, message_id: &str, done: impl FnOnce(Option<Invitation>) + Send + 'static) {
    let shared = online.clone();
    let message_id = message_id.to_string();
    online.run(async move { shared.engine.mail_invitation(&message_id).await }, move |found| {
        done(found.ok().flatten().as_ref().map(card))
    });
}

/// Answers the mail's invitation with answer 1 (accept), 2 (maybe) or 3 (decline); `done` gets
/// what to say.
pub fn respond(
    online: &Arc<Online>,
    message_id: &str,
    choice: i32,
    comment: &str,
    done: impl FnOnce(Result<String, String>) + Send + 'static,
) {
    let Some(&status) = usize::try_from(choice - 1).ok().and_then(|i| ANSWERS.get(i)) else {
        return done(Err("Zusagen, vielleicht oder absagen.".into()));
    };
    let shared = online.clone();
    let message_id = message_id.to_string();
    let comment = comment.trim().to_string();
    online.run(
        async move {
            let comment = (!comment.is_empty()).then_some(comment.as_str());
            shared.engine.respond_to_invitation(&message_id, status, comment, Some("de")).await
        },
        move |result| {
            done(match result {
                Ok(()) => Ok(format!("Antwort gesendet: {}", answer(status))),
                Err(error) => Err(format!("Die Antwort ging nicht raus: {error}")),
            })
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use uwumail_core::calendar::invite::Person;

    fn invitation() -> MailScheduling {
        MailScheduling {
            kind: "invitation",
            method: Method::Request,
            title: "Planung Q1".into(),
            start: Some("2026-12-17T10:00:00".into()),
            end: Some("2026-12-17T11:30:00".into()),
            all_day: false,
            location: "Raum 4".into(),
            organizer: Some("Jana Lange".into()),
            organizer_email: Some("jana@example.com".into()),
            attendees: vec![
                Person {
                    email: "jana@example.com".into(),
                    name: Some("Jana Lange".into()),
                    status: Partstat::Accepted,
                },
                Person { email: "mini@example.com".into(), name: None, status: Partstat::NeedsAction },
            ],
            more_attendees: 2,
            repeats: false,
            occurrence: None,
            verified: true,
            sender: "jana@example.com".into(),
            sender_confirmed: true,
            status: Partstat::NeedsAction,
            attendee: None,
            attendee_email: None,
            cancelled: false,
            revision: Revision::New,
            in_calendar: false,
            place: InvitePlace::Calendar,
            can_answer: true,
            can_comment: true,
            can_remove: false,
        }
    }

    #[test]
    fn only_mail_with_a_calendar_part_is_asked_about() {
        let store = uwumail_core::store::Store::open_in_memory().unwrap();
        crate::demo::seed(&store, 200, uwumail_core::mime::now()).unwrap();
        let view = crate::mail::sidebar(&store).unwrap().into_iter().find(|e| e.label == "Posteingang").unwrap();
        let mut listing = crate::mail::Listing::new(view.view.unwrap(), None);
        listing.load_until(&store, usize::MAX).unwrap();
        let threads: Vec<_> = listing.threads.iter().map(|t| store.get_thread(&t.id, true).unwrap()).collect();
        let with = threads.iter().find(|t| newest_carrying(&t.messages).is_some()).expect("the demo has an invitation");
        let mut messages = with.messages.clone();
        let found = newest_carrying(&messages).unwrap();
        assert!(found.attachments.iter().any(|a| a.filename.ends_with(".ics")));
        // A draft with the invitation is never asked about.
        for m in &mut messages {
            m.flags.draft = true;
        }
        assert!(newest_carrying(&messages).is_none());
        assert!(threads.iter().any(|t| newest_carrying(&t.messages).is_none()));
    }

    #[test]
    fn an_invitation_to_answer() {
        let card = card(&invitation());
        assert_eq!(card.heading, "Einladung");
        assert_eq!(card.when, "Donnerstag, 17. Dezember, 10:00–11:30 Uhr");
        assert_eq!(card.people, "Jana Lange (zugesagt), mini@example.com (noch keine Antwort), und 2 weitere");
        assert!(card.can_answer && card.answered == 0 && card.note.is_empty());
        assert_eq!(card.answered_by, "Die Antwort geht per Mail an den Organisator.");
        assert_eq!(card.spoken, "Einladung, Planung Q1, Donnerstag, 17. Dezember, 10:00–11:30 Uhr, Raum 4");
    }

    #[test]
    fn answers_cancellations_and_doubtful_senders() {
        let mut s = invitation();
        s.status = Partstat::Tentative;
        assert_eq!(card(&s).answered, 2);
        s.kind = "reply";
        s.attendee = Some("Mia".into());
        let reply = card(&s);
        assert_eq!(reply.heading, "Mia hat vielleicht");
        assert!(!reply.can_answer);
        s = invitation();
        s.method = Method::Cancel;
        s.verified = false;
        s.sender = "fremd@example.org".into();
        let cancelled = card(&s);
        assert!(cancelled.cancelled && cancelled.warning);
        assert_eq!(cancelled.heading, "Termin abgesagt");
        assert!(cancelled.note.starts_with("Vorsicht: fremd@example.org"));
        // All day over three days, the end being the day after.
        assert_eq!(
            when(Some("2026-12-18"), Some("2026-12-21"), true),
            "Freitag, 18. Dezember bis Sonntag, 20. Dezember, ganztägig"
        );
    }
}
