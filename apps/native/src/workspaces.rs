//! Private and business workspaces (the Tauri app's `workspaces/*`, the rules in
//! `uwumail_core::workspaces`): while they are on, the sidebar and the lists only show the active
//! workspace's mailboxes, and a switch over the pages changes it (also `g p`, `g b`).
//!
//! The choice lives on the device. `UWUMAIL_NATIVE_WORKSPACES=<file.json>` keeps it between starts;
//! without it, it lives as long as the window.
//! shortcut: an env file like the settings page's; moves to the app's data folder with Paket 10.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::store::Store;
use uwumail_core::workspaces::{Workspace, Workspaces};

use crate::{AppWindow, WorkspaceAccount, WorkspacesData};

struct State {
    ui: slint::Weak<AppWindow>,
    spaces: Workspaces,
    file: Option<PathBuf>,
    /// Every mailbox: id, address, and the account a shared one opens with.
    accounts: Vec<(String, String, Option<String>)>,
    unread: [u32; 2],
    changed: Option<Rc<dyn Fn()>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// German names, or the own ones.
pub fn name(spaces: &Workspaces, workspace: Workspace) -> String {
    spaces.own_name(workspace).map(str::to_string).unwrap_or_else(|| {
        match workspace {
            Workspace::Private => "Privat",
            Workspace::Business => "Business",
        }
        .to_string()
    })
}

/// Whether a mailbox shows in the sidebar now.
pub fn shows(account_id: &str) -> bool {
    STATE.with(|s| s.borrow().as_ref().is_none_or(|s| s.spaces.shows(account_id)))
}

/// The mailboxes a list may take mail from; `None` while workspaces are off.
pub fn account_filter() -> Option<Vec<String>> {
    STATE.with(|s| {
        let s = s.borrow();
        let s = s.as_ref()?;
        s.spaces.account_filter(s.accounts.iter().map(|(id, _, _)| id.as_str()))
    })
}

/// Takes in the store's mailboxes (on every sidebar): shared ones follow their account, the
/// switch shows the other workspace's unread mail.
pub fn note(store: &Store) {
    let accounts = store.accounts().unwrap_or_default();
    let links = store.account_links().unwrap_or_default();
    let folders = store.folders(None).unwrap_or_default();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(s) = s.as_mut() else { return };
        s.accounts = accounts
            .iter()
            .map(|a| (a.id.clone(), a.email.clone(), links.get(&a.id).and_then(|l| l.parent_id.clone())))
            .collect();
        let pairs: Vec<(String, Option<String>)> =
            s.accounts.iter().map(|(id, _, p)| (id.clone(), p.clone())).collect();
        if s.spaces.follow_parents(pairs.iter().map(|(id, p)| (id.as_str(), p.as_deref()))) {
            s.save();
        }
        s.unread = s.spaces.unread_inboxes(&folders);
        if let Some(ui) = s.ui.upgrade() {
            s.show(&ui);
        }
    });
}

impl State {
    fn save(&self) {
        let Some(file) = &self.file else { return };
        match serde_json::to_vec_pretty(&self.spaces) {
            Ok(bytes) => {
                if let Err(err) = std::fs::write(file, bytes) {
                    crate::body::log(&format!("workspaces: {err}"));
                }
            }
            Err(err) => crate::body::log(&format!("workspaces: {err}")),
        }
    }

    fn show(&self, ui: &AppWindow) {
        let data = ui.global::<WorkspacesData>();
        data.set_enabled(self.spaces.enabled);
        data.set_active(self.spaces.active as i32);
        let tabs: Vec<SharedString> = Workspace::ALL
            .iter()
            .map(|w| {
                let unread = self.unread[*w as usize];
                let name = name(&self.spaces, *w);
                if *w != self.spaces.active && unread > 0 { format!("{name} ({unread})") } else { name }.into()
            })
            .collect();
        data.set_tabs(ModelRc::new(VecModel::from(tabs)));
        data.set_private_name(self.spaces.private_name.as_str().into());
        data.set_business_name(self.spaces.business_name.as_str().into());
        // Shared mailboxes follow their account and are not listed.
        let accounts: Vec<WorkspaceAccount> = self
            .accounts
            .iter()
            .filter(|(_, _, parent)| parent.is_none())
            .map(|(id, email, _)| WorkspaceAccount {
                email: email.as_str().into(),
                business: self.spaces.of(id) == Workspace::Business,
            })
            .collect();
        data.set_accounts(ModelRc::new(VecModel::from(accounts)));
    }
}

/// Changes the workspaces, then lets the mail page follow (outside the borrow: it reads them).
fn change(work: impl FnOnce(&mut State)) {
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        work(s);
        let pairs: Vec<(String, Option<String>)> =
            s.accounts.iter().map(|(id, _, p)| (id.clone(), p.clone())).collect();
        s.spaces.follow_parents(pairs.iter().map(|(id, p)| (id.as_str(), p.as_deref())));
        s.save();
        if let Some(ui) = s.ui.upgrade() {
            s.show(&ui);
        }
        s.changed.clone()
    });
    if let Some(changed) = changed {
        changed();
    }
}

/// Reads the stored workspaces; before the first sidebar, so it already shows the active one.
pub fn attach(ui: &AppWindow) {
    let file = std::env::var_os("UWUMAIL_NATIVE_WORKSPACES").map(PathBuf::from);
    let spaces = file
        .as_deref()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    STATE.with(|s| {
        *s.borrow_mut() =
            Some(State { ui: ui.as_weak(), spaces, file, accounts: Vec::new(), unread: [0, 0], changed: None })
    });
    let data = ui.global::<WorkspacesData>();
    data.on_enable(|on| change(|s| s.spaces.enabled = on));
    data.on_switch(|index| switch(if index == 1 { Workspace::Business } else { Workspace::Private }));
    data.on_assign(|index, business| {
        change(|s| {
            let id = s.accounts.iter().filter(|(_, _, p)| p.is_none()).nth(index as usize).map(|(id, _, _)| id.clone());
            if let Some(id) = id {
                s.spaces.set(&id, if business { Workspace::Business } else { Workspace::Private });
            }
        })
    });
    data.on_rename(|private, business| {
        // Only the names: the page needs no new sidebar for them.
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(s) = s.as_mut() else { return };
            s.spaces.private_name = private.trim().to_string();
            s.spaces.business_name = business.trim().to_string();
            s.save();
            if let Some(ui) = s.ui.upgrade() {
                let data = ui.global::<WorkspacesData>();
                let names: Vec<SharedString> = Workspace::ALL.iter().map(|w| name(&s.spaces, *w).into()).collect();
                data.set_tabs(ModelRc::new(VecModel::from(names)));
            }
        });
    });
}

/// `changed` shows the mail page again (sidebar and list) after a switch.
pub fn on_change(changed: impl Fn() + 'static) {
    STATE.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.changed = Some(Rc::new(changed));
        }
    });
}

/// Shows the other workspace (`g p`, `g b`, the switch). Nothing while workspaces are off.
pub fn switch(workspace: Workspace) {
    let on = STATE.with(|s| s.borrow().as_ref().is_some_and(|s| s.spaces.enabled && s.spaces.active != workspace));
    if on {
        change(|s| s.spaces.active = workspace);
    }
}

pub fn enabled() -> bool {
    STATE.with(|s| s.borrow().as_ref().is_some_and(|s| s.spaces.enabled))
}

/// The names of both workspaces, private first.
pub fn names() -> [String; 2] {
    STATE.with(|s| {
        let s = s.borrow();
        let spaces = s.as_ref().map(|s| s.spaces.clone()).unwrap_or_default();
        [name(&spaces, Workspace::Private), name(&spaces, Workspace::Business)]
    })
}

pub fn open(ui: &AppWindow) {
    STATE.with(|s| {
        if let Some(s) = s.borrow().as_ref() {
            s.show(ui);
        }
    });
    ui.global::<WorkspacesData>().set_open(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_names_win() {
        let mut spaces = Workspaces::default();
        assert_eq!(name(&spaces, Workspace::Business), "Business");
        spaces.private_name = "Zuhause".into();
        assert_eq!(name(&spaces, Workspace::Private), "Zuhause");
        // Without a window nothing is hidden.
        assert!(shows("any"));
        assert_eq!(account_filter(), None);
    }
}
