//! New mail, sign-in codes and parcels while UwUMail is in the background, as the Tauri app rings
//! for them (`desktop.rs`, `on_engine_event`): one notification per account that the next mail
//! replaces until UwUMail is looked at again. The texts come from `uwumail_core::notify`; only
//! Linux shows them so far (`linux::notify`).

use std::sync::{LazyLock, Mutex, PoisonError};

use uwumail_core::Engine;
use uwumail_core::model::EngineEvent;
use uwumail_core::notify::{self, NotifyPrefs, Unseen};

static UNSEEN: LazyLock<Mutex<Unseen>> = LazyLock::new(Mutex::default);

/// The page is German; muted accounts and quiet hours come with the settings page.
fn prefs() -> NotifyPrefs {
    NotifyPrefs::new(true, "Neue Mail", "Du hast neue Mail.", "{n} neue Mails")
}

/// UwUMail came on screen: the next mail starts counting anew.
pub fn looked_at() {
    UNSEEN.lock().unwrap_or_else(PoisonError::into_inner).clear();
    #[cfg(target_os = "linux")]
    crate::linux::forget_notifications();
}

/// Rings for `event` unless the window has the keyboard.
pub fn on_engine_event(engine: &Engine, event: &EngineEvent, focused: bool) {
    if focused {
        looked_at();
        return;
    }
    let prefs = prefs();
    if let EngineEvent::ShipmentsChanged { notices } = event {
        for notice in notices {
            if let Some((title, body)) = notify::shipment_notification(&prefs, notice) {
                let place = format!("shipment:{}:{}:{}", notice.account_id, notice.shipment_id, notice.status);
                show(place, title, body);
            }
        }
        return;
    }
    let EngineEvent::MailReceived { account_id, message_ids } = event else { return };
    if !prefs.rings_now(account_id) {
        return;
    }
    // A sign-in code gets a place of its own, so the next mail doesn't replace it.
    let mut plain = Vec::with_capacity(message_ids.len());
    for id in message_ids {
        match engine.code_notification(&prefs, id, notify::NotifyPlatform::Desktop) {
            Some((_, note)) => show(format!("code:{id}"), note.title, note.locked_body),
            None => plain.push(id.clone()),
        }
    }
    if plain.is_empty() {
        return;
    }
    let Ok(messages) = engine.messages(&plain) else { return };
    let mails: Vec<notify::NotifiedMail<'_>> = messages
        .iter()
        .map(|message| notify::NotifiedMail {
            name: message.from.name.as_deref(),
            email: &message.from.email,
            subject: &message.subject,
            snippet: &message.snippet,
        })
        .collect();
    let (count, newest) = UNSEEN.lock().unwrap_or_else(PoisonError::into_inner).add(account_id, &mails);
    if let Some((title, body)) = notify::mail_notification(&prefs, count, &newest) {
        show(account_id.clone(), title, body);
    }
}

/// Off the event loop: the notification server may take a moment.
#[allow(unused_variables)]
fn show(place: String, title: String, body: String) {
    #[cfg(target_os = "linux")]
    std::thread::spawn(move || {
        // Written by whoever sent the mail: the server may read the body as markup (review 0.10
        // NT-1). The title is plain text by the freedesktop spec.
        if let Err(err) = crate::linux::notify(&place, &title, &notify::markup_escape(&body)) {
            crate::body::log(&format!("no notification: {err}"));
        }
    });
}

/// Rings for the engine's events for as long as the window lives.
#[cfg(target_os = "linux")]
pub fn follow(ui: slint::Weak<crate::AppWindow>, online: std::sync::Arc<crate::engine::Online>) {
    use tokio::sync::broadcast::error::RecvError;
    let mut events = online.engine.subscribe();
    let follow = slint::spawn_local(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let Some(window) = ui.upgrade() else { return };
                    on_engine_event(&online.engine, &event, crate::linux::focused(&window));
                }
                // Missed ones are missed; the list shows them all the same.
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    if let Err(err) = follow {
        crate::body::log(&format!("no notifications: {err}"));
    }
}
