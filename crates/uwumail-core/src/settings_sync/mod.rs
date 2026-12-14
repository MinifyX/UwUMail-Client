//! Settings that follow the account: how the app's settings map onto the server's settings
//! extension (`urn:uwumail:jmap:settings`, carried by [`crate::jmap_settings`]), which values the
//! server takes, and how its copy and this device's copy come together.
//!
//! Port of apps/desktop/src/lib/settingsSync.ts, which also lives in UwUMail-Webmail. Keep the
//! behaviour identical to it.
//!
//! The server keeps a flat map of keys to JSON values. Choices are one key each (`theme`); lists
//! are one key per entry (`trustedSenders:@shop.example`), so two devices adding to a list at the
//! same time never overwrite each other. Removing an entry sets its key to `null`.

pub mod queue;

use std::collections::{BTreeMap, HashSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Keys and their values, as the server holds them.
pub type SettingsValues = Map<String, Value>;
/// Keys to set; `null` removes one.
pub type SettingsPatch = Map<String, Value>;

/// Choices that are one key each, spelled like the setting.
pub const SYNCED_CHOICES: [&str; 10] = [
    "theme",
    "tone",
    "language",
    "conversations",
    "remoteImages",
    "mailAppearance",
    "darkImages",
    "senderPictures",
    "undoSendSeconds",
    "linkConfirm",
];

/// Choices whose key isn't spelled like the setting, e.g. a feature's own namespace: the setting,
/// and its key on the server.
pub const KEYED_CHOICES: [(&str, &str); 5] = [
    ("assistCurrency", "assist.currency"),
    ("assistRefineEvents", "assist.refineEvents"),
    ("detectEvents", "mail.detectEvents"),
    ("nyuAnimations", "nyu.animations"),
    ("attachmentReminder", "compose.attachmentReminder"),
];

/// Lists that are one key per entry.
pub const SYNCED_LISTS: [&str; 4] = ["trustedSenders", "senderAppearance", "linkDomains", "templates"];

/// Mailboxes hidden from the unified inbox, one key per address (`unified.hidden:<address>`).
pub const UNIFIED_HIDDEN: &str = "unified.hidden";
/// Folders in the unified view, one key per [`folder_ref_id`].
pub const UNIFIED_FOLDERS: &str = "unified.folders";
/// One key holding the mailbox addresses in order; without it, mailboxes keep their usual order.
pub const ACCOUNTS_ORDER: &str = "accounts.order";
/// Favourite folders, one key per [`folder_ref_id`].
pub const FAVORITE_FOLDERS: &str = "folders.favorite";
/// Hidden folders, one key per [`folder_ref_id`].
pub const HIDDEN_FOLDERS: &str = "folders.hidden";

/// How mailboxes and folders are arranged: the setting, and its key on the server. Mailboxes go
/// by their address, folders by a [`FolderRef`] under an id derived from it ([`folder_ref_id`]),
/// so every device arrives at the same keys.
pub const ARRANGEMENT: [(&str, &str); 5] = [
    ("unifiedHidden", UNIFIED_HIDDEN),
    ("unifiedFolders", UNIFIED_FOLDERS),
    ("accountsOrder", ACCOUNTS_ORDER),
    ("favoriteFolders", FAVORITE_FOLDERS),
    ("hiddenFolders", HIDDEN_FOLDERS),
];

/// The lists of folders, in the order of [`SyncedSettingsChanges`]' folder fields.
const FOLDER_LISTS: [&str; 3] = [UNIFIED_FOLDERS, FAVORITE_FOLDERS, HIDDEN_FOLDERS];

/// Notifications and snooze (one key per entry, like the lists): `notify.muted:<addr>`, the single
/// key `notify.quietHours` (only while on; removing it switches them off) and `snooze:<id>`.
pub const NOTIFY_MUTED_PREFIX: &str = "notify.muted:";
pub const QUIET_HOURS_KEY: &str = "notify.quietHours";
pub const SNOOZE_PREFIX: &str = "snooze:";
pub const NOTIFY_SNOOZE_FIELDS: [&str; 3] = ["notifyMuted", "quietHours", "snoozes"];

/// Everything that follows the account, by the setting's name. The rest stays on this device.
pub const SYNCED_FIELDS: [&str; 27] = [
    "theme",
    "tone",
    "language",
    "conversations",
    "remoteImages",
    "mailAppearance",
    "darkImages",
    "senderPictures",
    "undoSendSeconds",
    "linkConfirm",
    "assistCurrency",
    "assistRefineEvents",
    "detectEvents",
    "nyuAnimations",
    "attachmentReminder",
    "trustedSenders",
    "senderAppearance",
    "linkDomains",
    "templates",
    "unifiedHidden",
    "unifiedFolders",
    "accountsOrder",
    "favoriteFolders",
    "hiddenFolders",
    "notifyMuted",
    "quietHours",
    "snoozes",
];

pub const SIGNATURE_PREFIX: &str = "signature:";
pub const TEMPLATE_PREFIX: &str = "template:";
/// The largest value the server keeps (`maxValueSize`), measured as JSON.
pub const MAX_VALUE_BYTES: usize = 262_144;

/// Every choice by its key on the server: [`SYNCED_CHOICES`], then the keys of [`KEYED_CHOICES`].
const CHOICE_KEYS: [&str; 15] = [
    "theme",
    "tone",
    "language",
    "conversations",
    "remoteImages",
    "mailAppearance",
    "darkImages",
    "senderPictures",
    "undoSendSeconds",
    "linkConfirm",
    "assist.currency",
    "assist.refineEvents",
    "mail.detectEvents",
    "nyu.animations",
    "compose.attachmentReminder",
];

/// Seconds the app waits before a mail really goes (state/settings.ts `UNDO_SEND_CHOICES`).
const UNDO_SEND_CHOICES: [u32; 5] = [0, 5, 10, 20, 30];
/// The money AI costs are shown in (state/settings.ts `CURRENCY_CHOICES`).
const CURRENCY_CHOICES: [&str; 2] = ["EUR", "USD"];
/// How much Nyu moves (state/settings.ts `NYU_ANIMATIONS`).
const NYU_ANIMATIONS: [&str; 3] = ["on", "reduced", "off"];

/// A folder as every device knows it: its mailbox's address (lower case) and its path, levels
/// joined by "/".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderRef {
    pub account: String,
    pub folder: String,
}

/// A text snippet the composer inserts. Follows the account as `template:<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailTemplate {
    pub name: String,
    /// Put in when the mail has no subject yet; may be empty.
    pub subject: String,
    pub html: String,
}

/// When notifications keep quiet: "HH:MM" to "HH:MM" on `days` (0 = Sunday). Follows the account
/// as `notify.quietHours` while enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietHours {
    pub enabled: bool,
    pub from: String,
    pub to: String,
    pub days: Vec<u8>,
}

/// A snoozed mail, as `snooze:<id>` keeps it on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnoozeEntry {
    /// The mailbox, by its lower-case address.
    pub account: String,
    /// The Message-ID header without angle brackets.
    pub message_id: String,
    /// Where it came from: the IMAP path, or the JMAP mailbox names joined by "/".
    pub folder: String,
    /// When it comes back, RFC 3339 in UTC (`2026-10-21T07:00:00Z`).
    pub until: String,
}

/// The settings that follow the account ([`SYNCED_FIELDS`]), as the app keeps them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSettings {
    pub theme: String,
    pub tone: String,
    pub language: String,
    pub conversations: bool,
    pub remote_images: String,
    pub mail_appearance: String,
    pub dark_images: bool,
    pub sender_pictures: bool,
    pub undo_send_seconds: u32,
    pub link_confirm: bool,
    pub assist_currency: String,
    pub assist_refine_events: bool,
    pub detect_events: bool,
    pub nyu_animations: String,
    pub attachment_reminder: bool,
    pub trusted_senders: Vec<String>,
    /// `"light"` or `"dark"` by sender address.
    pub sender_appearance: BTreeMap<String, String>,
    pub link_domains: Vec<String>,
    pub templates: BTreeMap<String, MailTemplate>,
    pub unified_hidden: Vec<String>,
    pub unified_folders: Vec<FolderRef>,
    pub accounts_order: Vec<String>,
    pub favorite_folders: Vec<FolderRef>,
    pub hidden_folders: Vec<FolderRef>,
    pub notify_muted: Vec<String>,
    pub quiet_hours: QuietHours,
    pub snoozes: BTreeMap<String, SnoozeEntry>,
}

impl Default for SyncedSettings {
    /// The synced fields of state/settings.ts `DEFAULT_SETTINGS`.
    fn default() -> Self {
        SyncedSettings {
            theme: "system".into(),
            tone: "playful".into(),
            language: "system".into(),
            conversations: true,
            remote_images: "ask".into(),
            mail_appearance: "auto".into(),
            dark_images: true,
            sender_pictures: true,
            undo_send_seconds: 10,
            link_confirm: true,
            assist_currency: "EUR".into(),
            assist_refine_events: false,
            detect_events: true,
            nyu_animations: "on".into(),
            attachment_reminder: true,
            trusted_senders: Vec::new(),
            sender_appearance: BTreeMap::new(),
            link_domains: Vec::new(),
            templates: BTreeMap::new(),
            unified_hidden: Vec::new(),
            unified_folders: Vec::new(),
            accounts_order: Vec::new(),
            favorite_folders: Vec::new(),
            hidden_folders: Vec::new(),
            notify_muted: Vec::new(),
            quiet_hours: QuietHours {
                enabled: false,
                from: "22:00".into(),
                to: "07:00".into(),
                days: vec![0, 1, 2, 3, 4, 5, 6],
            },
            snoozes: BTreeMap::new(),
        }
    }
}

/// The fields of [`SyncedSettings`] that changed; `None` for the ones that didn't.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSettingsChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversations: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_images: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mail_appearance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_pictures: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_send_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_confirm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assist_currency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assist_refine_events: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detect_events: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nyu_animations: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_reminder: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_senders: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_appearance: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_domains: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub templates: Option<BTreeMap<String, MailTemplate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unified_hidden: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unified_folders: Option<Vec<FolderRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite_folders: Option<Vec<FolderRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_folders: Option<Vec<FolderRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notify_muted: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_hours: Option<QuietHours>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozes: Option<BTreeMap<String, SnoozeEntry>>,
}

impl SyncedSettings {
    /// These settings with `changes` laid over them, like `{ ...settings, ...changes }`.
    pub fn with_changes(&self, changes: &SyncedSettingsChanges) -> SyncedSettings {
        let mut merged = serde_json::to_value(self).expect("settings serialize");
        if let (Value::Object(target), Ok(Value::Object(changed))) = (&mut merged, serde_json::to_value(changes)) {
            target.extend(changed);
        }
        serde_json::from_value(merged).unwrap_or_else(|_| self.clone())
    }

    /// The value of a choice, by its key on the server ([`CHOICE_KEYS`]).
    fn choice(&self, key: &str) -> Option<Value> {
        Some(match key {
            "theme" => json!(self.theme),
            "tone" => json!(self.tone),
            "language" => json!(self.language),
            "conversations" => json!(self.conversations),
            "remoteImages" => json!(self.remote_images),
            "mailAppearance" => json!(self.mail_appearance),
            "darkImages" => json!(self.dark_images),
            "senderPictures" => json!(self.sender_pictures),
            "undoSendSeconds" => json!(self.undo_send_seconds),
            "linkConfirm" => json!(self.link_confirm),
            "assist.currency" => json!(self.assist_currency),
            "assist.refineEvents" => json!(self.assist_refine_events),
            "mail.detectEvents" => json!(self.detect_events),
            "nyu.animations" => json!(self.nyu_animations),
            "compose.attachmentReminder" => json!(self.attachment_reminder),
            _ => return None,
        })
    }

    fn folders(&self, list: &str) -> &[FolderRef] {
        match list {
            UNIFIED_FOLDERS => &self.unified_folders,
            FAVORITE_FOLDERS => &self.favorite_folders,
            _ => &self.hidden_folders,
        }
    }
}

impl SyncedSettingsChanges {
    /// Notes a choice (already checked by [`is_syncable`]) by its key on the server.
    fn set_choice(&mut self, key: &str, value: &Value) {
        let text = || value.as_str().unwrap_or_default().to_string();
        let flag = || value.as_bool().unwrap_or_default();
        match key {
            "theme" => self.theme = Some(text()),
            "tone" => self.tone = Some(text()),
            "language" => self.language = Some(text()),
            "conversations" => self.conversations = Some(flag()),
            "remoteImages" => self.remote_images = Some(text()),
            "mailAppearance" => self.mail_appearance = Some(text()),
            "darkImages" => self.dark_images = Some(flag()),
            "senderPictures" => self.sender_pictures = Some(flag()),
            // One of `UNDO_SEND_CHOICES`, so the cast is exact.
            "undoSendSeconds" => self.undo_send_seconds = value.as_f64().map(|seconds| seconds as u32),
            "linkConfirm" => self.link_confirm = Some(flag()),
            "assist.currency" => self.assist_currency = Some(text()),
            "assist.refineEvents" => self.assist_refine_events = Some(flag()),
            "mail.detectEvents" => self.detect_events = Some(flag()),
            "nyu.animations" => self.nyu_animations = Some(text()),
            "compose.attachmentReminder" => self.attachment_reminder = Some(flag()),
            _ => {}
        }
    }

    fn set_folders(&mut self, list: &str, refs: Vec<FolderRef>) {
        match list {
            UNIFIED_FOLDERS => self.unified_folders = Some(refs),
            FAVORITE_FOLDERS => self.favorite_folders = Some(refs),
            _ => self.hidden_folders = Some(refs),
        }
    }
}

/// Whether a choice takes this value; `None` for a key that is no choice.
fn choice_accepts(key: &str, value: &Value) -> Option<bool> {
    let one_of = |allowed: &[&str]| value.as_str().is_some_and(|text| allowed.contains(&text));
    Some(match key {
        "theme" => one_of(&["system", "light", "dark"]),
        "tone" => one_of(&["playful", "neutral"]),
        "language" => one_of(&["system", "de", "en"]),
        "remoteImages" => one_of(&["ask", "always"]),
        "mailAppearance" => one_of(&["auto", "light", "dark"]),
        "undoSendSeconds" => {
            value.as_f64().is_some_and(|seconds| UNDO_SEND_CHOICES.iter().any(|&choice| f64::from(choice) == seconds))
        }
        "assist.currency" => one_of(&CURRENCY_CHOICES),
        "nyu.animations" => one_of(&NYU_ANIMATIONS),
        "conversations"
        | "darkImages"
        | "senderPictures"
        | "linkConfirm"
        | "assist.refineEvents"
        | "mail.detectEvents"
        | "compose.attachmentReminder" => value.is_boolean(),
        _ => return None,
    })
}

const ENTRY_MAX: usize = 254;
const HOST_MAX: usize = 253;
const FOLDER_MAX: usize = 1024;
const ORDER_MAX: usize = 200;

/// A lower-case ASCII host name (IDNs in punycode), as links point at it.
fn is_ascii_host(host: &str) -> bool {
    let is_label = |label: &str| {
        let alnum = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let bytes = label.as_bytes();
        match (bytes.first(), bytes.last()) {
            (Some(&first), Some(&last)) => {
                bytes.len() <= 63
                    && alnum(first)
                    && alnum(last)
                    && bytes.iter().all(|&byte| alnum(byte) || byte == b'-')
            }
            _ => false,
        }
    };
    !host.is_empty() && host.len() <= HOST_MAX && host.split('.').all(is_label)
}

/// Whether a character is its own lower case.
fn is_lower(c: char) -> bool {
    c.to_lowercase().eq(std::iter::once(c))
}

/// The domain of a mail address: two labels at least, lower case; letters of any script.
///
/// "Letters" are what `char::is_alphanumeric` takes, as on the server; the TypeScript's
/// `[\p{L}\p{N}]` differs from it only in a few combining marks.
fn is_mail_domain(domain: &str) -> bool {
    domain.chars().count() <= HOST_MAX
        && domain.contains('.')
        && domain.split('.').all(|label| {
            let count = label.chars().count();
            count > 0
                && count <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| {
                    c == '-' || c.is_ascii_lowercase() || c.is_ascii_digit() || (c.is_alphanumeric() && is_lower(c))
                })
        })
}

/// Control characters (U+0000 to U+001F and U+007F to U+009F).
fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// A lower-case mail address `local@domain.tld`, the way the server checks it.
pub fn is_syncable_address(entry: &str) -> bool {
    let Some(at) = entry.find('@') else { return false };
    if at == 0 || entry.chars().count() > ENTRY_MAX {
        return false;
    }
    let local = &entry[..at];
    local.chars().count() <= 64
        && !local.chars().any(char::is_whitespace)
        && !has_control(local)
        && local == local.to_lowercase()
        && is_mail_domain(&entry[at + 1..])
}

/// A JSON object whose keys are all among `known`.
fn object_of<'a>(value: &'a Value, known: &[&str]) -> Option<&'a Map<String, Value>> {
    value.as_object().filter(|entry| entry.keys().all(|key| known.contains(&key.as_str())))
}

fn text_of<'a>(entry: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

fn is_signature_value(value: &Value) -> bool {
    let Some(entry) = object_of(value, &["email", "name", "html", "forNew", "forReplies"]) else {
        return false;
    };
    text_of(entry, "email").is_some_and(|email| email.is_empty() || is_syncable_address(&email.to_lowercase()))
        && text_of(entry, "name").is_some_and(|name| name.chars().count() <= 100 && !has_control(name))
        && text_of(entry, "html").is_some()
        && entry.get("forNew").is_some_and(Value::is_boolean)
        && entry.get("forReplies").is_some_and(Value::is_boolean)
}

/// A folder path: not empty, at most 1024 characters, no controls.
fn is_folder_path(folder: &str) -> bool {
    !folder.is_empty() && folder.chars().count() <= FOLDER_MAX && !has_control(folder)
}

/// `{account, folder}`: a mailbox's address and a folder path in it ("/" between levels).
pub fn is_folder_ref(value: &Value) -> bool {
    let Some(entry) = value.as_object() else { return false };
    entry.len() == 2
        && text_of(entry, "account").is_some_and(is_syncable_address)
        && text_of(entry, "folder").is_some_and(is_folder_path)
}

/// Mailbox addresses in order: lower case, each once, at most 200.
fn is_account_order(value: &Value) -> bool {
    let Some(list) = value.as_array() else { return false };
    let mut seen = HashSet::new();
    list.len() <= ORDER_MAX
        && list
            .iter()
            .all(|entry| entry.as_str().is_some_and(|address| seen.insert(address) && is_syncable_address(address)))
}

/// The id of a folder's keys: the same on every device (16 hex digits of SHA-256 of address,
/// newline, path).
pub fn folder_ref_id(folder: &FolderRef) -> String {
    let digest = Sha256::digest(format!("{}\n{}", folder.account, folder.folder).as_bytes());
    digest.iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// A template: `{name: 1–100 characters, subject: 0–998, html}`, nothing else.
fn is_template_value(value: &Value) -> bool {
    let Some(entry) = object_of(value, &["name", "subject", "html"]) else { return false };
    text_of(entry, "name").is_some_and(|name| {
        let count = name.chars().count();
        (1..=100).contains(&count) && !has_control(name)
    }) && text_of(entry, "subject").is_some_and(|subject| subject.chars().count() <= 998 && !has_control(subject))
        && text_of(entry, "html").is_some()
}

/// "HH:MM", 00:00 to 23:59.
fn is_clock_time(value: Option<&Value>) -> bool {
    let Some(bytes) = value.and_then(Value::as_str).map(str::as_bytes) else { return false };
    let digit = |index: usize, max: u8| bytes[index].is_ascii_digit() && bytes[index] <= max;
    bytes.len() == 5
        && bytes[2] == b':'
        && digit(0, b'2')
        && digit(1, if bytes[0] == b'2' { b'3' } else { b'9' })
        && digit(3, b'5')
        && digit(4, b'9')
}

/// Quiet hours as `notify.quietHours` holds them: days 0–6 (0 = Sunday), each once.
pub fn is_quiet_hours(value: &Value) -> bool {
    let Some(entry) = object_of(value, &["enabled", "from", "to", "days"]) else { return false };
    let days_ok = entry.get("days").and_then(Value::as_array).is_some_and(|days| {
        let mut seen = Vec::new();
        days.len() <= 7
            && days.iter().all(|day| {
                day.as_f64().is_some_and(|day| {
                    let fresh = !seen.contains(&day);
                    seen.push(day);
                    day.fract() == 0.0 && (0.0..=6.0).contains(&day) && fresh
                })
            })
    });
    entry.get("enabled").is_some_and(Value::is_boolean)
        && is_clock_time(entry.get("from"))
        && is_clock_time(entry.get("to"))
        && days_ok
}

/// A Message-ID without angle brackets: 1–998 characters, no controls, spaces or brackets.
pub fn is_message_id_value(value: &Value) -> bool {
    value.as_str().is_some_and(|id| {
        !id.is_empty()
            && id.chars().count() <= 998
            && !id.contains(['<', '>'])
            && !id.chars().any(char::is_whitespace)
            && !has_control(id)
    })
}

/// RFC 3339 in UTC, `2026-10-21T07:00:00Z` (fractions of a second allowed), a real day and time
/// as the server's check sees it: no 30 February or 24:00, a leap second 60 is fine.
pub fn is_utc_time(value: &Value) -> bool {
    let Some(bytes) = value.as_str().map(str::as_bytes) else { return false };
    if bytes.len() < 20 || bytes.last() != Some(&b'Z') {
        return false;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        bytes[range].iter().try_fold(0, |sum, &byte| byte.is_ascii_digit().then(|| sum * 10 + u32::from(byte - b'0')))
    };
    let layout = bytes[4] == b'-' && bytes[7] == b'-' && bytes[10] == b'T' && bytes[13] == b':' && bytes[16] == b':';
    // Nothing, or a dot and 1–9 digits, between the seconds and the `Z`.
    let fraction = &bytes[19..bytes.len() - 1];
    let fraction_ok = fraction.is_empty()
        || (fraction[0] == b'.' && (2..=10).contains(&fraction.len()) && fraction[1..].iter().all(u8::is_ascii_digit));
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) =
        (number(0..4), number(5..7), number(8..10), number(11..13), number(14..16), number(17..19))
    else {
        return false;
    };
    let days_in_month = match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    layout
        && fraction_ok
        && (1..=12).contains(&month)
        && day >= 1
        && day <= days_in_month
        && hour < 24
        && minute < 60
        && second <= 60
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

/// A snooze as `snooze:<id>` holds it.
pub fn is_snooze_value(value: &Value) -> bool {
    let Some(entry) = object_of(value, &["account", "messageId", "folder", "until"]) else { return false };
    text_of(entry, "account").is_some_and(is_syncable_address)
        && entry.get("messageId").is_some_and(is_message_id_value)
        && text_of(entry, "folder").is_some_and(is_folder_path)
        && entry.get("until").is_some_and(is_utc_time)
}

/// Bytes a value takes on the server, as UTF-8 JSON.
pub fn value_bytes(value: &Value) -> usize {
    serde_json::to_vec(value).map_or(0, |json| json.len())
}

/// The id a template, snooze, signature or folder entry goes by. The page keeps entries as keys
/// of plain objects, so `__proto__` is never one.
fn is_entry_id(entry: &str) -> bool {
    (1..=64).contains(&entry.len())
        && entry.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        && entry != "__proto__"
}

/// Whether the server takes this key with this value. Everything it would refuse stays on this
/// device: one refused key fails the whole write, so it must never be sent.
pub fn is_syncable(key: &str, value: &Value) -> bool {
    if value.is_null() || value_bytes(value) > MAX_VALUE_BYTES {
        return false;
    }
    if let Some(accepted) = choice_accepts(key, value) {
        return accepted;
    }
    if key == ACCOUNTS_ORDER {
        return is_account_order(value);
    }
    if key == QUIET_HOURS_KEY {
        return is_quiet_hours(value);
    }
    let Some((list, entry)) = key.split_once(':') else { return false };
    let is_true = value.as_bool() == Some(true);
    match list {
        "trustedSenders" => {
            is_true
                && match entry.strip_prefix('@') {
                    Some(domain) => is_mail_domain(domain),
                    None => is_syncable_address(entry),
                }
        }
        "senderAppearance" => matches!(value.as_str(), Some("light" | "dark")) && is_syncable_address(entry),
        "linkDomains" => is_true && is_ascii_host(entry),
        "signature" => is_entry_id(entry) && is_signature_value(value),
        UNIFIED_HIDDEN => is_true && is_syncable_address(entry),
        UNIFIED_FOLDERS | FAVORITE_FOLDERS | HIDDEN_FOLDERS => is_entry_id(entry) && is_folder_ref(value),
        "template" => is_entry_id(entry) && is_template_value(value),
        "notify.muted" => is_true && is_syncable_address(entry),
        "snooze" => is_entry_id(entry) && is_snooze_value(value),
        _ => false,
    }
}

/// Choices are one key each; the server may miss them, but they are never removed.
pub fn is_choice_key(key: &str) -> bool {
    CHOICE_KEYS.contains(&key)
}

pub fn is_signature_key(key: &str) -> bool {
    key.starts_with(SIGNATURE_PREFIX)
}

/// Only what the server would take; anything else (another version's keys, broken values) is
/// left out.
pub fn syncable_values(values: &SettingsValues) -> SettingsValues {
    values
        .iter()
        .filter(|(key, value)| is_syncable(key, value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn to_json(value: &impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// The synced settings as keys. Entries the server wouldn't take stay out: they are this
/// device's.
pub fn settings_to_values(settings: &SyncedSettings) -> SettingsValues {
    let mut values = SettingsValues::new();
    for key in CHOICE_KEYS {
        if let Some(value) = settings.choice(key) {
            values.insert(key.to_string(), value);
        }
    }
    for entry in &settings.trusted_senders {
        values.insert(format!("trustedSenders:{entry}"), Value::Bool(true));
    }
    for (address, look) in &settings.sender_appearance {
        values.insert(format!("senderAppearance:{address}"), json!(look));
    }
    for domain in &settings.link_domains {
        values.insert(format!("linkDomains:{domain}"), Value::Bool(true));
    }
    for address in &settings.unified_hidden {
        values.insert(format!("{UNIFIED_HIDDEN}:{address}"), Value::Bool(true));
    }
    for list in FOLDER_LISTS {
        for folder in settings.folders(list) {
            values.insert(format!("{list}:{}", folder_ref_id(folder)), to_json(folder));
        }
    }
    if !settings.accounts_order.is_empty() {
        values.insert(ACCOUNTS_ORDER.to_string(), json!(settings.accounts_order));
    }
    for (id, template) in &settings.templates {
        values.insert(format!("{TEMPLATE_PREFIX}{id}"), to_json(template));
    }
    for address in &settings.notify_muted {
        values.insert(format!("{NOTIFY_MUTED_PREFIX}{address}"), Value::Bool(true));
    }
    if settings.quiet_hours.enabled {
        values.insert(QUIET_HOURS_KEY.to_string(), to_json(&settings.quiet_hours));
    }
    for (id, snooze) in &settings.snoozes {
        values.insert(format!("{SNOOZE_PREFIX}{id}"), to_json(snooze));
    }
    syncable_values(&values)
}

/// A list that keeps each entry once, in the order they came.
fn ordered_set(list: &[String]) -> Vec<String> {
    let mut set = Vec::with_capacity(list.len());
    for entry in list {
        set_entry(&mut set, entry, true);
    }
    set
}

fn set_entry(set: &mut Vec<String>, entry: &str, present: bool) {
    if !present {
        set.retain(|each| each != entry);
    } else if !set.iter().any(|each| each == entry) {
        set.push(entry.to_string());
    }
}

fn from_json<T: DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// Quiet hours from a value [`is_quiet_hours`] took (days may come as `5.0`).
fn quiet_hours_from(value: &Value) -> Option<QuietHours> {
    let days =
        value.get("days")?.as_array()?.iter().map(|day| day.as_f64().map(|day| day as u8)).collect::<Option<_>>()?;
    Some(QuietHours {
        enabled: value.get("enabled")?.as_bool()?,
        from: value.get("from")?.as_str()?.to_string(),
        to: value.get("to")?.as_str()?.to_string(),
        days,
    })
}

/// The settings with `patch` applied, as the fields that changed. Signature keys and anything
/// the server wouldn't take are skipped; entries that never travel stay as they are.
pub fn apply_to_settings(settings: &SyncedSettings, patch: &SettingsPatch) -> SyncedSettingsChanges {
    let mut changed = SyncedSettingsChanges::default();
    let mut trusted: Option<Vec<String>> = None;
    let mut domains: Option<Vec<String>> = None;
    let mut looks: Option<BTreeMap<String, String>> = None;
    let mut hidden: Option<Vec<String>> = None;
    let mut folders: [Option<Vec<(String, FolderRef)>>; 3] = Default::default();
    let mut templates: Option<BTreeMap<String, MailTemplate>> = None;
    let mut muted: Option<Vec<String>> = None;
    let mut snoozes: Option<BTreeMap<String, SnoozeEntry>> = None;
    for (key, value) in patch {
        let removed = value.is_null();
        if !removed && !is_syncable(key, value) {
            continue;
        }
        if key == ACCOUNTS_ORDER {
            changed.accounts_order = Some(if removed { Vec::new() } else { from_json(value).unwrap_or_default() });
            continue;
        }
        if key == QUIET_HOURS_KEY {
            // Removed means off; the times stay for switching them on again.
            let next = if removed {
                QuietHours { enabled: false, ..settings.quiet_hours.clone() }
            } else {
                let Some(next) = quiet_hours_from(value) else { continue };
                next
            };
            if next != settings.quiet_hours {
                changed.quiet_hours = Some(next);
            }
            continue;
        }
        if is_choice_key(key) {
            // A choice is never removed, only changed.
            if !removed && settings.choice(key).is_none_or(|current| !same_value(&current, value)) {
                changed.set_choice(key, value);
            }
            continue;
        }
        // Like the TypeScript's `slice`: without a colon, the list is the key but its last
        // character and the entry the whole key. Only a removal gets this far then.
        let (list, entry) = match key.split_once(':') {
            Some(parts) => parts,
            None => (key.char_indices().last().map_or("", |(last, _)| &key[..last]), key.as_str()),
        };
        match list {
            "trustedSenders" => {
                set_entry(trusted.get_or_insert_with(|| ordered_set(&settings.trusted_senders)), entry, !removed)
            }
            "linkDomains" => {
                set_entry(domains.get_or_insert_with(|| ordered_set(&settings.link_domains)), entry, !removed)
            }
            "senderAppearance" => {
                let looks = looks.get_or_insert_with(|| settings.sender_appearance.clone());
                match value.as_str() {
                    Some(look) if !removed => looks.insert(entry.to_string(), look.to_string()),
                    _ => looks.remove(entry),
                };
            }
            UNIFIED_HIDDEN => {
                set_entry(hidden.get_or_insert_with(|| ordered_set(&settings.unified_hidden)), entry, !removed)
            }
            "template" => {
                let templates = templates.get_or_insert_with(|| settings.templates.clone());
                if removed {
                    templates.remove(entry);
                } else if let Some(template) = from_json(value) {
                    templates.insert(entry.to_string(), template);
                }
            }
            "notify.muted" => {
                set_entry(muted.get_or_insert_with(|| ordered_set(&settings.notify_muted)), entry, !removed)
            }
            "snooze" => {
                let snoozes = snoozes.get_or_insert_with(|| settings.snoozes.clone());
                if removed {
                    snoozes.remove(entry);
                } else if let Some(snooze) = from_json(value) {
                    snoozes.insert(entry.to_string(), snooze);
                }
            }
            _ => {
                let Some(index) = FOLDER_LISTS.iter().position(|each| *each == list) else { continue };
                let refs = folders[index].get_or_insert_with(|| {
                    let mut refs: Vec<(String, FolderRef)> = Vec::new();
                    for folder in settings.folders(list) {
                        upsert(&mut refs, folder_ref_id(folder), folder.clone());
                    }
                    refs
                });
                if removed {
                    refs.retain(|(id, _)| id != entry);
                } else if let Some(folder) = from_json(value) {
                    upsert(refs, entry.to_string(), folder);
                }
            }
        }
    }
    changed.unified_hidden = hidden;
    for (list, refs) in FOLDER_LISTS.iter().zip(folders) {
        if let Some(refs) = refs {
            changed.set_folders(list, refs.into_iter().map(|(_, folder)| folder).collect());
        }
    }
    changed.notify_muted = muted;
    changed.snoozes = snoozes;
    changed.trusted_senders = trusted;
    changed.link_domains = domains;
    changed.sender_appearance = looks;
    changed.templates = templates;
    changed
}

/// Sets `id` to `folder`, in place if it is there, else at the end (like a JS `Map`).
fn upsert(refs: &mut Vec<(String, FolderRef)>, id: String, folder: FolderRef) {
    match refs.iter_mut().find(|(each, _)| *each == id) {
        Some(slot) => slot.1 = folder,
        None => refs.push((id, folder)),
    }
}

/// Same JSON value, key order aside. Numbers compare by value, as in JavaScript (`1 == 1.0`).
pub fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same_value(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same_value(value, other)))
        }
        _ => a == b,
    }
}

/// The patch that turns `before` into `after`.
pub fn diff_values(before: &SettingsValues, after: &SettingsValues) -> SettingsPatch {
    let mut patch = SettingsPatch::new();
    for (key, value) in after {
        if before.get(key).is_none_or(|old| !same_value(old, value)) {
            patch.insert(key.clone(), value.clone());
        }
    }
    for key in before.keys() {
        if !after.contains_key(key) {
            patch.insert(key.clone(), Value::Null);
        }
    }
    patch
}

pub fn apply_patch(values: &SettingsValues, patch: &SettingsPatch) -> SettingsValues {
    let mut next = values.clone();
    for (key, value) in patch {
        if value.is_null() {
            next.remove(key);
        } else {
            next.insert(key.clone(), value.clone());
        }
    }
    next
}

/// What [`merge_with_server`] brings together.
#[derive(Debug, Clone, Copy)]
pub struct MergeInput<'a> {
    /// What the server holds, already passed through [`syncable_values`].
    pub server: &'a SettingsValues,
    /// What this device holds, as keys.
    pub local: &'a SettingsValues,
    /// Changes made here that haven't reached the server yet.
    pub pending: &'a SettingsPatch,
    /// The first merge with this account: lists become the union of both sides. Later, an entry
    /// this device has and the server doesn't was removed on another device.
    pub first_sync: bool,
    /// Keys neither side touches, e.g. one the server refused.
    pub keep: Option<&'a HashSet<String>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MergeResult {
    /// Changes for this device; `null` removes.
    pub apply: SettingsPatch,
    /// What still has to go to the server.
    pub pending: SettingsPatch,
}

/// Brings the server's copy and this device's together, key by key:
///
/// - a key changed here and not sent yet wins, and stays pending;
/// - otherwise the server's value wins;
/// - a choice the server doesn't have is sent there;
/// - a list entry the server doesn't have is sent there on the first merge (union), and removed
///   here later on (another device removed it).
pub fn merge_with_server(input: MergeInput<'_>) -> MergeResult {
    let MergeInput { server, local, pending, first_sync, keep } = input;
    let mut result = MergeResult::default();
    let mut seen = HashSet::new();
    let keys = server.keys().chain(local.keys()).chain(pending.keys()).filter(|key| seen.insert(key.as_str()));
    for key in keys {
        if keep.is_some_and(|keep| keep.contains(key)) {
            continue;
        }
        let there = server.get(key).unwrap_or(&Value::Null);
        if let Some(waiting) = pending.get(key) {
            if !same_value(waiting, there) {
                result.pending.insert(key.clone(), waiting.clone());
            }
            continue;
        }
        let here = local.get(key).unwrap_or(&Value::Null);
        if !there.is_null() {
            if !same_value(here, there) {
                result.apply.insert(key.clone(), there.clone());
            }
        } else if !here.is_null() {
            if is_choice_key(key) || first_sync {
                result.pending.insert(key.clone(), here.clone());
            } else {
                result.apply.insert(key.clone(), Value::Null);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests;
