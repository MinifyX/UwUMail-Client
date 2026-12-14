//! Shared mailboxes (the Tauri app's `accounts/SharedMailboxDialogs.tsx`): the ones an account
//! opens, searching for them again (`Engine::find_shared_mailboxes`) and adding one by address
//! (`Engine::add_shared_mailbox`). Removing a mailbox is part of the accounts page.

use std::cell::RefCell;
use std::sync::Arc;

use slint::{ComponentHandle, ModelRc, VecModel};
use uwumail_core::ErrorCode;
use uwumail_core::model::{Account, SharedSearch, SharedSearchResult};
use uwumail_core::shared::takes_shared_mailboxes;

use crate::engine::Online;
use crate::{AppWindow, MenuEntry, SharedData, SharedRow};

struct State {
    ui: slint::Weak<AppWindow>,
    online: Option<Arc<Online>>,
    accounts: Vec<Account>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(work: impl FnOnce(&mut State, &AppWindow) -> R) -> Option<R> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = state.as_mut()?;
        let ui = state.ui.upgrade()?;
        Some(work(state, &ui))
    })
}

pub fn state_text(search: Option<SharedSearch>) -> &'static str {
    match search {
        Some(SharedSearch::Pending) => "UwUMail sucht gleich nach deinen gemeinsamen Postfächern.",
        Some(SharedSearch::Done) => "Gemeinsame Postfächer, auf die du Zugriff hast, kommen automatisch dazu.",
        Some(SharedSearch::NeedsSignIn) => {
            "Melde dich erneut an, damit gemeinsame Postfächer automatisch gefunden werden."
        }
        Some(SharedSearch::Unavailable) => {
            "Microsoft hat nicht verraten, welche gemeinsamen Postfächer du hast. Du kannst sie weiterhin per Adresse hinzufügen."
        }
        None => "",
    }
}

/// What a search again found.
pub fn found_text(result: &SharedSearchResult) -> String {
    match result.state {
        SharedSearch::NeedsSignIn | SharedSearch::Unavailable => state_text(Some(result.state)).to_string(),
        _ => match result.added.len() {
            0 => "Keine neuen gemeinsamen Postfächer gefunden.".into(),
            1 => "1 neues gemeinsames Postfach gefunden.".into(),
            n => format!("{n} neue gemeinsame Postfächer gefunden."),
        },
    }
}

impl State {
    fn parents(&self) -> Vec<&Account> {
        self.accounts.iter().filter(|a| takes_shared_mailboxes(a)).collect()
    }

    fn parent(&self, ui: &AppWindow) -> Option<Account> {
        self.parents().get(ui.global::<SharedData>().get_parent().max(0) as usize).map(|a| (*a).clone())
    }

    fn show(&self, ui: &AppWindow) {
        let data = ui.global::<SharedData>();
        let parents = self.parents();
        let entries: Vec<MenuEntry> =
            parents.iter().map(|a| MenuEntry { label: a.email.as_str().into(), ..Default::default() }).collect();
        data.set_parents(ModelRc::new(VecModel::from(entries)));
        let Some(parent) = self.parent(ui) else {
            data.set_mailboxes(ModelRc::default());
            return;
        };
        data.set_intro(
            format!(
                "Ein gemeinsames Postfach öffnet sich mit der Anmeldung von {}. Gib seine Adresse ein; UwUMail prüft, ob du Zugriff hast.",
                parent.email
            )
            .into(),
        );
        data.set_search_state(state_text(parent.shared_search).into());
        let rows: Vec<SharedRow> = self
            .accounts
            .iter()
            .filter(|a| a.parent_id.as_deref() == Some(parent.id.as_str()))
            .map(|a| SharedRow {
                title: a.email.as_str().into(),
                subtitle: if a.read_only { "Nur lesen: Du kannst die Mails lesen, aber nicht ändern." } else { "" }
                    .into(),
            })
            .collect();
        data.set_mailboxes(ModelRc::new(VecModel::from(rows)));
    }

    fn reload(&mut self, ui: &AppWindow) {
        if let Some(online) = &self.online {
            self.accounts = online.engine.list_accounts().unwrap_or_default();
        }
        self.show(ui);
    }
}

fn say(ui: &AppWindow, text: &str, tone: i32) {
    let data = ui.global::<SharedData>();
    data.set_status(text.into());
    data.set_status_tone(tone);
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    STATE.with(|s| *s.borrow_mut() = Some(State { ui: ui.as_weak(), online, accounts: Vec::new() }));
    let data = ui.global::<SharedData>();
    data.on_parent_chosen(|_| {
        with(|s, ui| {
            ui.global::<SharedData>().set_error("".into());
            s.show(ui);
        });
    });
    data.on_search_again(|| {
        with(|s, ui| {
            let (Some(online), Some(parent)) = (s.online.clone(), s.parent(ui)) else { return };
            ui.global::<SharedData>().set_busy(true);
            let engine = online.engine.clone();
            online.run(async move { engine.find_shared_mailboxes(&parent.id).await }, |result| {
                with(|s, ui| {
                    ui.global::<SharedData>().set_busy(false);
                    match result {
                        Ok(found) => say(ui, &found_text(&found), if found.added.is_empty() { 0 } else { 3 }),
                        Err(err) => say(ui, &err.message, 2),
                    }
                    s.reload(ui);
                });
            });
        });
    });
    data.on_add(|| {
        with(|s, ui| {
            let data = ui.global::<SharedData>();
            let (Some(online), Some(parent)) = (s.online.clone(), s.parent(ui)) else { return };
            let email = data.get_email().trim().to_string();
            if email.is_empty() || data.get_busy() {
                return;
            }
            let name = data.get_name().trim().to_string();
            data.set_busy(true);
            data.set_error("".into());
            let engine = online.engine.clone();
            online.run(
                async move {
                    let added = engine.add_shared_mailbox(&parent.id, &email, (!name.is_empty()).then_some(name.as_str())).await;
                    (added, email, parent.email)
                },
                |(added, email, account)| {
                    with(|s, ui| {
                        let data = ui.global::<SharedData>();
                        data.set_busy(false);
                        match added {
                            Ok(added) => {
                                data.set_email("".into());
                                data.set_name("".into());
                                say(ui, &format!("{} wurde hinzugefügt.", added.email), 3);
                            }
                            Err(err) if err.code == ErrorCode::AuthFailed => data.set_error(
                                format!("{account} kann {email} nicht öffnen. Ist es ein gemeinsames Postfach, auf das du Vollzugriff hast?")
                                    .into(),
                            ),
                            Err(err) => data.set_error(err.message.into()),
                        }
                        s.reload(ui);
                    });
                },
            );
        });
    });
}

pub fn open(ui: &AppWindow) {
    let data = ui.global::<SharedData>();
    data.set_open(true);
    data.set_error("".into());
    say(ui, "", 0);
    with(|s, ui| {
        s.reload(ui);
        if s.parents().is_empty() {
            say(ui, "Keins deiner Postfächer kann gemeinsame Postfächer öffnen.", 0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_the_search_found() {
        let none = SharedSearchResult { state: SharedSearch::Done, added: Vec::new() };
        assert_eq!(found_text(&none), "Keine neuen gemeinsamen Postfächer gefunden.");
        let later = SharedSearchResult { state: SharedSearch::NeedsSignIn, added: Vec::new() };
        assert!(found_text(&later).starts_with("Melde dich erneut an"));
        assert_eq!(state_text(None), "");
    }
}
