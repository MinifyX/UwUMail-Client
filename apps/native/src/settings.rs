//! The settings page: the choices that follow the account, held as
//! [`uwumail_core::settings_sync::SyncedSettings`]. Every change is checked and applied by the
//! core (`is_syncable`, `apply_to_settings`) and noted as a patch the server still has to get,
//! the way the settings sync queue takes it. This file only maps the page's Selects and Switches
//! onto the server's keys.
//!
//! `UWUMAIL_NATIVE_SETTINGS=<file.json>` keeps the values in that file between starts (the keys and
//! values of the server's settings, as `settings_to_values` writes them); without it they live as
//! long as the window.

use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use serde_json::{Value, json};
use uwumail_core::settings_sync::{
    SettingsPatch, SettingsValues, SyncedSettings, apply_patch, apply_to_settings, is_syncable, settings_to_values,
};

use uwumail_core::store::Store;

use crate::look::Look;
use crate::{AccountRow, AppWindow, SettingsData, SettingsForm, Tokens};

/// The options of each Select, in the page's order, by the setting's key on the server.
const OPTIONS: [(&str, &[&str]); 7] = [
    ("theme", &["system", "light", "dark"]),
    ("tone", &["playful", "neutral"]),
    ("language", &["system", "de", "en"]),
    ("nyu.animations", &["on", "reduced", "off"]),
    ("mailAppearance", &["auto", "light", "dark"]),
    ("remoteImages", &["ask", "always"]),
    ("undoSendSeconds", &["0", "5", "10", "20", "30"]),
];

pub struct Settings {
    current: SyncedSettings,
    /// Changes the server has not taken yet (`null` removes a key).
    pending: SettingsPatch,
    file: Option<PathBuf>,
}

impl Settings {
    /// The settings in `file`, or the app's defaults when there is none or it cannot be read.
    pub fn load(file: Option<PathBuf>) -> Settings {
        let values: SettingsValues = file
            .as_deref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let defaults = SyncedSettings::default();
        let current = defaults.with_changes(&apply_to_settings(&defaults, &values));
        Settings { current, pending: SettingsPatch::new(), file }
    }

    pub fn from_env() -> Settings {
        Settings::load(std::env::var_os("UWUMAIL_NATIVE_SETTINGS").map(PathBuf::from))
    }

    #[cfg(test)]
    pub fn current(&self) -> &SyncedSettings {
        &self.current
    }

    #[cfg(test)]
    pub fn pending(&self) -> &SettingsPatch {
        &self.pending
    }

    /// Option `index` of the Select for `key`. False when there is no such option or the core
    /// refuses the value.
    pub fn choose(&mut self, key: &str, index: usize) -> bool {
        let Some((_, options)) = OPTIONS.iter().find(|(k, _)| *k == key) else { return false };
        let Some(option) = options.get(index) else { return false };
        let value = match key {
            "undoSendSeconds" => option.parse::<u32>().map(|s| json!(s)).unwrap_or(Value::Null),
            _ => json!(option),
        };
        self.set(key, value)
    }

    pub fn toggle(&mut self, key: &str, on: bool) -> bool {
        self.set(key, Value::Bool(on))
    }

    fn set(&mut self, key: &str, value: Value) -> bool {
        if !is_syncable(key, &value) {
            return false;
        }
        let mut patch = SettingsPatch::new();
        patch.insert(key.to_string(), value);
        let changes = apply_to_settings(&self.current, &patch);
        let next = self.current.with_changes(&changes);
        if next == self.current {
            return false;
        }
        self.current = next;
        self.pending = apply_patch(&self.pending, &patch);
        self.save();
        true
    }

    fn save(&self) {
        let Some(path) = &self.file else { return };
        let values = settings_to_values(&self.current);
        if let Ok(bytes) = serde_json::to_vec_pretty(&values)
            && let Err(err) = std::fs::write(path, bytes)
        {
            crate::body::log(&format!("settings not saved: {err}"));
        }
    }

    /// The page's state: an index per Select, a flag per Switch.
    pub fn form(&self) -> SettingsForm {
        let s = &self.current;
        let undo = s.undo_send_seconds.to_string();
        SettingsForm {
            theme: index("theme", &s.theme),
            tone: index("tone", &s.tone),
            language: index("language", &s.language),
            nyu: index("nyu.animations", &s.nyu_animations),
            mail_appearance: index("mailAppearance", &s.mail_appearance),
            dark_images: s.dark_images,
            sender_pictures: s.sender_pictures,
            conversations: s.conversations,
            remote_images: index("remoteImages", &s.remote_images),
            link_confirm: s.link_confirm,
            detect_events: s.detect_events,
            undo_send: index("undoSendSeconds", &undo),
            attachment_reminder: s.attachment_reminder,
        }
    }

    /// One sentence on where the settings are.
    pub fn status(&self) -> String {
        let place = match &self.file {
            Some(_) => "Gespeichert auf diesem Gerät.",
            None => "Gilt bis zum Schließen der App.",
        };
        match self.pending.len() {
            0 => place.to_string(),
            1 => format!("{place} 1 Änderung geht mit dem nächsten Abgleich an dein Konto."),
            n => format!("{place} {n} Änderungen gehen mit dem nächsten Abgleich an dein Konto."),
        }
    }

    /// The window's theme (an index into `look::THEMES`) for the theme setting: the system's scheme
    /// for "system", high contrast while the system asks for it.
    pub fn theme_index(&self, system_scheme: i32, high_contrast: bool) -> i32 {
        let dark = match self.current.theme.as_str() {
            "light" => false,
            "dark" => true,
            _ => system_scheme == 1,
        };
        i32::from(dark) + if high_contrast { 2 } else { 0 }
    }

    #[cfg(test)]
    fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

/// Connects the page to the window and gives the window the theme the setting asks for (unless
/// `UWUMAIL_THEME` forced one).
pub fn attach(ui: &AppWindow, settings: Settings, look: &Look, store: &Store) {
    let data = ui.global::<SettingsData>();
    data.set_form(settings.form());
    data.set_status(settings.status().into());
    data.set_accounts(ModelRc::new(VecModel::from(account_rows(store))));
    let forced = look.theme.is_some();
    let high_contrast = look.high_contrast;
    if !forced {
        ui.global::<Tokens>().set_theme(settings.theme_index(ui.get_system_scheme(), high_contrast));
    }
    let settings = Rc::new(RefCell::new(settings));
    let changed = {
        let weak = ui.as_weak();
        let settings = settings.clone();
        move |key: &str| {
            let Some(ui) = weak.upgrade() else { return };
            let settings = settings.borrow();
            let data = ui.global::<SettingsData>();
            data.set_form(settings.form());
            data.set_status(settings.status().into());
            if key == "theme" && !forced {
                let tokens = ui.global::<Tokens>();
                tokens.set_theme(settings.theme_index(ui.get_system_scheme(), high_contrast));
                crate::follow_theme(ui.window(), &tokens);
            }
        }
    };
    let changed = Rc::new(changed);
    data.on_choose({
        let (settings, changed) = (settings.clone(), changed.clone());
        move |key, index| {
            // Refused or not, the page then shows what holds.
            settings.borrow_mut().choose(&key, index.max(0) as usize);
            changed(&key);
        }
    });
    data.on_toggle(move |key, on| {
        settings.borrow_mut().toggle(&key, on);
        changed(&key);
    });
}

/// Where `value` is among the options of `key`; the first option for a value the page has no
/// option for.
fn index(key: &str, value: &str) -> i32 {
    OPTIONS
        .iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, options)| options.iter().position(|o| *o == value))
        .unwrap_or(0) as i32
}

/// The mailboxes on this device, for the page's list.
pub fn account_rows(store: &Store) -> Vec<AccountRow> {
    use uwumail_core::model::Protocol;
    store
        .accounts()
        .unwrap_or_default()
        .into_iter()
        .map(|account| {
            let detail = match account.protocol {
                Protocol::Jmap => format!("JMAP · {}", account.jmap_url.as_deref().unwrap_or(&account.imap.host)),
                _ => format!("IMAP · {}", account.imap.host),
            };
            AccountRow {
                initials: crate::initials(&account.name).into(),
                tint: crate::avatar_color(&account.email),
                name: account.name.into(),
                email: account.email.into(),
                detail: detail.into(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_is_a_value_the_core_takes() {
        for (key, options) in OPTIONS {
            for (i, _) in options.iter().enumerate() {
                let mut settings = Settings::load(None);
                // The default option changes nothing; every other one must be taken.
                let before = settings.form();
                let taken = settings.choose(key, i);
                assert!(taken || settings.form() == before, "{key} #{i}");
            }
        }
    }

    #[test]
    fn the_page_starts_with_the_apps_defaults() {
        let settings = Settings::load(None);
        let form = settings.form();
        assert_eq!((form.theme, form.tone, form.language, form.nyu), (0, 0, 0, 0));
        // 10 seconds is the third option.
        assert_eq!(form.undo_send, 2);
        assert!(form.conversations && form.link_confirm && form.attachment_reminder);
        assert!(settings.pending().is_empty());
    }

    #[test]
    fn a_change_is_applied_and_waits_for_the_server() {
        let mut settings = Settings::load(None);
        assert!(settings.choose("theme", 2));
        assert!(settings.toggle("conversations", false));
        assert!(settings.choose("undoSendSeconds", 4));
        assert_eq!(settings.current().theme, "dark");
        assert!(!settings.current().conversations);
        assert_eq!(settings.current().undo_send_seconds, 30);
        assert_eq!(settings.pending().get("undoSendSeconds"), Some(&json!(30)));
        assert_eq!(settings.pending().len(), 3);
        // The same value again is no change.
        assert!(!settings.choose("theme", 2));
        assert!(settings.status().contains("3 Änderungen"));
    }

    #[test]
    fn unknown_keys_and_options_are_refused() {
        let mut settings = Settings::load(None);
        assert!(!settings.choose("theme", 9));
        assert!(!settings.choose("nope", 0));
        assert!(!settings.toggle("theme", true));
        assert!(settings.pending().is_empty());
    }

    #[test]
    fn the_theme_follows_the_setting_and_high_contrast() {
        let mut settings = Settings::load(None);
        assert_eq!(settings.theme_index(1, false), 1);
        assert_eq!(settings.theme_index(0, true), 2);
        settings.choose("theme", 2);
        assert_eq!(settings.theme_index(0, false), 1);
        assert_eq!(settings.theme_index(0, true), 3);
        settings.choose("theme", 1);
        assert_eq!(settings.theme_index(1, false), 0);
    }

    #[test]
    fn a_file_keeps_the_settings_between_starts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::load(Some(path.clone()));
        assert_eq!(settings.file(), Some(path.as_path()));
        settings.choose("tone", 1);
        settings.toggle("darkImages", false);
        let again = Settings::load(Some(path));
        assert_eq!(again.current().tone, "neutral");
        assert!(!again.current().dark_images);
        // A fresh start has nothing pending: the file holds values, not the queue.
        assert!(again.pending().is_empty());
    }
}
