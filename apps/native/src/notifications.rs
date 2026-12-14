//! New-mail notifications while UwUMail isn't the app in front, as in the Tauri app
//! (`desktop.rs`, `mail_notifications.rs`): one notification per account, which every new mail
//! replaces ("3 neue Mails") until UwUMail is looked at again, and one of its own for a mail with
//! a sign-in code. The texts come from `uwumail_core::notify`, so they read as everywhere else:
//! other people's words plain, on one line and short.
//!
//! The settings page doesn't exist here yet: the notifications show sender and subject, as the
//! Tauri app does until told otherwise.

use std::cell::RefCell;

use uwumail_core::Engine;
use uwumail_core::model::EngineEvent;
use uwumail_core::notify::{self, NotifiedMail, NotifyPlatform, NotifyPrefs, Unseen};

thread_local! {
    static UNSEEN: RefCell<Unseen> = RefCell::new(Unseen::default());
}

/// The German texts of the Tauri app (`push.notification`, `codes.notification`).
fn prefs() -> NotifyPrefs {
    NotifyPrefs::new(true, "Neue Mail", "Öffne UwUMail, um sie zu lesen.", "{n} neue Mails").with_codes(
        "Anmeldecode von {sender}",
        "Anmeldelink von {sender}",
        "Code kopieren",
        false,
    )
}

/// A short name for the account's notification that stays the same between starts (FNV-1a), as
/// in the Tauri app.
fn tag(account_id: &str) -> String {
    let hash = account_id
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("mail-{hash:016x}")
}

/// UwUMail came to the front: the next mail starts counting anew.
pub fn looked_at() {
    UNSEEN.with(|unseen| unseen.borrow_mut().clear());
}

/// What the notifications of `event` say: `(tag, title, body)` each. Nothing while `active`.
pub fn for_event(engine: &Engine, event: &EngineEvent, active: bool) -> Vec<(String, String, String)> {
    if active {
        looked_at();
        return Vec::new();
    }
    let EngineEvent::MailReceived { account_id, message_ids } = event else { return Vec::new() };
    let prefs = prefs();
    if !prefs.rings_now(account_id) {
        return Vec::new();
    }
    let mut shown = Vec::new();
    let mut plain = Vec::with_capacity(message_ids.len());
    for id in message_ids {
        match engine.code_notification(&prefs, id, NotifyPlatform::Desktop) {
            Some((_, note)) => shown.push((format!("code-{}", tag(id)), note.title, note.locked_body)),
            None => plain.push(id.clone()),
        }
    }
    if plain.is_empty() {
        return shown;
    }
    let Ok(messages) = engine.messages(&plain) else { return shown };
    let mails: Vec<NotifiedMail<'_>> = messages
        .iter()
        .map(|message| NotifiedMail {
            name: message.from.name.as_deref(),
            email: &message.from.email,
            subject: &message.subject,
            snippet: &message.snippet,
        })
        .collect();
    let (count, newest) = UNSEEN.with(|unseen| unseen.borrow_mut().add(account_id, &mails));
    if let Some((title, body)) = notify::mail_notification(&prefs, count, &newest) {
        shown.push((tag(account_id), title, body));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_account_keeps_its_place() {
        assert_eq!(tag("a"), tag("a"));
        assert_ne!(tag("a"), tag("b"));
        assert!(tag("a").starts_with("mail-"));
    }

    #[test]
    fn the_texts_are_german() {
        let prefs = prefs();
        let line = notify::MailLine::new(&NotifiedMail {
            name: Some("Ada"),
            email: "ada@example.com",
            subject: "Hallo",
            snippet: "",
        });
        let (title, _) = notify::mail_notification(&prefs, 3, &[line]).unwrap();
        assert!(title.contains("3 neue Mails"), "{title}");
    }
}
