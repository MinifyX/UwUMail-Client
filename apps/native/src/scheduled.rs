//! Mail that waits for its time ("Eingeplant"), as the desktop app's ScheduledSends: what
//! `Engine::scheduled_sends` lists, with "Bearbeiten" (`edit_scheduled`, into the composer that
//! [`set_editor`] names), "Neue Zeit" (`reschedule_send`, the snooze times), "Jetzt senden"
//! (`send_scheduled_now`) and "Stoppen" (`stop_scheduled`, back to Drafts). Only with the engine:
//! the demo has nothing scheduled.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, ModelRc, VecModel};
use uwumail_core::model::{Address, EngineEvent, OutgoingMessage};
use uwumail_core::send_later::{Held, ScheduledKind, ScheduledRef, ScheduledSend, format_time};

use crate::engine::Online;
use crate::{AppWindow, MenuEntry, Scheduled, ScheduledRow};

struct State {
    online: Arc<Online>,
    ui: slint::Weak<AppWindow>,
    /// What the rows stand for, in their order.
    refs: Vec<ScheduledRef>,
    /// The times "Neue Zeit" offers (Unix seconds), as `Scheduled.times` lists them.
    times: Vec<i64>,
    /// Opens a stopped mail in the composer; without it there is no "Bearbeiten".
    editor: Option<Rc<dyn Fn(OutgoingMessage)>>,
}

/// What a button does to one mail.
enum Step {
    SendNow,
    Stop,
    /// A new time, in Unix seconds.
    At(i64),
    Edit,
}

thread_local! {
    // On Slint's event loop only: the engine's answers come back there (`Online::run`).
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Fills the list now and whenever the engine says it changed, and answers the dialog's buttons.
pub fn attach(ui: &AppWindow, online: Arc<Online>) {
    let mut events = online.engine.subscribe();
    STATE.with(|state| {
        *state.borrow_mut() =
            Some(State { online, ui: ui.as_weak(), refs: Vec::new(), times: Vec::new(), editor: None })
    });
    let data = ui.global::<Scheduled>();
    data.on_opened(reload);
    data.on_send_now(|index| act(index, Step::SendNow));
    data.on_stop(|index| act(index, Step::Stop));
    data.on_edit(|index| act(index, Step::Edit));
    data.on_new_time({
        let ui = ui.as_weak();
        move |index| {
            let Some(ui) = ui.upgrade() else { return };
            let data = ui.global::<Scheduled>();
            if data.get_choosing() == index {
                return data.set_choosing(-1);
            }
            let (labels, times): (Vec<String>, Vec<i64>) =
                crate::mail::snooze_options(chrono::Local::now()).into_iter().unzip();
            STATE.with(|state| {
                if let Some(state) = state.borrow_mut().as_mut() {
                    state.times = times;
                }
            });
            let entries: Vec<MenuEntry> =
                labels.iter().map(|label| MenuEntry { label: label.into(), ..Default::default() }).collect();
            data.set_times(ModelRc::new(VecModel::from(entries)));
            data.set_choosing(index);
        }
    });
    data.on_time_picked({
        let ui = ui.as_weak();
        move |pick| {
            let Some(ui) = ui.upgrade() else { return };
            let data = ui.global::<Scheduled>();
            let index = data.get_choosing();
            data.set_choosing(-1);
            let at = STATE.with(|state| {
                state
                    .borrow()
                    .as_ref()
                    .and_then(|state| usize::try_from(pick).ok().and_then(|i| state.times.get(i)).copied())
            });
            if let Some(at) = at {
                act(index, Step::At(at));
            }
        }
    });
    reload();

    let follow = slint::spawn_local(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match events.recv().await {
                Ok(EngineEvent::ScheduledChanged {}) | Err(RecvError::Lagged(_)) => reload(),
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    if let Err(err) = follow {
        crate::body::log(&format!("no event loop: {err}"));
    }
}

/// Reads the list again; a failed read keeps the rows shown.
fn reload() {
    let Some((online, ui)) =
        STATE.with(|state| state.borrow().as_ref().map(|state| (state.online.clone(), state.ui.clone())))
    else {
        return;
    };
    let engine = online.engine.clone();
    let emails: Vec<(String, String)> = engine
        .list_accounts()
        .map(|accounts| accounts.into_iter().map(|a| (a.id, a.email)).collect())
        .unwrap_or_default();
    let several = emails.len() > 1;
    online.run(async move { engine.scheduled_sends().await }, move |result| {
        let sends = match result {
            Ok(sends) => sends,
            Err(err) => return crate::body::log(&format!("scheduled: {err}")),
        };
        let Some(ui) = ui.upgrade() else { return };
        let rows: Vec<ScheduledRow> = sends
            .iter()
            .map(|send| {
                let email = emails.iter().find(|(id, _)| *id == send.account_id).map(|(_, e)| e.as_str());
                row(send, several.then_some(email).flatten())
            })
            .collect();
        ui.global::<Scheduled>().set_rows(ModelRc::new(VecModel::from(rows)));
        let refs = sends
            .into_iter()
            .map(|send| ScheduledRef { id: send.id, account_id: send.account_id, kind: send.kind })
            .collect();
        STATE.with(|state| {
            if let Some(state) = state.borrow_mut().as_mut() {
                state.refs = refs;
            }
        });
    });
}

/// The composer that "Bearbeiten" opens a stopped mail in; the button shows from now on.
pub fn set_editor(ui: &AppWindow, open: impl Fn(OutgoingMessage) + 'static) {
    STATE.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.editor = Some(Rc::new(open));
            ui.global::<Scheduled>().set_can_edit(true);
        }
    });
}

/// Runs `step` on row `index`; says how it went and reads the list again.
fn act(index: i32, step: Step) {
    let Some((online, ui, reference, can_edit)) = STATE.with(|state| {
        let state = state.borrow();
        let state = state.as_ref()?;
        let reference = state.refs.get(usize::try_from(index).ok()?)?;
        Some((state.online.clone(), state.ui.clone(), reference.clone(), state.editor.is_some()))
    }) else {
        return;
    };
    let Some(window) = ui.upgrade() else { return };
    let data = window.global::<Scheduled>();
    // "Bearbeiten" stops the mail: only with a composer to take it.
    if data.get_busy() >= 0 || (matches!(step, Step::Edit) && !can_edit) {
        return;
    }
    data.set_busy(index);
    data.set_status("".into());
    let engine = online.engine.clone();
    let done = match step {
        Step::SendNow => "Wird jetzt gesendet.".to_string(),
        Step::Stop => "Gestoppt: Die Mail liegt wieder in den Entwürfen.".into(),
        Step::At(at) => format!("Neue Zeit: {}", crate::mail::long_date(&format_time(at * 1000))),
        Step::Edit => String::new(),
    };
    online.run(
        async move {
            match step {
                Step::SendNow => engine.send_scheduled_now(&reference).await.map(|()| None),
                Step::Stop => engine.stop_scheduled(&reference).await.map(|()| None),
                Step::At(at) => engine.reschedule_send(&reference, &format_time(at * 1000)).await.map(|()| None),
                Step::Edit => engine.edit_scheduled(&reference).await.map(Some),
            }
        },
        move |result| {
            if let Some(window) = ui.upgrade() {
                let data = window.global::<Scheduled>();
                data.set_busy(-1);
                match result {
                    Ok(Some(message)) => {
                        window.invoke_hide_scheduled();
                        // Read here: the composer may not leave Slint's thread.
                        let editor = STATE.with(|state| state.borrow().as_ref().and_then(|s| s.editor.clone()));
                        if let Some(open) = editor {
                            open(message);
                        }
                    }
                    Ok(None) => data.set_status(done.into()),
                    Err(err) => data.set_status(format!("Das hat nicht geklappt: {}", err.message).into()),
                }
            }
            reload();
        },
    );
}

/// One row of the list; `account` names the mailbox when there are several.
fn row(send: &ScheduledSend, account: Option<&str>) -> ScheduledRow {
    let names: Vec<String> = send.to.iter().map(name).collect();
    let place = match send.kind {
        ScheduledKind::Local => "Auf diesem Gerät",
        ScheduledKind::Server => "Auf dem Server",
    };
    let reason = send.held_reason.as_deref().unwrap_or_default();
    let warning = match send.held {
        Some(Held::Unsure) => format!("Vielleicht schon gesendet, sie wartet auf dich. {reason}"),
        Some(Held::Failed) => format!("Konnte nicht gesendet werden und wartet auf dich. {reason}"),
        None if send.retrying => "Der Server war nicht erreichbar, UwUMail versucht es weiter.".into(),
        None => String::new(),
    };
    ScheduledRow {
        subject: if send.subject.trim().is_empty() { "(Kein Betreff)".into() } else { send.subject.as_str().into() },
        to: format!("An: {}", names.join(", ")).into(),
        when: crate::mail::long_date(&send.send_at).into(),
        place: match account {
            Some(email) => format!("{place} · {email}"),
            None => place.to_string(),
        }
        .into(),
        warning: warning.trim().into(),
    }
}

fn name(address: &Address) -> String {
    match address.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => address.email.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send() -> ScheduledSend {
        ScheduledSend {
            id: "a1".into(),
            account_id: "acc".into(),
            kind: ScheduledKind::Local,
            send_at: "2026-12-14T17:00:00Z".into(),
            subject: " ".into(),
            to: vec![
                Address { name: Some("Mia Lange".into()), email: "mia@example.com".into() },
                Address { name: None, email: "jan@example.org".into() },
            ],
            retrying: false,
            held: None,
            held_reason: None,
        }
    }

    #[test]
    fn row_says_who_where_and_why() {
        let plain = row(&send(), None);
        assert_eq!(plain.subject, "(Kein Betreff)");
        assert_eq!(plain.to, "An: Mia Lange, jan@example.org");
        assert_eq!(plain.place, "Auf diesem Gerät");
        assert_eq!(plain.warning, "");
        assert!(plain.when.contains("2026"));

        let held = ScheduledSend {
            kind: ScheduledKind::Server,
            held: Some(Held::Failed),
            held_reason: Some("Postfach voll".into()),
            ..send()
        };
        let held = row(&held, Some("ich@example.com"));
        assert_eq!(held.place, "Auf dem Server · ich@example.com");
        assert_eq!(held.warning, "Konnte nicht gesendet werden und wartet auf dich. Postfach voll");
    }
}
