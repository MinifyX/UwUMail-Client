//! New mail as Windows toasts, one per account: until UwUMail is looked at again, every new mail
//! replaces it with one about all of them ("3 neue Mails"), so mail that came while the PC was
//! locked doesn't pile up (the Tauri app's mail_notifications.rs). A toast with the same tag and
//! group takes the earlier one's place, in the Action Center too. Clicking one brings the window.

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use slint::ComponentHandle;
use uwumail_core::model::EngineEvent;
use uwumail_core::notify::{self, NotifiedMail, NotifyPrefs, Unseen};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::{HSTRING, IInspectable};

use super::Signal;
use crate::AppWindow;
use crate::engine::Online;

static UNSEEN: LazyLock<Mutex<Unseen>> = LazyLock::new(Mutex::default);

/// What a copy that wasn't installed shows its toasts under: without the setup's Start menu
/// shortcut there is no app id of UwUMail's own, and Windows only shows toasts of a known one
/// (the same fallback as notify-rust, and so the Tauri app).
const POWERSHELL_APP_ID: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";
const GROUP: &str = "mail";

/// The page is German, and so are its notifications (the Tauri app's German texts).
fn prefs() -> NotifyPrefs {
    NotifyPrefs::new(true, "Neue Mail", "Öffne UwUMail, um sie zu lesen.", "{n} neue Mails").with_codes(
        "Anmeldecode von {sender}",
        "Anmeldelink von {sender}",
        "Code kopieren",
        false,
    )
}

/// UwUMail came on screen: the next mail starts counting anew.
pub fn looked_at() {
    UNSEEN.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

/// Follows the engine and rings for new mail while the window isn't looked at.
pub fn follow(ui: &AppWindow, online: Arc<Online>) -> Option<slint::JoinHandle<()>> {
    let mut events = online.engine.subscribe();
    let weak = ui.as_weak();
    let follow = slint::spawn_local(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            };
            let EngineEvent::MailReceived { account_id, message_ids } = event else { continue };
            let Some(ui) = weak.upgrade() else { return };
            if super::looked_at(&ui) {
                looked_at();
                continue;
            }
            ring(&online, &account_id, &message_ids);
        }
    });
    follow.map_err(|err| crate::body::log(&format!("no toasts: {err}"))).ok()
}

fn ring(online: &Online, account_id: &str, message_ids: &[String]) {
    let prefs = prefs();
    if !prefs.rings_now(account_id) {
        return;
    }
    // A mail with a sign-in code gets a toast of its own, which shows only where the code is for.
    let mut plain = Vec::with_capacity(message_ids.len());
    for id in message_ids {
        match online.engine.code_notification(&prefs, id, notify::NotifyPlatform::Desktop) {
            Some((_, note)) => show(&format!("code:{id}"), &note.title, &note.locked_body),
            None => plain.push(id.clone()),
        }
    }
    if plain.is_empty() {
        return;
    }
    let Ok(messages) = online.engine.messages(&plain) else { return };
    let mails: Vec<NotifiedMail<'_>> = messages
        .iter()
        .map(|message| NotifiedMail {
            name: message.from.name.as_deref(),
            email: &message.from.email,
            subject: &message.subject,
            snippet: &message.snippet,
        })
        .collect();
    let (count, newest) = UNSEEN.lock().unwrap_or_else(PoisonError::into_inner).add(account_id, &mails);
    if let Some((title, body)) = notify::mail_notification(&prefs, count, &newest) {
        show(account_id, &title, &body);
    }
}

/// Shows the toast of `place`, in place of the one it showed before.
fn show(place: &str, title: &str, body: &str) {
    if let Err(err) = toast(place, title, body) {
        crate::body::log(&format!("no toast: {err}"));
    }
}

/// A short name for a place that stays the same between starts and Rust versions (FNV-1a);
/// Windows takes at most 16 characters as a tag on older versions.
fn tag(place: &str) -> String {
    let hash = place
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// The toast's XML: a title and at most two lines, all of it text (a stranger's subject never
/// becomes markup).
fn xml(title: &str, body: &str) -> String {
    let mut texts = format!("<text>{}</text>", notify::markup_escape(title));
    for line in body.lines().take(2) {
        texts.push_str(&format!("<text>{}</text>", notify::markup_escape(line)));
    }
    format!("<toast><visual><binding template=\"ToastGeneric\">{texts}</binding></visual></toast>")
}

fn toast(place: &str, title: &str, body: &str) -> windows::core::Result<()> {
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml(title, body)))?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    toast.SetTag(&HSTRING::from(tag(place)))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    // While UwUMail runs, a click brings its window; once it is gone, Windows starts it through
    // the shortcut and the second start finds the first (single.rs).
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(|_, _| {
        super::send(Signal::Open);
        Ok(())
    }))?;
    let app_id = if super::installed() { super::APP_ID } else { POWERSHELL_APP_ID };
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?.Show(&toast)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_place_one_tag() {
        assert_eq!(tag("account-1"), tag("account-1"));
        assert_ne!(tag("account-1"), tag("account-2"));
        assert_eq!(tag("x").len(), 16);
    }

    #[test]
    fn a_strangers_subject_stays_text() {
        let xml = xml("<b>Nyu</b>", "Hallo & tschüss\nzweite\ndritte");
        assert!(xml.contains("&lt;b&gt;Nyu&lt;/b&gt;"));
        assert!(xml.contains("Hallo &amp; tschüss"));
        assert!(!xml.contains("dritte"), "at most two lines");
        XmlDocument::new().unwrap().LoadXml(&HSTRING::from(xml)).unwrap();
    }
}
