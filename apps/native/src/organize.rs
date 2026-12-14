//! Ordnen in der Seitenleiste (`ui/organize.slint`): folders made, renamed, deleted and emptied,
//! the labels, the sender groups and the masked addresses managed, all through the engine of
//! `uwumail-core` as the Tauri app does it (`features/mail/FolderDialogs.tsx`, `features/labels`,
//! `features/groups`, `features/masked`). The sidebar's menu opens one sheet whose page changes in
//! place: a list, a form or a question. Without an engine (the demo) the lists show what the store
//! has, and changes say they need a mailbox.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use slint::{Color, ComponentHandle, Image, ModelRc, SharedString, VecModel};
use uwumail_core::jmap_masked::{MaskedAddress, MaskedInput, MaskedOptions, MaskedPatch};
use uwumail_core::model::{FolderRole, LabelRef, MailboxView, SenderGroup};
use uwumail_core::{Error, ErrorCode};

use crate::mail::{Entry, hex_color};
use crate::{AppWindow, Ctx, MenuEntry, OrganizeData, OrganizeRow};

/// What an entry of the sidebar's menu does.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// A folder at the top of a mailbox (`None`: the only one), or inside `parent` (id, name).
    NewFolder {
        account_id: Option<String>,
        parent: Option<(String, String)>,
    },
    Rename {
        folder_id: String,
        name: String,
    },
    Delete {
        folder_id: String,
        name: String,
    },
    Empty {
        folder_id: String,
        junk: bool,
    },
    Labels,
    Groups,
    Masked,
}

impl Act {
    fn label(&self) -> String {
        match self {
            Act::NewFolder { parent: Some(_), .. } => "Neuer Ordner darin".into(),
            Act::NewFolder { .. } => "Neuer Ordner".into(),
            Act::Rename { .. } => "Umbenennen".into(),
            Act::Delete { .. } => "Ordner löschen".into(),
            Act::Empty { junk: true, .. } => "Spam leeren".into(),
            Act::Empty { .. } => "Papierkorb leeren".into(),
            Act::Labels => "Labels verwalten".into(),
            Act::Groups => "Absendergruppen".into(),
            Act::Masked => "Maskierte Adressen".into(),
        }
    }

    fn danger(&self) -> bool {
        matches!(self, Act::Delete { .. } | Act::Empty { .. })
    }
}

/// The menu for a sidebar row: what can be done with that folder, then the managers.
pub fn menu_for(entry: Option<&Entry>, accounts: usize) -> Vec<Act> {
    let mut acts = Vec::new();
    match entry.and_then(|e| e.view.as_ref().map(|v| (e, v))) {
        Some((entry, MailboxView::Folder { account_id, folder_id })) => {
            acts.push(Act::NewFolder { account_id: Some(account_id.clone()), parent: None });
            match entry.role {
                Some(FolderRole::Trash) => acts.push(Act::Empty { folder_id: folder_id.clone(), junk: false }),
                Some(FolderRole::Junk) => acts.push(Act::Empty { folder_id: folder_id.clone(), junk: true }),
                // The folder snoozed mail waits in is the engine's.
                None if entry.icon != crate::mail::Icon::Snoozed => {
                    let (id, name) = (folder_id.clone(), entry.label.clone());
                    acts.push(Act::NewFolder {
                        account_id: Some(account_id.clone()),
                        parent: Some((id.clone(), name.clone())),
                    });
                    acts.push(Act::Rename { folder_id: id.clone(), name: name.clone() });
                    acts.push(Act::Delete { folder_id: id, name });
                }
                _ => {}
            }
        }
        _ if accounts == 1 => acts.push(Act::NewFolder { account_id: None, parent: None }),
        _ => {}
    }
    acts.extend([Act::Labels, Act::Groups, Act::Masked]);
    acts
}

/// The colours a label can have (`LABEL_COLORS` of the Tauri app), after "none".
const LABEL_COLORS: [(&str, &str); 8] = [
    ("#e11d74", "Pink"),
    ("#f59e0b", "Orange"),
    ("#10b981", "Grün"),
    ("#0ea5e9", "Blau"),
    ("#8b5cf6", "Violett"),
    ("#ef4444", "Rot"),
    ("#14b8a6", "Türkis"),
    ("#64748b", "Grau"),
];

/// The icons a group can have (`GROUP_ICONS`), with their German names.
const GROUP_ICONS: [(&str, &str); 12] = [
    ("server", "Server"),
    ("notifications", "Glocke"),
    ("help", "Support"),
    ("stats", "Diagramm"),
    ("securityCheck", "Sicherheit"),
    ("parcel", "Paket"),
    ("organization", "Firma"),
    ("card", "Karte"),
    ("feed", "Newsletter"),
    ("people", "Personen"),
    ("bot", "Bot"),
    ("cloud", "Cloud"),
];

const OFFLINE: &str = "Dafür braucht UwUMail ein verbundenes Postfach.";

/// A label of a scope (a UwUMail account's server, or this device), as the engine lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelItem {
    pub scope: String,
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub total: u32,
    pub unread: u32,
}

/// A scope's labels from the engine's JSON (`AssistLabel`); ids may be numbers on a server.
pub fn parse_labels(scope: &str, labels: &Value) -> Vec<LabelItem> {
    let count = |label: &Value, key: &str| label.get(key).and_then(Value::as_u64).unwrap_or(0) as u32;
    labels
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|label| {
            let id = match label.get("id")? {
                Value::String(id) => id.clone(),
                other => other.to_string(),
            };
            Some(LabelItem {
                scope: scope.to_string(),
                id,
                name: label.get("name")?.as_str()?.to_string(),
                color: label.get("color").and_then(Value::as_str).map(str::to_string),
                total: count(label, "totalEmails"),
                unread: count(label, "unreadEmails"),
            })
        })
        .collect()
}

/// Which masked addresses a tab shows: active (waiting ones too), off, deleted.
pub fn masked_in_tab(address: &MaskedAddress, tab: i32) -> bool {
    match address.state.as_str() {
        "disabled" => tab == 1,
        "deleted" => tab == 2,
        _ => tab == 0,
    }
}

/// What went wrong with a masked address, in the reader's words (`maskedErrorText`).
fn masked_error(error: &Error) -> String {
    match error.code {
        ErrorCode::Forbidden => "Diese Adresse kann nicht angelegt werden: Die Domain ist für dich nicht erlaubt, oder du hast die Höchstzahl maskierter Adressen erreicht.",
        ErrorCode::InvalidInput => "Der Server hat diese Angaben nicht angenommen. Prüf die Felder und versuch es noch einmal.",
        ErrorCode::NotFound => "Diese maskierte Adresse gibt es nicht mehr. Die Liste wurde neu geladen.",
        ErrorCode::ConnectionFailed => "Der Server ist nicht erreichbar. Versuch es gleich noch einmal.",
        ErrorCode::AuthFailed | ErrorCode::SignInAgain => "Deine Sitzung ist abgelaufen. Melde dich neu an, um weiterzumachen.",
        _ => "Etwas ist schiefgegangen. Versuch es gleich noch einmal.",
    }
    .into()
}

/// `2026-12-01T…` as `01.12.2026`.
fn short_date(iso: &str) -> String {
    match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
        (Some(y), Some(m), Some(d)) => format!("{d}.{m}.{y}"),
        _ => iso.to_string(),
    }
}

fn mails(count: u32) -> String {
    if count == 1 { "1 Mail".into() } else { format!("{count} Mails") }
}

/// Which sheet is open, and what it is about.
#[derive(Default)]
enum Sheet {
    #[default]
    None,
    Folder(Act),
    Labels,
    Label {
        scope: String,
        id: Option<String>,
    },
    LabelDelete {
        scope: String,
        id: String,
        name: String,
    },
    Groups,
    Group,
    GroupDelete {
        id: String,
        name: String,
    },
    Masked,
    MaskedNew,
    MaskedEdit {
        id: String,
    },
}

#[derive(Default)]
struct State {
    menu: Vec<Act>,
    sheet: Sheet,
    /// Scopes of labels: id and name.
    scopes: Vec<(String, String)>,
    labels: Vec<LabelItem>,
    groups: Vec<SenderGroup>,
    /// The group in the form, its senders changed there until it is saved.
    group: Option<SenderGroup>,
    /// Mailboxes with masked addresses: id, address, options.
    masked_accounts: Vec<(String, String, MaskedOptions)>,
    masked_account: usize,
    masked: Vec<MaskedAddress>,
    /// Indices into `masked` of the rows shown.
    shown: Vec<usize>,
    /// Said above the masked list once (the address just made).
    note: String,
}

#[derive(Clone)]
struct Org {
    ctx: Ctx,
    state: Rc<RefCell<State>>,
}

/// Ties the sidebar's menu and the sheet to the page.
pub(crate) fn attach(ui: &AppWindow, ctx: &Ctx) {
    let org = Org { ctx: ctx.clone(), state: Rc::default() };
    let data = ui.global::<OrganizeData>();
    macro_rules! on {
        ($setter:ident, |$o:ident $(, $arg:ident)*| $body:expr) => {{
            let $o = org.clone();
            data.$setter(move |$($arg),*| $body);
        }};
    }
    on!(on_prepare_menu, |o, row| o.prepare_menu(row));
    on!(on_menu_chosen, |o, index| {
        let act = o.state.borrow().menu.get(index as usize).cloned();
        // The sheet opens once the menu is gone.
        if let Some(act) = act {
            let o = o.clone();
            slint::Timer::single_shot(Duration::from_millis(10), move || o.start(act));
        }
    });
    on!(on_closed, |o| o.close());
    on!(on_back, |o| o.back());
    on!(on_accepted, |o| o.accept());
    on!(on_added, |o| o.add());
    on!(on_row_action, |o, row, which| o.row_action(row as usize, which));
    on!(on_row_toggled, |o, row, on| o.toggle_masked(row as usize, on));
    on!(on_tab_chosen, |o, _tab| o.show_masked());
    on!(on_scope_chosen, |o, index| {
        o.state.borrow_mut().masked_account = index as usize;
        o.load_masked_list();
    });
    on!(on_item_added, |o| o.add_sender());
    on!(on_item_removed, |o, index| {
        let index = index as usize;
        let mut state = o.state.borrow_mut();
        if let Some(group) = state.group.as_mut().filter(|g| index < g.rules.len()) {
            group.rules.remove(index);
        }
        drop(state);
        o.show_senders();
    });

    // For pictures and tests: UWUMAIL_ORGANIZE=labels|groups|masked|folder opens that sheet.
    if let Ok(which) = std::env::var("UWUMAIL_ORGANIZE") {
        let o = org.clone();
        slint::Timer::single_shot(Duration::from_millis(300), move || {
            let act = match which.as_str() {
                "groups" => Act::Groups,
                "masked" => Act::Masked,
                "folder" => Act::NewFolder { account_id: None, parent: None },
                "group" => {
                    o.state.borrow_mut().sheet = Sheet::Groups;
                    return o.add();
                }
                _ => Act::Labels,
            };
            o.start(act);
        });
    }
}

impl Org {
    fn ui(&self) -> Option<AppWindow> {
        self.ctx.ui()
    }

    fn with_data(&self, f: impl FnOnce(&OrganizeData<'_>)) {
        if let Some(ui) = self.ui() {
            f(&ui.global::<OrganizeData>());
        }
    }

    fn online(&self) -> bool {
        self.ctx.app.borrow().online.is_some()
    }

    fn prepare_menu(&self, row: i32) {
        let app = self.ctx.app.borrow();
        let accounts = app.mailbox.store.accounts().map(|a| a.len()).unwrap_or(0);
        let acts = menu_for(usize::try_from(row).ok().and_then(|i| app.entries.get(i)), accounts);
        drop(app);
        let entries: Vec<MenuEntry> = acts
            .iter()
            .map(|act| MenuEntry {
                label: act.label().into(),
                icon: Image::default(),
                danger: act.danger(),
                heading: false,
                disabled: false,
            })
            .collect();
        self.state.borrow_mut().menu = acts;
        self.with_data(|d| d.set_menu(ModelRc::new(VecModel::from(entries))));
    }

    /// Opens the sheet on `page` with a clean form.
    fn open(&self, page: i32, title: &str) {
        let Some(ui) = self.ui() else { return };
        let d = ui.global::<OrganizeData>();
        let empty = SharedString::new;
        d.set_intro(empty());
        d.set_error(empty());
        d.set_f1_label(empty());
        d.set_f1_placeholder(empty());
        d.set_f1_hint(empty());
        d.set_f1(empty());
        d.set_f2_label(empty());
        d.set_f2_placeholder(empty());
        d.set_f2_hint(empty());
        d.set_f2(empty());
        d.set_f3_label(empty());
        d.set_f3_placeholder(empty());
        d.set_f3_hint(empty());
        d.set_f3(empty());
        d.set_option_label(empty());
        d.set_items_label(empty());
        d.set_item(empty());
        d.set_primary(empty());
        d.set_secondary(empty());
        d.set_add(empty());
        d.set_empty(empty());
        d.set_scopes_label(empty());
        d.set_colors(ModelRc::default());
        d.set_color_names(ModelRc::default());
        d.set_options(ModelRc::default());
        d.set_option(0);
        d.set_items(ModelRc::default());
        d.set_item_names(ModelRc::default());
        d.set_tabs(ModelRc::default());
        d.set_scopes(ModelRc::default());
        d.set_danger(false);
        d.set_busy(false);
        d.set_loading(false);
        d.set_title(title.into());
        d.set_page(page);
        ui.set_covered(true);
    }

    fn close(&self) {
        self.state.borrow_mut().sheet = Sheet::None;
        if let Some(ui) = self.ui() {
            ui.global::<OrganizeData>().set_page(0);
            ui.set_covered(false);
        }
    }

    /// The form's own "Abbrechen" or "Zurück": back to the list it came from.
    fn back(&self) {
        let sheet = std::mem::take(&mut self.state.borrow_mut().sheet);
        match sheet {
            Sheet::Label { .. } | Sheet::LabelDelete { .. } => self.start(Act::Labels),
            Sheet::Group | Sheet::GroupDelete { .. } => self.start(Act::Groups),
            Sheet::MaskedNew | Sheet::MaskedEdit { .. } => self.show_masked_page(),
            _ => self.close(),
        }
    }

    fn fail(&self, text: &str) {
        self.with_data(|d| {
            d.set_busy(false);
            d.set_error(text.into());
        });
    }

    fn done(&self, text: &str) {
        self.ctx.show_toast(text, "", false);
        self.changed();
    }

    /// The sidebar and the list after a change.
    fn changed(&self) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.ctx.app.borrow_mut();
        crate::show_sidebar(&ui, &mut app);
        crate::reload(&ui, &mut app);
    }

    /// Runs `work` on the engine; without one the sheet says so.
    fn remote<T, F>(&self, work: impl FnOnce(uwumail_core::Engine) -> F + 'static, done: impl FnOnce(&Org, T) + 'static)
    where
        T: Send + 'static,
        F: std::future::Future<Output = T> + Send + 'static,
    {
        if !self.online() {
            return self.fail(OFFLINE);
        }
        self.with_data(|d| {
            d.set_busy(true);
            d.set_error(SharedString::new());
        });
        let org = self.clone();
        self.ctx.remote(work, move |_, value| {
            org.with_data(|d| d.set_busy(false));
            done(&org, value);
        });
    }

    fn start(&self, act: Act) {
        match act {
            Act::Labels => return self.load_labels(),
            Act::Groups => return self.show_groups(),
            Act::Masked => return self.load_masked(),
            _ => {}
        }
        match &act {
            Act::NewFolder { parent, .. } => {
                let title =
                    parent.as_ref().map_or("Neuer Ordner".into(), |(_, name)| format!("Neuer Ordner in {name}"));
                self.open(1, &title);
                self.with_data(|d| {
                    d.set_f1_label("Name".into());
                    d.set_f1_placeholder("z. B. Rechnungen".into());
                    d.set_primary("Anlegen".into());
                });
            }
            Act::Rename { name, .. } => {
                self.open(1, "Ordner umbenennen");
                self.with_data(|d| {
                    d.set_f1_label("Name".into());
                    d.set_f1(name.into());
                    d.set_primary("Umbenennen".into());
                });
            }
            Act::Delete { folder_id, name } => {
                let store = &self.ctx.app.borrow().mailbox.store;
                let folders = store.folders(None).unwrap_or_default();
                let total = folders.iter().find(|f| &f.id == folder_id).map_or(0, |f| f.total);
                if folders.iter().any(|f| f.parent_id.as_ref() == Some(folder_id)) {
                    self.open(2, &format!("In „{name}“ liegen noch Ordner"));
                    self.with_data(|d| {
                        d.set_intro("Lösch oder verschieb erst die Ordner darin, dann den Ordner selbst.".into());
                        d.set_secondary("Schließen".into());
                    });
                } else {
                    self.open(2, &format!("„{name}“ löschen?"));
                    let body = match total {
                        0 => "Der Ordner ist leer.".to_string(),
                        1 => "Die 1 Mail darin kommt in den Papierkorb.".to_string(),
                        n => format!("Die {n} Mails darin kommen in den Papierkorb."),
                    };
                    self.with_data(|d| {
                        d.set_intro(body.into());
                        d.set_primary("Ordner löschen".into());
                        d.set_danger(true);
                    });
                }
            }
            Act::Empty { folder_id, junk } => {
                let total = self
                    .ctx
                    .app
                    .borrow()
                    .mailbox
                    .store
                    .folders(None)
                    .unwrap_or_default()
                    .iter()
                    .find(|f| &f.id == folder_id)
                    .map_or(0, |f| f.total);
                self.open(2, if *junk { "Spam-Ordner leeren?" } else { "Papierkorb leeren?" });
                let body = if total == 1 {
                    "1 Mail wird endgültig gelöscht, auch auf dem Server. Das lässt sich nicht rückgängig machen."
                        .into()
                } else {
                    format!(
                        "{total} Mails werden endgültig gelöscht, auch auf dem Server. Das lässt sich nicht rückgängig machen."
                    )
                };
                self.with_data(|d| {
                    d.set_intro(body.into());
                    d.set_primary("Endgültig löschen".into());
                    d.set_danger(true);
                });
            }
            _ => {}
        }
        self.state.borrow_mut().sheet = Sheet::Folder(act);
    }

    fn accept(&self) {
        let Some(ui) = self.ui() else { return };
        let d = ui.global::<OrganizeData>();
        let (f1, f2, f3) =
            (d.get_f1().trim().to_string(), d.get_f2().trim().to_string(), d.get_f3().trim().to_string());
        let state = self.state.borrow();
        match &state.sheet {
            Sheet::Folder(act) => {
                let act = act.clone();
                drop(state);
                self.folder_act(act, f1);
            }
            Sheet::Label { scope, id } => {
                let color = usize::try_from(d.get_color() - 1).ok().and_then(|i| LABEL_COLORS.get(i)).map(|c| c.0);
                let (scope, id) = match id {
                    // A new label: the scope picked, when there are several.
                    None => (state.scopes.get(d.get_option() as usize).map_or(scope.clone(), |s| s.0.clone()), None),
                    Some(id) => (scope.clone(), Some(id.clone())),
                };
                drop(state);
                self.save_label(scope, id, f1, color);
            }
            Sheet::LabelDelete { scope, id, name } => {
                let (scope, id, name) = (scope.clone(), id.clone(), name.clone());
                drop(state);
                self.remote(
                    move |engine| async move { engine.assist_delete_label(&scope, &id).await },
                    move |o, result| match result {
                        Ok(()) => {
                            o.done(&format!("Label „{name}“ gelöscht"));
                            o.load_labels();
                        }
                        Err(err) => o.fail(&err.message),
                    },
                );
            }
            Sheet::Group => {
                let Some(mut group) = state.group.clone() else { return };
                drop(state);
                group.name = f1;
                group.icon = GROUP_ICONS.get(d.get_option() as usize).map_or("server", |i| i.0).to_string();
                self.save_group(group);
            }
            Sheet::GroupDelete { id, name } => {
                let (id, name) = (id.clone(), name.clone());
                drop(state);
                let result = match &self.ctx.app.borrow().online {
                    Some(online) => online.engine.delete_sender_group(&id),
                    None => Err(Error::invalid(OFFLINE)),
                };
                match result {
                    Ok(()) => {
                        self.done(&format!("„{name}“ gelöscht, die Mails sind wieder im Posteingang"));
                        self.leave_if_open(|v| matches!(v, MailboxView::Group { group_id } if *group_id == id));
                        self.show_groups();
                    }
                    Err(err) => self.fail(&err.message),
                }
            }
            Sheet::MaskedNew => {
                let Some((account, _, options)) = state.masked_accounts.get(state.masked_account).cloned() else {
                    return;
                };
                drop(state);
                // 0 is "Automatisch".
                let domain =
                    usize::try_from(d.get_option() - 1).ok().and_then(|i| options.domains.as_ref()?.get(i).cloned());
                let input = MaskedInput {
                    description: f1,
                    for_domain: f2,
                    url: None,
                    email_prefix: Some(f3).filter(|p| !p.is_empty()),
                    domain,
                };
                self.remote(
                    move |engine| async move { engine.create_masked_address(&account, &input).await },
                    |o, result| match result {
                        Ok(made) => {
                            o.state.borrow_mut().note = format!("Deine neue Adresse ist bereit: {}", made.email);
                            o.ctx.show_toast(&made.email, "", false);
                            o.show_masked_page();
                            o.load_masked_list();
                        }
                        Err(err) => o.fail(&masked_error(&err)),
                    },
                );
            }
            Sheet::MaskedEdit { id } => {
                let patch = MaskedPatch { description: Some(f1), for_domain: Some(f2), ..MaskedPatch::default() };
                let id = id.clone();
                drop(state);
                self.patch_masked(id, patch, "Änderungen gespeichert".into());
            }
            _ => {}
        }
    }

    fn folder_act(&self, act: Act, name: String) {
        match act {
            Act::NewFolder { account_id, parent } => self.remote(
                {
                    let name = name.clone();
                    move |engine| async move {
                        let parent = parent.map(|p| p.0);
                        engine.create_folder(account_id.as_deref(), &name, parent.as_deref()).await
                    }
                },
                move |o, result| match result {
                    Ok(_) => {
                        o.close();
                        o.done(&format!("Ordner „{name}“ angelegt"));
                    }
                    Err(err) => o.fail(&err.message),
                },
            ),
            Act::Rename { folder_id, .. } => self.remote(
                {
                    let name = name.clone();
                    move |engine| async move { engine.rename_folder(&folder_id, &name).await }
                },
                move |o, result| match result {
                    Ok(()) => {
                        o.close();
                        o.done(&format!("Umbenannt in „{name}“"));
                    }
                    Err(err) => o.fail(&err.message),
                },
            ),
            Act::Delete { folder_id, name } => {
                let gone = folder_id.clone();
                self.remote(
                    move |engine| async move { engine.delete_folder(&folder_id).await },
                    move |o, result| match result {
                        Ok(()) => {
                            o.close();
                            o.done(&format!("Ordner „{name}“ gelöscht"));
                            o.leave_if_open(
                                |v| matches!(v, MailboxView::Folder { folder_id, .. } if *folder_id == gone),
                            );
                        }
                        Err(err) => o.fail(&err.message),
                    },
                );
            }
            Act::Empty { folder_id, .. } => self.remote(
                move |engine| async move { engine.empty_folder(&folder_id).await },
                |o, result| match result {
                    Ok(removed) => {
                        o.close();
                        o.done(&match removed {
                            0 => "Nichts zu löschen, der Ordner ist schon leer".to_string(),
                            1 => "1 Mail endgültig gelöscht".to_string(),
                            n => format!("{n} Mails endgültig gelöscht"),
                        });
                    }
                    Err(err) => o.fail(&err.message),
                },
            ),
            _ => {}
        }
    }

    /// The deleted folder or group was open: on to the first inbox.
    fn leave_if_open(&self, gone: impl Fn(&MailboxView) -> bool) {
        let inbox = {
            let app = self.ctx.app.borrow();
            if !gone(&app.view) {
                return;
            }
            app.entries
                .iter()
                .find(|e| e.role == Some(FolderRole::Inbox))
                .and_then(|e| Some((e.view.clone()?, e.label.clone())))
        };
        if let Some((view, name)) = inbox {
            self.ctx.open_view(view, &name);
        }
    }

    fn add(&self) {
        let sheet = std::mem::take(&mut self.state.borrow_mut().sheet);
        match sheet {
            Sheet::Labels => self.edit_label(None),
            Sheet::Groups => self.edit_group(SenderGroup {
                id: String::new(),
                name: String::new(),
                icon: "server".into(),
                rules: Vec::new(),
                unread: 0,
            }),
            Sheet::Masked => self.new_masked(),
            other => self.state.borrow_mut().sheet = other,
        }
    }

    fn row_action(&self, row: usize, which: i32) {
        let state = self.state.borrow();
        match &state.sheet {
            Sheet::Labels => {
                let Some(label) = state.labels.get(row).cloned() else { return };
                drop(state);
                if which == 3 {
                    self.open(2, &format!("„{}“ löschen?", label.name));
                    self.with_data(|d| {
                        d.set_intro("Es verschwindet von allen Mails, die es tragen.".into());
                        d.set_primary("Löschen".into());
                        d.set_danger(true);
                        d.set_secondary("Zurück".into());
                    });
                    self.state.borrow_mut().sheet =
                        Sheet::LabelDelete { scope: label.scope, id: label.id, name: label.name };
                } else {
                    self.edit_label(Some(label));
                }
            }
            Sheet::Groups => {
                let Some(group) = state.groups.get(row).cloned() else { return };
                drop(state);
                match which {
                    1 => {
                        self.close();
                        self.ctx.open_view(MailboxView::Group { group_id: group.id }, &group.name);
                    }
                    2 => self.edit_group(group),
                    _ => {
                        self.open(2, &format!("Gruppe „{}“ löschen?", group.name));
                        self.with_data(|d| {
                            d.set_intro("Die Mails ihrer Absender kommen wieder in den Posteingang.".into());
                            d.set_primary("Gruppe löschen".into());
                            d.set_danger(true);
                            d.set_secondary("Zurück".into());
                        });
                        self.state.borrow_mut().sheet = Sheet::GroupDelete { id: group.id, name: group.name };
                    }
                }
            }
            Sheet::Masked => {
                let Some(address) = state.shown.get(row).and_then(|&i| state.masked.get(i)).cloned() else { return };
                drop(state);
                match (which, address.state.as_str()) {
                    (1, "deleted") => self.patch_masked(
                        address.id,
                        MaskedPatch { state: Some("enabled".into()), ..MaskedPatch::default() },
                        format!("{} funktioniert wieder", address.email),
                    ),
                    (1, _) => {
                        self.open(1, &format!("{} bearbeiten", address.email));
                        self.with_data(|d| {
                            d.set_f1_label("Beschreibung".into());
                            d.set_f1_placeholder("z. B. Onlineshop".into());
                            d.set_f1(address.description.clone().into());
                            d.set_f2_label("Website".into());
                            d.set_f2(address.for_domain.clone().into());
                            d.set_primary("Speichern".into());
                            d.set_secondary("Zurück".into());
                        });
                        self.state.borrow_mut().sheet = Sheet::MaskedEdit { id: address.id };
                    }
                    _ => self.patch_masked(
                        address.id,
                        MaskedPatch { state: Some("deleted".into()), ..MaskedPatch::default() },
                        format!("{} gelöscht. Mails an sie werden jetzt abgewiesen.", address.email),
                    ),
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ labels

    fn load_labels(&self) {
        self.open(3, "Labels");
        self.state.borrow_mut().sheet = Sheet::Labels;
        self.with_data(|d| {
            d.set_intro("Deine eigenen Wörter für Arten von Mails, in der Liste und in anderen Mail-Apps (als Schlagwörter). Sie kommen über ihre Bedingungen, Erkennungen und das, was sie von dir gelernt haben, auf neue Mails, ganz ohne KI.".into());
            d.set_add("Neues Label".into());
            d.set_empty("Noch keine Labels.".into());
        });
        if !self.online() {
            // The demo: this device's labels from the store, to look at.
            let (labels, counts) = {
                let store = &self.ctx.app.borrow().mailbox.store;
                let labels = store.assist_labels().unwrap_or_default();
                let accounts: Vec<String> = store.accounts().unwrap_or_default().into_iter().map(|a| a.id).collect();
                let refs: Vec<LabelRef> = labels
                    .iter()
                    .map(|l| LabelRef { keyword: l.keyword.clone(), account_ids: accounts.clone() })
                    .collect();
                (labels, store.label_counts(&refs).unwrap_or_default())
            };
            let mut state = self.state.borrow_mut();
            state.scopes = vec![("device".into(), "Dieses Gerät".into())];
            state.labels = labels
                .into_iter()
                .zip(counts.into_iter().map(Some).chain(std::iter::repeat(None)))
                .map(|(l, count)| LabelItem {
                    scope: "device".into(),
                    id: l.id,
                    name: l.name,
                    color: l.color,
                    total: count.map_or(0, |c| c.total),
                    unread: count.map_or(0, |c| c.unread),
                })
                .collect();
            drop(state);
            return self.show_labels();
        }
        self.with_data(|d| d.set_loading(true));
        let accounts = self.ctx.app.borrow().mailbox.store.accounts().unwrap_or_default();
        self.ctx.remote(
            |engine| async move {
                let scopes = engine.assist_scopes().await?;
                let mut found = Vec::new();
                for scope in scopes.as_array().into_iter().flatten() {
                    let Some(id) = scope.get("id").and_then(Value::as_str) else { continue };
                    let labels = engine.assist_labels(id, Some("de")).await?;
                    let account = scope.get("accountId").and_then(Value::as_str).map(str::to_string);
                    found.push((id.to_string(), account, labels));
                }
                Ok::<_, Error>(found)
            },
            {
                let org = self.clone();
                move |_, result: uwumail_core::Result<Vec<(String, Option<String>, Value)>>| {
                    org.with_data(|d| d.set_loading(false));
                    match result {
                        Ok(found) => {
                            let mut state = org.state.borrow_mut();
                            state.scopes = found
                                .iter()
                                .map(|(id, account, _)| {
                                    let name = match account {
                                        Some(account) => accounts
                                            .iter()
                                            .find(|a| &a.id == account)
                                            .map_or(account.clone(), |a| a.email.clone()),
                                        None => "Andere Postfächer (dieses Gerät)".into(),
                                    };
                                    (id.clone(), name)
                                })
                                .collect();
                            state.labels = found.iter().flat_map(|(id, _, labels)| parse_labels(id, labels)).collect();
                            drop(state);
                            org.show_labels();
                        }
                        Err(err) => org.fail(&err.message),
                    }
                }
            },
        );
    }

    fn show_labels(&self) {
        let state = self.state.borrow();
        if !matches!(state.sheet, Sheet::Labels) {
            return;
        }
        let several = state.scopes.len() > 1;
        let rows: Vec<OrganizeRow> = state
            .labels
            .iter()
            .map(|label| {
                let mut detail = format!("{}, {} ungelesen", mails(label.total), label.unread);
                if several && let Some((_, name)) = state.scopes.iter().find(|s| s.0 == label.scope) {
                    detail = format!("{detail} · {name}");
                }
                OrganizeRow {
                    title: label.name.clone().into(),
                    detail: detail.into(),
                    dot: label.color.as_deref().and_then(hex_color).map_or(Color::default(), crate::rgb),
                    a1: "Bearbeiten".into(),
                    a2: SharedString::new(),
                    a3: "Löschen".into(),
                    toggle: -1,
                    spoken: SharedString::new(),
                }
            })
            .collect();
        drop(state);
        self.with_data(|d| d.set_rows(ModelRc::new(VecModel::from(rows))));
    }

    fn edit_label(&self, label: Option<LabelItem>) {
        let state = self.state.borrow();
        let scopes: Vec<MenuEntry> = state.scopes.iter().map(|s| menu_entry(&s.1)).collect();
        let default_scope = state.scopes.first().map_or("device".to_string(), |s| s.0.clone());
        let next_color = (state.labels.len() % LABEL_COLORS.len() + 1) as i32;
        drop(state);
        let title = label.as_ref().map_or("Neues Label".into(), |l| format!("„{}“ bearbeiten", l.name));
        self.open(1, &title);
        let color = match &label {
            None => next_color,
            Some(label) => label
                .color
                .as_deref()
                .and_then(|c| LABEL_COLORS.iter().position(|(hex, _)| hex.eq_ignore_ascii_case(c)))
                .map_or(0, |i| i as i32 + 1),
        };
        let mut colors = vec![Color::default()];
        colors.extend(LABEL_COLORS.iter().filter_map(|(hex, _)| hex_color(hex)).map(crate::rgb));
        let mut names: Vec<SharedString> = vec!["Keine Farbe".into()];
        names.extend(LABEL_COLORS.iter().map(|(_, name)| SharedString::from(*name)));
        let new = label.is_none();
        self.with_data(|d| {
            d.set_f1_label("Name".into());
            d.set_f1_placeholder("z. B. Reisen".into());
            d.set_f1(label.as_ref().map(|l| l.name.clone()).unwrap_or_default().into());
            d.set_colors(ModelRc::new(VecModel::from(colors)));
            d.set_color_names(ModelRc::new(VecModel::from(names)));
            d.set_color(color);
            if new && scopes.len() > 1 {
                d.set_option_label("Für".into());
                d.set_options(ModelRc::new(VecModel::from(scopes)));
            }
            d.set_primary(if new { "Label anlegen" } else { "Speichern" }.into());
            d.set_secondary("Zurück".into());
        });
        self.state.borrow_mut().sheet = match label {
            Some(label) => Sheet::Label { scope: label.scope, id: Some(label.id) },
            None => Sheet::Label { scope: default_scope, id: None },
        };
    }

    fn save_label(&self, scope: String, id: Option<String>, name: String, color: Option<&'static str>) {
        let said = match id {
            None => format!("Label „{name}“ angelegt"),
            Some(_) => "Label gespeichert".into(),
        };
        self.remote(
            move |engine| async move {
                match id {
                    None => {
                        let input = json!({
                            "name": name, "description": "", "color": color, "rules": null, "detector": null,
                            "learnSenders": true, "classifier": true, "auto": true,
                        });
                        engine.assist_create_label(&scope, input, Some("de")).await.map(drop)
                    }
                    Some(id) => engine.assist_update_label(&scope, &id, json!({ "name": name, "color": color })).await,
                }
            },
            move |o, result| match result {
                Ok(()) => {
                    o.done(&said);
                    o.load_labels();
                }
                Err(err) => o.fail(&err.message),
            },
        );
    }

    // ------------------------------------------------------------------ groups

    fn show_groups(&self) {
        self.open(3, "Absendergruppen");
        self.state.borrow_mut().sheet = Sheet::Groups;
        let groups = self.ctx.app.borrow().mailbox.store.sender_groups().unwrap_or_default();
        let rows: Vec<OrganizeRow> = groups
            .iter()
            .map(|group| {
                let detail = format!("{} Absender · {} ungelesen", group.rules.len(), group.unread);
                OrganizeRow {
                    title: group.name.clone().into(),
                    detail: detail.into(),
                    dot: Color::default(),
                    a1: "Öffnen".into(),
                    a2: "Bearbeiten".into(),
                    a3: "Gruppe löschen".into(),
                    toggle: -1,
                    spoken: SharedString::new(),
                }
            })
            .collect();
        self.state.borrow_mut().groups = groups;
        self.with_data(|d| {
            d.set_intro("Mails dieser Absender kommen nicht in den Posteingang, sondern in die Gruppe in der Seitenleiste, und melden sich nicht. Gilt nur auf diesem Gerät.".into());
            d.set_add("Neue Gruppe".into());
            d.set_empty("Noch keine Gruppen. Leg eine an und trag ihre Absender ein.".into());
            d.set_rows(ModelRc::new(VecModel::from(rows)));
        });
    }

    fn edit_group(&self, group: SenderGroup) {
        let new = group.id.is_empty();
        self.open(1, if new { "Neue Gruppe" } else { "Gruppe bearbeiten" });
        let icon = GROUP_ICONS.iter().position(|(key, _)| *key == group.icon).unwrap_or(0) as i32;
        let icons: Vec<MenuEntry> = GROUP_ICONS.iter().map(|(_, name)| menu_entry(name)).collect();
        self.with_data(|d| {
            d.set_f1_label("Name".into());
            d.set_f1_hint("Zum Beispiel Systeme, Tickets oder Rechnungen".into());
            d.set_f1(group.name.clone().into());
            d.set_option_label("Symbol".into());
            d.set_options(ModelRc::new(VecModel::from(icons)));
            d.set_option(icon);
            d.set_items_label("Absender".into());
            d.set_primary("Speichern".into());
            d.set_secondary("Zurück".into());
        });
        let mut state = self.state.borrow_mut();
        state.group = Some(group);
        state.sheet = Sheet::Group;
        drop(state);
        self.show_senders();
    }

    fn show_senders(&self) {
        let rules = self.state.borrow().group.as_ref().map(|g| g.rules.clone()).unwrap_or_default();
        let names: Vec<SharedString> = rules
            .iter()
            .map(|rule| match rule.strip_prefix('@') {
                Some(domain) => format!("alle von @{domain}").into(),
                None => rule.into(),
            })
            .collect();
        let rules: Vec<SharedString> = rules.into_iter().map(Into::into).collect();
        self.with_data(|d| {
            d.set_items(ModelRc::new(VecModel::from(rules)));
            d.set_item_names(ModelRc::new(VecModel::from(names)));
        });
    }

    /// A sender typed in joins the form's list; the engine checks it when the group is saved.
    fn add_sender(&self) {
        let Some(ui) = self.ui() else { return };
        let d = ui.global::<OrganizeData>();
        let rule = d.get_item().trim().to_lowercase();
        if rule.is_empty() {
            return;
        }
        let mut state = self.state.borrow_mut();
        if let Some(group) = state.group.as_mut().filter(|g| !g.rules.contains(&rule)) {
            group.rules.push(rule);
        }
        drop(state);
        d.set_item(SharedString::new());
        self.show_senders();
    }

    fn save_group(&self, group: SenderGroup) {
        let result = match &self.ctx.app.borrow().online {
            Some(online) => online.engine.save_sender_group(&group),
            None => Err(Error::invalid(OFFLINE)),
        };
        match result {
            Ok(saved) => {
                self.done(&format!("Gruppe „{}“ gespeichert", saved.name));
                self.show_groups();
            }
            Err(err) => self.fail(&err.message),
        }
    }

    // ------------------------------------------------------------------ masked addresses

    fn load_masked(&self) {
        self.show_masked_page();
        if !self.online() {
            return self.with_data(|d| {
                d.set_add(SharedString::new());
                d.set_empty(OFFLINE.into());
            });
        }
        self.with_data(|d| d.set_loading(true));
        let accounts = self.ctx.app.borrow().mailbox.store.accounts().unwrap_or_default();
        self.ctx.remote(|engine| async move { engine.server_account_features().await }, {
            let org = self.clone();
            move |_, result: uwumail_core::Result<Vec<uwumail_core::engine::ServerAccountFeatures>>| {
                let found: Vec<(String, String, MaskedOptions)> = result
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|f| {
                        let email = accounts.iter().find(|a| a.id == f.account_id)?.email.clone();
                        Some((f.account_id, email, f.masked?))
                    })
                    .collect();
                let none = found.is_empty();
                {
                    let mut state = org.state.borrow_mut();
                    state.masked_accounts = found;
                    state.masked_account = 0;
                    state.masked.clear();
                }
                org.show_masked_page();
                if none {
                    org.with_data(|d| {
                        d.set_loading(false);
                        d.set_add(SharedString::new());
                        d.set_empty(
                            "Maskierte Adressen gibt es für Postfächer auf einem UwUMail-Server, der sie anbietet."
                                .into(),
                        );
                    });
                } else {
                    org.load_masked_list();
                }
            }
        });
    }

    /// The list page of masked addresses, from what is loaded.
    fn show_masked_page(&self) {
        let state = self.state.borrow();
        let accounts: Vec<MenuEntry> = state.masked_accounts.iter().map(|a| menu_entry(&a.1)).collect();
        let account = state.masked_account;
        let options = state.masked_accounts.get(account).map(|a| a.2.clone());
        let note = state.note.clone();
        drop(state);
        let tab = self.ui().map_or(0, |ui| ui.global::<OrganizeData>().get_tab());
        self.open(3, "Maskierte Adressen");
        self.state.borrow_mut().sheet = Sheet::Masked;
        // The server names the domains, and there are none: nobody enabled them for this account.
        let closed = options.as_ref().and_then(|o| o.domains.as_ref()).is_some_and(Vec::is_empty);
        let intro = if closed {
            "Maskierte Adressen sind für dich nicht freigeschaltet. Die, die du schon hast, funktionieren weiter und lassen sich hier verwalten.".to_string()
        } else if !note.is_empty() {
            note
        } else {
            "Eine maskierte Adresse ist eine zufällige Adresse für eine einzelne Website. Mails an sie kommen hier an, aber die Seite erfährt deine echte Adresse nie. Bekommt eine davon Spam, weißt du, wer sie weitergegeben hat, und schaltest sie ab.".into()
        };
        let tabs: Vec<SharedString> = ["Aktiv", "Aus", "Gelöscht"].into_iter().map(Into::into).collect();
        self.with_data(|d| {
            d.set_intro(intro.into());
            d.set_scopes_label("Postfach".into());
            d.set_scopes(ModelRc::new(VecModel::from(accounts)));
            d.set_scope(account as i32);
            d.set_tabs(ModelRc::new(VecModel::from(tabs)));
            d.set_tab(tab);
            if options.is_some() && !closed {
                d.set_add("Neue maskierte Adresse".into());
            }
        });
        self.show_masked();
    }

    fn load_masked_list(&self) {
        let account = {
            let state = self.state.borrow();
            state.masked_accounts.get(state.masked_account).map(|a| a.0.clone())
        };
        let Some(account) = account else { return };
        self.with_data(|d| d.set_loading(true));
        let org = self.clone();
        self.ctx.remote(
            move |engine| async move { engine.masked_addresses(&account).await },
            move |_, result| {
                org.with_data(|d| d.set_loading(false));
                match result {
                    Ok(list) => {
                        org.state.borrow_mut().masked = list;
                        org.show_masked();
                    }
                    Err(err) => org.fail(&masked_error(&err)),
                }
            },
        );
    }

    /// The rows of the chosen tab.
    fn show_masked(&self) {
        let Some(ui) = self.ui() else { return };
        let d = ui.global::<OrganizeData>();
        let tab = d.get_tab();
        let mut state = self.state.borrow_mut();
        if !matches!(state.sheet, Sheet::Masked) {
            return;
        }
        state.shown = (0..state.masked.len()).filter(|&i| masked_in_tab(&state.masked[i], tab)).collect();
        let rows: Vec<OrganizeRow> = state
            .shown
            .iter()
            .map(|&i| {
                let a = &state.masked[i];
                let mut detail: Vec<String> =
                    [a.description.clone(), a.for_domain.clone()].into_iter().filter(|s| !s.is_empty()).collect();
                detail.push(format!("Angelegt am {}", short_date(&a.created_at)));
                detail.push(
                    a.last_message_at
                        .as_deref()
                        .map_or("noch keine Mail".into(), |at| format!("letzte Mail am {}", short_date(at))),
                );
                let mut detail = detail.join(" · ");
                if a.state == "pending" {
                    detail.push_str(
                        "\nWartet auf ihre erste Mail. Kommt innerhalb von 24 Stunden keine, wird sie gelöscht.",
                    );
                }
                let deleted = a.state == "deleted";
                OrganizeRow {
                    title: a.email.clone().into(),
                    detail: detail.into(),
                    dot: Color::default(),
                    a1: if deleted { "Wiederherstellen" } else { "Bearbeiten" }.into(),
                    a2: SharedString::new(),
                    a3: if deleted { "" } else { "Löschen" }.into(),
                    // A waiting address is on (`MaskedAddresses.tsx`), a deleted one has no switch.
                    toggle: match a.state.as_str() {
                        "deleted" => -1,
                        "disabled" => 0,
                        _ => 1,
                    },
                    spoken: SharedString::new(),
                }
            })
            .collect();
        drop(state);
        d.set_empty(
            match tab {
                1 => "Keine ist ausgeschaltet.",
                2 => "Keine ist gelöscht.",
                _ => "Noch keine maskierten Adressen. Leg eine für die nächste Seite an, bei der du dich anmeldest.",
            }
            .into(),
        );
        d.set_rows(ModelRc::new(VecModel::from(rows)));
    }

    fn new_masked(&self) {
        let options = {
            let state = self.state.borrow();
            state.masked_accounts.get(state.masked_account).map(|a| a.2.clone())
        };
        let Some(options) = options else { return };
        self.open(1, "Neue maskierte Adresse");
        let domains = options.domains.clone().unwrap_or_default();
        self.with_data(|d| {
            d.set_f1_label("Beschreibung".into());
            d.set_f1_placeholder("z. B. Onlineshop".into());
            d.set_f2_label("Website".into());
            d.set_f2_placeholder("shop.example".into());
            d.set_f3_label("Präfix (optional)".into());
            d.set_f3_hint("Steht vor dem zufälligen Teil, etwa shop.maple.otter482@…".into());
            if !domains.is_empty() {
                let mut entries = vec![menu_entry("Automatisch")];
                entries.extend(domains.iter().map(|d| menu_entry(&format!("@{d}"))));
                d.set_option_label("Domain".into());
                d.set_options(ModelRc::new(VecModel::from(entries)));
            }
            d.set_primary("Adresse anlegen".into());
            d.set_secondary("Zurück".into());
        });
        self.state.borrow_mut().sheet = Sheet::MaskedNew;
    }

    fn toggle_masked(&self, row: usize, on: bool) {
        let address = {
            let state = self.state.borrow();
            state.shown.get(row).and_then(|&i| state.masked.get(i)).cloned()
        };
        let Some(address) = address else { return };
        let state = if on { "enabled" } else { "disabled" };
        self.patch_masked(
            address.id,
            MaskedPatch { state: Some(state.into()), ..MaskedPatch::default() },
            "Änderungen gespeichert".into(),
        );
    }

    fn patch_masked(&self, id: String, patch: MaskedPatch, said: String) {
        let account = {
            let state = self.state.borrow();
            state.masked_accounts.get(state.masked_account).map(|a| a.0.clone())
        };
        let Some(account) = account else { return };
        self.remote(
            move |engine| async move { engine.update_masked_address(&account, &id, &patch).await },
            move |o, result| {
                if !matches!(o.state.borrow().sheet, Sheet::Masked) {
                    o.show_masked_page();
                }
                match result {
                    Ok(()) => o.ctx.show_toast(&said, "", false),
                    Err(err) => o.ctx.show_toast(&masked_error(&err), "", true),
                }
                o.load_masked_list();
            },
        );
    }
}

fn menu_entry(label: &str) -> MenuEntry {
    MenuEntry { label: label.into(), icon: Image::default(), danger: false, heading: false, disabled: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::Icon;

    fn folder(label: &str, role: Option<FolderRole>, icon: Icon) -> Entry {
        Entry {
            label: label.into(),
            unread: 0,
            icon,
            depth: 0,
            color: None,
            view: Some(MailboxView::Folder { account_id: "a".into(), folder_id: format!("f-{label}") }),
            role,
        }
    }

    #[test]
    fn the_menu_fits_the_row() {
        let own = menu_for(Some(&folder("Rechnungen", None, Icon::Folder)), 2);
        assert_eq!(
            own.iter().map(Act::label).collect::<Vec<_>>(),
            [
                "Neuer Ordner",
                "Neuer Ordner darin",
                "Umbenennen",
                "Ordner löschen",
                "Labels verwalten",
                "Absendergruppen",
                "Maskierte Adressen"
            ]
        );
        let trash = menu_for(Some(&folder("Papierkorb", Some(FolderRole::Trash), Icon::Trash)), 2);
        assert!(trash.contains(&Act::Empty { folder_id: "f-Papierkorb".into(), junk: false }));
        assert!(!trash.iter().any(|a| matches!(a, Act::Rename { .. } | Act::Delete { .. })));
        let inbox = menu_for(Some(&folder("Posteingang", Some(FolderRole::Inbox), Icon::Inbox)), 2);
        assert!(!inbox.iter().any(|a| matches!(a, Act::Rename { .. } | Act::Empty { .. })));
        // The engine's folder for snoozed mail keeps its name.
        let snoozed = menu_for(Some(&folder("Snoozed", None, Icon::Snoozed)), 2);
        assert!(!snoozed.iter().any(|a| matches!(a, Act::Rename { .. })));
        // A heading: a new folder only where the mailbox is clear.
        assert_eq!(menu_for(None, 1)[0], Act::NewFolder { account_id: None, parent: None });
        assert_eq!(menu_for(None, 2)[0], Act::Labels);
    }

    #[test]
    fn labels_come_from_either_scope() {
        let labels = json!([
            { "id": "g1", "name": "Reisen", "color": "#0ea5e9", "totalEmails": 4, "unreadEmails": 1 },
            { "id": 7, "name": "Rechnung", "color": null, "totalEmails": null },
            { "id": "broken" },
        ]);
        let parsed = parse_labels("device", &labels);
        assert_eq!(parsed.len(), 2);
        assert_eq!((parsed[0].total, parsed[0].unread, parsed[0].color.as_deref()), (4, 1, Some("#0ea5e9")));
        assert_eq!((parsed[1].id.as_str(), parsed[1].total, parsed[1].color.as_deref()), ("7", 0, None));
    }

    #[test]
    fn masked_tabs_and_dates() {
        let address = |state: &str| MaskedAddress {
            id: "1".into(),
            email: "x@example.com".into(),
            state: state.into(),
            for_domain: String::new(),
            description: String::new(),
            url: None,
            created_at: "2026-12-01T10:00:00Z".into(),
            last_message_at: None,
            created_by: String::new(),
        };
        assert!(masked_in_tab(&address("pending"), 0) && masked_in_tab(&address("enabled"), 0));
        assert!(masked_in_tab(&address("disabled"), 1) && masked_in_tab(&address("deleted"), 2));
        assert!(!masked_in_tab(&address("deleted"), 0));
        assert_eq!(short_date("2026-12-01T10:00:00Z"), "01.12.2026");
        assert_eq!(short_date("x"), "x");
    }
}
