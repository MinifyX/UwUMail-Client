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

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use serde_json::{Value, json};
use uwumail_core::settings_sync::{
    QUIET_HOURS_KEY, QuietHours, SettingsPatch, SettingsValues, SyncedSettings, apply_to_settings, is_syncable,
    settings_to_values,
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

    /// Sets `key`; `null` removes a list entry or turns the quiet hours off.
    fn set(&mut self, key: &str, value: Value) -> bool {
        let removal = value.is_null() && (key.contains(':') || key == QUIET_HOURS_KEY);
        if !removal && !is_syncable(key, &value) {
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
        // The latest value of a key goes to the server, a `null` too.
        self.pending.insert(key.to_string(), patch[key].clone());
        self.save();
        true
    }

    /// The quiet hours as the page shows them; `days` Monday first. An error for times the core
    /// doesn't take ("HH:MM").
    pub fn set_quiet_hours(&mut self, enabled: bool, from: &str, to: &str, days: [bool; 7]) -> Result<(), String> {
        let hours = QuietHours {
            enabled,
            from: from.trim().to_string(),
            to: to.trim().to_string(),
            // Monday first on the page, Sunday = 0 on the server.
            days: (0..7u8).filter(|day| days[(usize::from(*day) + 6) % 7]).collect(),
        };
        if hours == self.current.quiet_hours {
            return Ok(());
        }
        let value = serde_json::to_value(&hours).unwrap_or(Value::Null);
        if enabled && !is_syncable(QUIET_HOURS_KEY, &value) {
            return Err("Gib die Zeiten als Stunde:Minute ein, etwa 22:00, und wähle mindestens einen Tag.".into());
        }
        if enabled {
            self.set(QUIET_HOURS_KEY, value);
        } else {
            self.set(QUIET_HOURS_KEY, Value::Null);
        }
        // Times and days stay on this device while the quiet hours are off.
        self.current.quiet_hours = hours;
        self.save();
        Ok(())
    }

    /// Adds an address or `@domain` whose pictures always load, or a site whose links open without
    /// asking. An error says what the core didn't take.
    pub fn add_entry(&mut self, list: &str, text: &str) -> Result<(), String> {
        let entry = match list {
            "trustedSenders" => text.trim().to_lowercase(),
            "linkDomains" => link_domain(text).ok_or("Das ist keine Adresse einer Webseite.")?,
            _ => return Err(String::new()),
        };
        let key = format!("{list}:{entry}");
        if !is_syncable(&key, &Value::Bool(true)) {
            return Err(match list {
                "trustedSenders" => {
                    "Gib eine E-Mail-Adresse oder eine Domain mit @ davor ein, etwa @example.com.".into()
                }
                _ => "Das ist keine Adresse einer Webseite.".into(),
            });
        }
        self.set(&key, Value::Bool(true));
        Ok(())
    }

    pub fn remove_entry(&mut self, list: &str, entry: &str) -> bool {
        self.set(&format!("{list}:{entry}"), Value::Null)
    }

    pub fn entries(&self, list: &str) -> Vec<String> {
        let mut entries = match list {
            "trustedSenders" => self.current.trusted_senders.clone(),
            "linkDomains" => self.current.link_domains.clone(),
            _ => Vec::new(),
        };
        entries.sort();
        entries
    }

    /// The quiet hours for the page: on, from, to, the days Monday first.
    pub fn quiet_hours(&self) -> (bool, String, String, [bool; 7]) {
        let hours = &self.current.quiet_hours;
        let mut days = [false; 7];
        for day in &hours.days {
            days[(usize::from(*day) + 6) % 7] = true;
        }
        (hours.enabled, hours.from.clone(), hours.to.clone(), days)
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
    show(&settings, &data);
    let (enabled, from, to, days) = settings.quiet_hours();
    data.set_quiet_enabled(enabled);
    data.set_quiet_from(from.into());
    data.set_quiet_to(to.into());
    data.set_quiet_days(ModelRc::new(VecModel::from(days.to_vec())));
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
            show(&settings, &ui.global::<SettingsData>());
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
    data.on_toggle({
        let (settings, changed) = (settings.clone(), changed.clone());
        move |key, on| {
            settings.borrow_mut().toggle(&key, on);
            changed(&key);
        }
    });
    data.on_quiet({
        let (settings, changed, weak) = (settings.clone(), changed.clone(), ui.as_weak());
        move |on, from, to, days| {
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.global::<SettingsData>();
            let mut wanted = [false; 7];
            for (i, day) in days.iter().take(7).enumerate() {
                wanted[i] = day;
            }
            // Half-typed times wait silently; a full one the core refuses gets a word.
            let typed = |t: &str| t.trim().len() >= 5;
            let result = settings.borrow_mut().set_quiet_hours(on, &from, &to, wanted);
            data.set_quiet_enabled(on);
            let error = match result {
                Err(error) if typed(&from) && typed(&to) => error,
                _ => String::new(),
            };
            data.set_quiet_error(error.into());
            changed(QUIET_HOURS_KEY);
        }
    });
    data.on_add_entry({
        let (settings, changed, weak) = (settings.clone(), changed.clone(), ui.as_weak());
        move |list, text| {
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.global::<SettingsData>();
            let result = settings.borrow_mut().add_entry(&list, &text);
            let error = result.as_ref().err().cloned().unwrap_or_default();
            let taken = i32::from(result.is_ok());
            match list.as_str() {
                "linkDomains" => {
                    data.set_link_error(error.into());
                    data.set_link_added(data.get_link_added() + taken);
                }
                _ => {
                    data.set_trusted_error(error.into());
                    data.set_trusted_added(data.get_trusted_added() + taken);
                }
            }
            changed(&list);
        }
    });
    data.on_remove_entry(move |list, entry| {
        settings.borrow_mut().remove_entry(&list, &entry);
        changed(&list);
    });
}

/// Puts what the settings hold on the page (the quiet hours' fields only at the start, so typing
/// isn't overwritten).
fn show(settings: &Settings, data: &SettingsData<'_>) {
    data.set_form(settings.form());
    data.set_status(settings.status().into());
    let list =
        |name| ModelRc::new(VecModel::from(settings.entries(name).into_iter().map(Into::into).collect::<Vec<_>>()));
    data.set_trusted(list("trustedSenders"));
    data.set_link_domains(list("linkDomains"));
}

/// The registrable domain of what was typed (`https://mail.shop.example/x` → `shop.example`), as
/// the links check compares it.
fn link_domain(text: &str) -> Option<String> {
    let text = text.trim();
    let url = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let host = uwumail_core::links::target_host(&url)?;
    let domain = uwumail_core::links::domains::registrable_domain(&host);
    // A site has a name with a dot; "https" alone is a slip of the keyboard.
    domain.contains('.').then_some(domain)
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

    #[test]
    fn quiet_hours_go_monday_first_and_off_keeps_the_times() {
        let mut settings = Settings::load(None);
        let workdays = [true, true, true, true, true, false, false];
        assert!(settings.set_quiet_hours(true, "21:30", "06:45", workdays).is_ok());
        let hours = &settings.current().quiet_hours;
        assert!(hours.enabled);
        assert_eq!(hours.days, vec![1, 2, 3, 4, 5]);
        assert_eq!(settings.quiet_hours(), (true, "21:30".into(), "06:45".into(), workdays));
        assert_eq!(settings.pending().get(QUIET_HOURS_KEY).unwrap()["from"], json!("21:30"));
        // Off: the server forgets them, this device keeps the times.
        assert!(settings.set_quiet_hours(false, "21:30", "06:45", workdays).is_ok());
        assert_eq!(settings.pending().get(QUIET_HOURS_KEY), Some(&Value::Null));
        assert_eq!(settings.quiet_hours().1, "21:30");
        assert!(settings.set_quiet_hours(true, "25:00", "06:45", workdays).is_err());
        assert!(!settings.current().quiet_hours.enabled);
    }

    #[test]
    fn trusted_senders_and_link_domains_are_checked_by_the_core() {
        let mut settings = Settings::load(None);
        assert!(settings.add_entry("trustedSenders", " Leni@Example.com ").is_ok());
        assert!(settings.add_entry("trustedSenders", "@shop.example").is_ok());
        assert!(settings.add_entry("trustedSenders", "nobody").is_err());
        assert_eq!(settings.entries("trustedSenders"), vec!["@shop.example", "leni@example.com"]);
        assert_eq!(settings.pending().get("trustedSenders:leni@example.com"), Some(&json!(true)));

        assert!(settings.add_entry("linkDomains", "https://mail.shop.example.co.uk/x").is_ok());
        assert!(settings.add_entry("linkDomains", "not a site").is_err());
        assert!(settings.add_entry("linkDomains", "https").is_err());
        assert_eq!(settings.entries("linkDomains"), vec!["example.co.uk"]);

        assert!(settings.remove_entry("trustedSenders", "@shop.example"));
        assert_eq!(settings.entries("trustedSenders"), vec!["leni@example.com"]);
        assert_eq!(settings.pending().get("trustedSenders:@shop.example"), Some(&Value::Null));
    }
}
