//! The command palette (Ctrl/Cmd+K, the Tauri app's `shell/CommandPalette.tsx` with the commands of
//! `shell/commands.ts`): the mail shortcuts, the places and the tools, filtered as one types. A mail
//! command runs as its shortcut would (`key` from lib.rs), so both do the same.

use std::cell::RefCell;

use slint::{ComponentHandle, Image, ModelRc, VecModel};

use crate::{AppWindow, Icons, PaletteData, PaletteRow};

/// What a command does.
#[derive(Clone, Copy)]
pub enum Do {
    /// Presses these keys, one after the other (`g`, then `i`).
    Keys(&'static [&'static str]),
    /// Opens a page of the bar.
    Section(i32),
    /// Opens a tool.
    Tool(fn(&AppWindow)),
}

#[derive(Clone)]
pub struct Command {
    pub title: String,
    /// The shortcut, shown on the right.
    pub keys: &'static str,
    pub icon: fn(&Icons) -> Image,
    /// Only offered while a conversation is open.
    pub needs_thread: bool,
    pub run: Do,
}

fn command(title: &str, keys: &'static str, icon: fn(&Icons) -> Image, needs_thread: bool, run: Do) -> Command {
    Command { title: title.into(), keys, icon, needs_thread, run }
}

/// Every command, in the palette's order.
pub fn commands() -> Vec<Command> {
    use Do::*;
    let mut list = vec![
        command("Suchen", "/", |i| i.get_search(), false, Keys(&["/"])),
        command("Archivieren", "e", |i| i.get_archive(), true, Keys(&["e"])),
        command("Löschen", "#", |i| i.get_delete(), true, Keys(&["#"])),
        command("Markieren oder Markierung entfernen", "s", |i| i.get_favorite(), true, Keys(&["s"])),
        command("Als ungelesen markieren", "u", |i| i.get_mail(), true, Keys(&["u"])),
        command("Verschieben", "v", |i| i.get_move(), true, Keys(&["v"])),
        command("Label vergeben", "l", |i| i.get_label(), true, Keys(&["l"])),
        command("Zurückstellen", "b", |i| i.get_pending(), true, Keys(&["b"])),
        command("Als Spam markieren", "!", |i| i.get_spam(), true, Keys(&["!"])),
        command("Alle als gelesen markieren", "Umschalt+I", |i| i.get_unread(), false, Keys(&["I"])),
        command("Letzte Aktion rückgängig", "z", |i| i.get_back(), false, Keys(&["z"])),
        command("Zum Posteingang", "g i", |i| i.get_inbox(), false, Keys(&["g", "i"])),
        command("Zu Gesendet", "g s", |i| i.get_send(), false, Keys(&["g", "s"])),
        command("Zu Entwürfe", "g d", |i| i.get_drafts(), false, Keys(&["g", "d"])),
        command("Zu Markiert", "g f", |i| i.get_favorite(), false, Keys(&["g", "f"])),
        command("Zurück zur Mail", "", |i| i.get_mail(), false, Section(0)),
        command("Zum Kalender", "", |i| i.get_calendar(), false, Section(1)),
        command("Zu den Kontakten", "", |i| i.get_contacts(), false, Section(2)),
        command("Mail-Regeln", "", |i| i.get_folder(), false, Tool(crate::rules::open)),
        command("Aus Backups zurückholen", "", |i| i.get_refresh(), false, Tool(crate::backups::open)),
        command("Freigaben für KI-Assistenten", "", |i| i.get_ai(), false, Tool(crate::approvals::open)),
        command("Gemeinsame Postfächer", "", |i| i.get_inbox(), false, Tool(crate::shared::open)),
        command("Privat & Business trennen", "", |i| i.get_settings(), false, Tool(crate::workspaces::open)),
    ];
    if crate::workspaces::enabled() {
        let [private, business] = crate::workspaces::names();
        list.push(command(&format!("Zu {private} wechseln"), "g p", |i| i.get_mail(), false, Keys(&["g", "p"])));
        list.push(command(&format!("Zu {business} wechseln"), "g b", |i| i.get_mail(), false, Keys(&["g", "b"])));
    }
    list.push(command("Tastenkürzel", "?", |i| i.get_help(), false, Keys(&["?"])));
    list
}

/// The commands that fit what was typed: every word somewhere in the title or the shortcut.
pub fn matching(commands: &[Command], query: &str, has_thread: bool) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    commands
        .iter()
        .enumerate()
        .filter(|(_, c)| has_thread || !c.needs_thread)
        .filter(|(_, c)| {
            let text = format!("{} {}", c.title, c.keys).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

struct State {
    ui: slint::Weak<AppWindow>,
    commands: Vec<Command>,
    shown: Vec<usize>,
    keys: Box<dyn Fn(&str)>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn show(state: &mut State, ui: &AppWindow, query: &str) {
    let has_thread = ui.get_current_thread() >= 0 && ui.get_section() == 0;
    state.shown = matching(&state.commands, query, has_thread);
    let icons = ui.global::<Icons>();
    let rows: Vec<PaletteRow> = state
        .shown
        .iter()
        .map(|i| {
            let c = &state.commands[*i];
            PaletteRow { title: c.title.as_str().into(), keys: c.keys.into(), icon: (c.icon)(&icons) }
        })
        .collect();
    let data = ui.global::<PaletteData>();
    data.set_rows(ModelRc::new(VecModel::from(rows)));
    data.set_current(0);
}

/// `keys` presses a shortcut of the mail page.
pub fn attach(ui: &AppWindow, keys: impl Fn(&str) + 'static) {
    STATE.with(|s| {
        *s.borrow_mut() =
            Some(State { ui: ui.as_weak(), commands: commands(), shown: Vec::new(), keys: Box::new(keys) })
    });
    let data = ui.global::<PaletteData>();
    data.on_search(|query| {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            if let Some(ui) = state.ui.upgrade() {
                show(state, &ui, &query);
            }
        })
    });
    data.on_run(|index| {
        // Taken out first: a command may open the palette's neighbours, which ask for the state.
        let found = STATE.with(|s| {
            let s = s.borrow();
            let state = s.as_ref()?;
            let ui = state.ui.upgrade()?;
            let command = state.shown.get(index as usize).map(|i| state.commands[*i].run)?;
            Some((ui, command))
        });
        let Some((ui, run)) = found else { return };
        match run {
            Do::Keys(keys) => STATE.with(|s| {
                // Mail commands work on the mail page.
                if keys != ["?"] && ui.get_section() != 0 {
                    ui.set_section(0);
                    ui.invoke_section_changed(0);
                }
                if let Some(state) = s.borrow().as_ref() {
                    for key in keys {
                        (state.keys)(key);
                    }
                }
            }),
            Do::Section(section) => {
                ui.set_section(section);
                ui.invoke_section_changed(section);
            }
            Do::Tool(open) => open(&ui),
        }
    });
}

/// Opens the palette with an empty query.
pub fn open(ui: &AppWindow) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(state) = s.as_mut() else { return };
        state.commands = commands();
        show(state, ui, "");
    });
    let data = ui.global::<PaletteData>();
    data.set_query("".into());
    data.set_open(true);
}

/// For pictures and tests: `UWUMAIL_NATIVE_TOOL=<name>` opens a tool once the window is up
/// (palette, rules, rules-edit, backups, approvals, shared, workspaces).
pub fn open_from_env(ui: &AppWindow) {
    let Ok(name) = std::env::var("UWUMAIL_NATIVE_TOOL") else { return };
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        let Some(ui) = weak.upgrade() else { return };
        let open: fn(&AppWindow) = match name.as_str() {
            "palette" => open,
            "rules-edit" => |ui| {
                crate::rules::open(ui);
                ui.global::<crate::RulesData>().invoke_edit(1);
            },
            "rules" => crate::rules::open,
            "backups" => crate::backups::open,
            "approvals" => crate::approvals::open,
            "shared" => crate::shared::open,
            "workspaces" => crate::workspaces::open,
            _ => return,
        };
        open(&ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_by_words_and_by_the_open_mail() {
        let list = commands();
        let titles = |found: Vec<usize>| found.iter().map(|i| list[*i].title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(matching(&list, "archiv", true)), ["Archivieren"]);
        assert!(matching(&list, "archiv", false).is_empty());
        assert_eq!(titles(matching(&list, "zu gesendet", false)), ["Zu Gesendet"]);
        // The shortcut counts too.
        assert_eq!(titles(matching(&list, "umschalt", false)), ["Alle als gelesen markieren"]);
        assert_eq!(matching(&list, "", false).len(), list.iter().filter(|c| !c.needs_thread).count());
        assert!(matching(&list, "gibt es nicht", true).is_empty());
    }
}
