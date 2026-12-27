//! Local SQLite cache. The IMAP server stays the source of truth; everything
//! here can be deleted and rebuilt by syncing again.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter, types::Value};

use crate::error::{Error, Result};
use crate::mime::{ParsedMessage, iso8601};
use crate::model::*;
use crate::search_query::SearchQuery;

mod assist;
mod groups;
mod invites;
mod reports;
mod send_later;
mod shared;
mod shipments;
pub use assist::{
    CalibrationRecord, LabelExample, LabelHeaders, LabelLogRecord, LabelShot, ProviderRecord, UsageRecord,
};
pub use reports::ReportRow;
pub use send_later::{HELD_FAILED, HELD_UNSURE, LaterSend, TakenSend};
pub use shared::{AccountLink, shared_by_sign_in};

const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    color TEXT NOT NULL,
    auth TEXT NOT NULL,
    username TEXT NOT NULL,
    imap_host TEXT NOT NULL,
    imap_port INTEGER NOT NULL,
    imap_security TEXT NOT NULL,
    smtp_host TEXT NOT NULL,
    smtp_port INTEGER NOT NULL,
    smtp_security TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE folders (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    name TEXT NOT NULL,
    role TEXT,
    uid_validity INTEGER,
    uid_next INTEGER,
    UNIQUE (account_id, path)
);

CREATE TABLE messages (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    message_id TEXT,
    in_reply_to TEXT,
    refs TEXT NOT NULL DEFAULT '',
    thread_id TEXT NOT NULL,
    subject TEXT NOT NULL DEFAULT '',
    from_json TEXT NOT NULL,
    to_json TEXT NOT NULL,
    cc_json TEXT NOT NULL,
    reply_to_json TEXT NOT NULL,
    date INTEGER NOT NULL,
    seen INTEGER NOT NULL DEFAULT 0,
    flagged INTEGER NOT NULL DEFAULT 0,
    answered INTEGER NOT NULL DEFAULT 0,
    draft INTEGER NOT NULL DEFAULT 0,
    snippet TEXT NOT NULL DEFAULT '',
    size INTEGER NOT NULL DEFAULT 0,
    has_body INTEGER NOT NULL DEFAULT 0,
    body_html TEXT,
    body_text TEXT,
    has_remote INTEGER NOT NULL DEFAULT 0,
    attachments_json TEXT NOT NULL DEFAULT '[]',
    UNIQUE (folder_id, uid)
);
CREATE INDEX messages_by_thread ON messages (thread_id, date);
CREATE INDEX messages_by_folder ON messages (folder_id, date DESC);
CREATE INDEX messages_by_message_id ON messages (account_id, message_id);
CREATE INDEX messages_by_parent ON messages (account_id, in_reply_to);

CREATE VIRTUAL TABLE messages_fts USING fts5 (
    subject, sender, recipients, body,
    content = '', contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE contacts (
    email TEXT PRIMARY KEY COLLATE NOCASE,
    name TEXT,
    times INTEGER NOT NULL DEFAULT 0,
    last_used INTEGER NOT NULL
);

CREATE TABLE addon_storage (
    addon_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (addon_id, key)
);
"#,
    r#"
-- Folder hierarchy: the server's delimiter, and containers that hold folders but no mail.
ALTER TABLE folders ADD COLUMN delimiter TEXT;
ALTER TABLE folders ADD COLUMN selectable INTEGER NOT NULL DEFAULT 1;
"#,
    r#"
-- JMAP: accounts pick a protocol, mailboxes point at their parent by id,
-- emails keep their server id and blob, and sync resumes from saved states.
ALTER TABLE accounts ADD COLUMN protocol TEXT NOT NULL DEFAULT 'imap';
ALTER TABLE accounts ADD COLUMN jmap_url TEXT;
ALTER TABLE folders ADD COLUMN parent_ref TEXT;
ALTER TABLE messages ADD COLUMN remote_id TEXT;
ALTER TABLE messages ADD COLUMN blob_id TEXT;
CREATE INDEX messages_by_remote_id ON messages (account_id, remote_id);
CREATE TABLE sync_state (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    state TEXT NOT NULL,
    PRIMARY KEY (account_id, kind)
);
"#,
    r#"
-- Mail waiting for its "undo send" time. It survives a restart and goes out then.
CREATE TABLE outbox (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    message_json TEXT NOT NULL,
    send_at INTEGER NOT NULL
);
"#,
    r#"
-- More addresses to send from: aliases from the server (server_id set) or added by hand.
CREATE TABLE identities (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    email TEXT NOT NULL COLLATE NOCASE,
    name TEXT NOT NULL DEFAULT '',
    server_id TEXT,
    UNIQUE (account_id, email)
);
"#,
    r#"
-- Signatures per sender address; kept on this device.
CREATE TABLE signatures (
    id TEXT PRIMARY KEY,
    email TEXT NOT NULL COLLATE NOCASE,
    name TEXT NOT NULL,
    html TEXT NOT NULL,
    for_new INTEGER NOT NULL DEFAULT 0,
    for_replies INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
"#,
    r#"
-- Addresses and @domains whose new mail goes straight to the trash.
CREATE TABLE blocked_senders (
    entry TEXT PRIMARY KEY COLLATE NOCASE,
    created_at INTEGER NOT NULL
);
"#,
    r#"
-- How newsletters say to unsubscribe, as JSON.
ALTER TABLE messages ADD COLUMN unsubscribe_json TEXT;
"#,
    r#"
-- Blind copies: only known for mail this account sent itself.
ALTER TABLE messages ADD COLUMN bcc_json TEXT NOT NULL DEFAULT '[]';
"#,
    r#"
-- Calendars over CalDAV: an address typed in by hand, and what CalDAV itself can't keep
-- (hidden calendars, the default one). Events themselves stay on the server.
ALTER TABLE accounts ADD COLUMN caldav_url TEXT;
CREATE TABLE calendar_prefs (
    calendar_id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    hidden INTEGER NOT NULL DEFAULT 0,
    is_default INTEGER NOT NULL DEFAULT 0
);
"#,
    r#"
-- Address books over CardDAV: an address typed in by hand, and the default address book, which
-- CardDAV itself doesn't keep. Contacts themselves stay on the server.
ALTER TABLE accounts ADD COLUMN carddav_url TEXT;
CREATE TABLE address_book_prefs (
    book_id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    is_default INTEGER NOT NULL DEFAULT 0
);
"#,
    r#"
-- When the search for a CalDAV or CardDAV server last found none (unix seconds), so a mailbox
-- without one doesn't offer the calendar or the contacts again after every start.
ALTER TABLE accounts ADD COLUMN caldav_none_at INTEGER;
ALTER TABLE accounts ADD COLUMN carddav_none_at INTEGER;
"#,
    r#"
-- Birthdays: the colour this device gives a calendar it keeps the settings of (the birthdays
-- calendar the app makes from a CardDAV mailbox's contacts).
ALTER TABLE calendar_prefs ADD COLUMN color TEXT;
"#,
    assist::MIGRATION,
    assist::PRICE_MIGRATION,
    assist::COST_MIGRATION,
    assist::LABELS_MIGRATION,
    assist::FROM_TRUSTED_MIGRATION,
    shared::MIGRATION,
    assist::BASE_LABELS_MIGRATION,
    assist::PREVIOUS_DESCRIPTION_MIGRATION,
    send_later::MIGRATION,
    invites::MIGRATION,
    send_later::HOLD_MIGRATION,
    r#"
-- The addon system was dropped before it was finished: its storage table goes too.
DROP TABLE IF EXISTS addon_storage;
"#,
    shared::JMAP_MIGRATION,
    r#"
-- A mailbox's name is its own now (setup asks, the settings rename it). Before, it was always the
-- address's domain, which said little: those mailboxes are called by their address.
UPDATE accounts SET name = email
WHERE lower(name) = lower(substr(email, instr(email, '@') + 1));
"#,
    shipments::MIGRATION,
    reports::MIGRATION,
    groups::MIGRATION,
    r#"
-- The picture address of a mail from a sending service, decided when the mail is stored (DKIM of
-- the brand's domain, no phishing finding). Mail from before keeps the sender's own picture.
ALTER TABLE messages ADD COLUMN brand_address TEXT;
"#,
    r#"
-- The account's UwUMail server wrote the mail itself (`uwuSystemNotice`): the UwUMail icon as its
-- sender's picture. Set only from the server's word when the mail is stored, never from the mail.
ALTER TABLE messages ADD COLUMN system_notice INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- IMAP: every uid up to this one is stored or was left out on purpose. Moves on only once a sync got
-- all new mail, so an interrupted one is caught up. The stored uids can't say this: the newest come first.
ALTER TABLE folders ADD COLUMN synced_uid INTEGER;
UPDATE folders SET synced_uid = COALESCE(
    uid_next - 1, (SELECT MAX(uid) FROM messages WHERE folder_id = folders.id AND uid > 0), 0)
WHERE uid_validity IS NOT NULL;
-- The mails a mail answers (In-Reply-To and References), to find replies that came before their parent.
CREATE TABLE message_refs (
    account_id TEXT NOT NULL,
    reference TEXT NOT NULL,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    PRIMARY KEY (account_id, reference, message_id)
) WITHOUT ROWID;
WITH RECURSIVE split (account_id, message_id, reference, rest) AS (
    SELECT account_id, id, '', refs || ' ' || COALESCE(in_reply_to, '') || ' ' FROM messages
    UNION ALL
    SELECT account_id, message_id, substr(rest, 1, instr(rest, ' ') - 1), substr(rest, instr(rest, ' ') + 1)
    FROM split WHERE rest <> ''
)
INSERT OR IGNORE INTO message_refs SELECT account_id, reference, message_id FROM split WHERE reference <> '';
CREATE INDEX message_refs_message ON message_refs(message_id);
"#,
];

/// What this device remembers about one calendar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CalendarPrefs {
    pub hidden: bool,
    pub is_default: bool,
}

/// Prefix of the conversation ids the trash lists: those conversations hold only
/// their trashed messages, while everywhere else they leave them out.
const TRASHED_THREAD: &str = "trash:";
/// At most this many extra folders join the unified inbox (each is a query parameter).
const MAX_INCLUDED_FOLDERS: usize = 200;

/// A stable positive stand-in for IMAP's uid, so JMAP emails fit the same table.
fn remote_uid(remote_id: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in remote_id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash >> 2) as i64 + 1
}

/// Everything about an account except its secret.
#[derive(Debug, Clone)]
pub struct AccountRecord {
    pub id: String,
    pub name: String,
    pub email: String,
    pub display_name: String,
    pub color: AccountColor,
    pub auth: AuthKind,
    pub username: String,
    pub imap: ServerSettings,
    pub smtp: ServerSettings,
    pub protocol: Protocol,
    /// The JMAP session URL, also kept for IMAP accounts so they can switch.
    pub jmap_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FolderRecord {
    pub id: String,
    pub account_id: String,
    pub path: String,
    pub role: Option<FolderRole>,
    pub uid_validity: Option<u32>,
    /// Every uid up to this one is synced; `None` before the first sync finished.
    pub synced_uid: Option<u32>,
    pub selectable: bool,
    pub delimiter: Option<String>,
}

/// A folder as the server lists it.
#[derive(Debug, Clone)]
pub struct FolderInfo<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub role: Option<FolderRole>,
    pub delimiter: Option<&'a str>,
    pub selectable: bool,
    /// The parent's path, for servers that name parents instead of nesting paths (JMAP).
    pub parent_ref: Option<&'a str>,
}

struct FolderRow {
    folder: Folder,
    delimiter: Option<String>,
    parent_ref: Option<String>,
}

/// Works out each folder's parent from its path.
///
/// System folders always stay at the top, even when a server files them under
/// INBOX. If every folder lives under `INBOX.` (Courier-style namespaces),
/// that prefix is treated as the namespace and not as a parent.
fn assign_parents(rows: &mut [FolderRow]) {
    let mut by_account: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        by_account.entry(row.folder.account_id.clone()).or_default().push(index);
    }
    for indexes in by_account.values() {
        let is_inbox = |path: &str| path.eq_ignore_ascii_case("INBOX");
        let under_inbox = |row: &FolderRow| {
            row.delimiter.as_deref().is_some_and(|d| {
                let path = row.folder.path.as_str();
                path.get(..5).is_some_and(|head| head.eq_ignore_ascii_case("INBOX"))
                    && path.get(5..).is_some_and(|rest| rest.len() > d.len() && rest.starts_with(d))
            })
        };
        let others: Vec<usize> = indexes.iter().copied().filter(|&i| !is_inbox(&rows[i].folder.path)).collect();
        let inbox_is_namespace = !others.is_empty() && others.iter().all(|&i| under_inbox(&rows[i]));
        let paths: std::collections::HashMap<String, String> =
            indexes.iter().map(|&i| (rows[i].folder.path.clone(), rows[i].folder.id.clone())).collect();

        for &i in indexes {
            let row = &rows[i];
            let parent = if row.folder.role.is_some() {
                None
            } else if let Some(parent_ref) = &row.parent_ref {
                paths.get(parent_ref).cloned()
            } else {
                row.delimiter
                    .as_deref()
                    .filter(|d| !d.is_empty())
                    .and_then(|d| row.folder.path.rsplit_once(d))
                    .map(|(parent_path, _)| parent_path)
                    .filter(|parent_path| !(inbox_is_namespace && is_inbox(parent_path)))
                    .and_then(|parent_path| paths.get(parent_path).cloned())
            };
            rows[i].folder.parent_id = parent;
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StoredFlags {
    pub uid: u32,
    pub flags: MessageFlags,
}

/// Where a message lives on the server.
#[derive(Debug, Clone)]
pub struct MessageLocation {
    pub id: String,
    pub account_id: String,
    pub folder_id: String,
    pub folder_path: String,
    pub uid: i64,
    pub message_id: Option<String>,
    /// JMAP email id and blob id; `None` for IMAP.
    pub remote_id: Option<String>,
    pub blob_id: Option<String>,
}

/// What the store knows about a JMAP email, to compare with the server.
#[derive(Debug, Clone)]
pub struct RemoteMessage {
    pub id: String,
    pub folder_id: String,
    pub flags: MessageFlags,
}

pub struct Store {
    conn: Mutex<Connection>,
}

fn json<T: serde::Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}

fn from_json<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_default()
}

/// Text for a `LIKE … ESCAPE '\'` pattern that matches it literally.
fn like_escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

/// Best effort: the data folder 0700, the database and its journal files 0600 (Unix only; elsewhere
/// the app's data folder belongs to the person anyway).
#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let set = |path: &Path, mode: u32| {
        if let Err(error) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!("Couldn't restrict the permissions of {}: {error}", path.display());
        }
    };
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        set(dir, 0o700);
    }
    // Made with 0600 from the start, so it is never readable by others for a moment.
    let _ = std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path);
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        set(Path::new(&name), 0o600);
    }
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

impl Store {
    /// Opens (or makes) the database. On Unix its folder is the owner's alone (0700), with the mail,
    /// attachments and pictures in it, and the database files too (0600): the default permissions
    /// would let every account on the computer read the mail.
    pub fn open(path: &Path) -> Result<Self> {
        restrict_permissions(path);
        let conn = Connection::open(path)?;
        let store = Self::init(conn)?;
        // SQLite made the journal files like the database; ones from before are set here.
        restrict_permissions(path);
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        for (index, migration) in MIGRATIONS.iter().enumerate().skip(usize::try_from(version).unwrap_or(0)) {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(migration)?;
            tx.pragma_update(None, "user_version", (index + 1) as i64)?;
            tx.commit()?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // ---------------------------------------------------------------- accounts

    pub fn insert_account(&self, account: &AccountRecord) -> Result<()> {
        self.conn().execute(
            "INSERT INTO accounts (id, name, email, display_name, color, auth, username,
                imap_host, imap_port, imap_security, smtp_host, smtp_port, smtp_security, created_at, protocol, jmap_url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                account.id,
                account.name,
                account.email,
                account.display_name,
                account.color.as_str(),
                account.auth.as_str(),
                account.username,
                account.imap.host,
                account.imap.port,
                account.imap.security.as_str(),
                account.smtp.host,
                account.smtp.port,
                account.smtp.security.as_str(),
                crate::mime::now(),
                account.protocol.as_str(),
                account.jmap_url,
            ],
        )?;
        Ok(())
    }

    pub fn set_account_display_name(&self, id: &str, display_name: &str) -> Result<()> {
        self.conn().execute("UPDATE accounts SET display_name = ?1 WHERE id = ?2", params![display_name, id])?;
        Ok(())
    }

    pub fn set_account_name(&self, id: &str, name: &str) -> Result<bool> {
        Ok(self.conn().execute("UPDATE accounts SET name = ?1 WHERE id = ?2", params![name, id])? > 0)
    }

    /// The login a password mailbox signs in with, e.g. the one of a new app password.
    pub fn set_account_username(&self, id: &str, username: &str) -> Result<()> {
        self.conn().execute("UPDATE accounts SET username = ?1 WHERE id = ?2", params![username, id])?;
        Ok(())
    }

    pub fn set_account_protocol(&self, id: &str, protocol: Protocol) -> Result<()> {
        self.conn().execute("UPDATE accounts SET protocol = ?1 WHERE id = ?2", params![protocol.as_str(), id])?;
        Ok(())
    }

    /// Forgets all mail, folders and sync states of an account, e.g. before syncing it over another protocol.
    pub fn clear_account_mail(&self, account_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM messages_fts WHERE rowid IN (SELECT rowid FROM messages WHERE account_id = ?1)",
            [account_id],
        )?;
        tx.execute("DELETE FROM messages WHERE account_id = ?1", [account_id])?;
        tx.execute("DELETE FROM folders WHERE account_id = ?1", [account_id])?;
        tx.execute("DELETE FROM sync_state WHERE account_id = ?1", [account_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn sync_state(&self, account_id: &str, kind: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT state FROM sync_state WHERE account_id = ?1 AND kind = ?2",
                params![account_id, kind],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_sync_state(&self, account_id: &str, kind: &str, state: Option<&str>) -> Result<()> {
        let conn = self.conn();
        match state {
            Some(state) => conn.execute(
                "INSERT INTO sync_state (account_id, kind, state) VALUES (?1, ?2, ?3)
                 ON CONFLICT (account_id, kind) DO UPDATE SET state = excluded.state",
                params![account_id, kind, state],
            )?,
            None => {
                conn.execute("DELETE FROM sync_state WHERE account_id = ?1 AND kind = ?2", params![account_id, kind])?
            }
        };
        Ok(())
    }

    /// The CalDAV address typed in by hand for an account.
    pub fn caldav_url(&self, account_id: &str) -> Result<Option<String>> {
        Ok(self.conn().query_row("SELECT caldav_url FROM accounts WHERE id = ?1", [account_id], |row| row.get(0))?)
    }

    pub fn set_caldav_url(&self, account_id: &str, url: Option<&str>) -> Result<()> {
        self.conn().execute("UPDATE accounts SET caldav_url = ?1 WHERE id = ?2", params![url, account_id])?;
        Ok(())
    }

    /// When the search for the account's CalDAV server last found none, in unix seconds.
    pub fn caldav_none_at(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row("SELECT caldav_none_at FROM accounts WHERE id = ?1", [account_id], |row| row.get(0))?)
    }

    pub fn set_caldav_none_at(&self, account_id: &str, at: Option<i64>) -> Result<()> {
        self.conn().execute("UPDATE accounts SET caldav_none_at = ?1 WHERE id = ?2", params![at, account_id])?;
        Ok(())
    }

    /// When the search for the account's CardDAV server last found none, in unix seconds.
    pub fn carddav_none_at(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row("SELECT carddav_none_at FROM accounts WHERE id = ?1", [account_id], |row| row.get(0))?)
    }

    pub fn set_carddav_none_at(&self, account_id: &str, at: Option<i64>) -> Result<()> {
        self.conn().execute("UPDATE accounts SET carddav_none_at = ?1 WHERE id = ?2", params![at, account_id])?;
        Ok(())
    }

    pub fn calendar_prefs(&self, account_id: &str) -> Result<std::collections::HashMap<String, CalendarPrefs>> {
        let conn = self.conn();
        let mut statement =
            conn.prepare("SELECT calendar_id, hidden, is_default FROM calendar_prefs WHERE account_id = ?1")?;
        let rows = statement.query_map([account_id], |row| {
            Ok((row.get::<_, String>(0)?, CalendarPrefs { hidden: row.get(1)?, is_default: row.get(2)? }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_calendar_hidden(&self, account_id: &str, calendar_id: &str, hidden: bool) -> Result<()> {
        self.conn().execute(
            "INSERT INTO calendar_prefs (calendar_id, account_id, hidden) VALUES (?1, ?2, ?3)
             ON CONFLICT (calendar_id) DO UPDATE SET hidden = excluded.hidden",
            params![calendar_id, account_id, hidden],
        )?;
        Ok(())
    }

    /// Makes one calendar of the account the default; the others stop being it.
    pub fn set_default_calendar(&self, account_id: &str, calendar_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("UPDATE calendar_prefs SET is_default = 0 WHERE account_id = ?1", [account_id])?;
        tx.execute(
            "INSERT INTO calendar_prefs (calendar_id, account_id, is_default) VALUES (?1, ?2, 1)
             ON CONFLICT (calendar_id) DO UPDATE SET is_default = 1",
            params![calendar_id, account_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The colour this device gives a calendar, if it gives one.
    pub fn calendar_color(&self, calendar_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT color FROM calendar_prefs WHERE calendar_id = ?1", [calendar_id], |row| row.get(0))
            .optional()?
            .flatten())
    }

    pub fn set_calendar_color(&self, account_id: &str, calendar_id: &str, color: Option<&str>) -> Result<()> {
        self.conn().execute(
            "INSERT INTO calendar_prefs (calendar_id, account_id, color) VALUES (?1, ?2, ?3)
             ON CONFLICT (calendar_id) DO UPDATE SET color = excluded.color",
            params![calendar_id, account_id, color],
        )?;
        Ok(())
    }

    pub fn forget_calendar(&self, calendar_id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM calendar_prefs WHERE calendar_id = ?1", [calendar_id])?;
        Ok(())
    }

    /// The CardDAV address typed in by hand for an account.
    pub fn carddav_url(&self, account_id: &str) -> Result<Option<String>> {
        Ok(self.conn().query_row("SELECT carddav_url FROM accounts WHERE id = ?1", [account_id], |row| row.get(0))?)
    }

    pub fn set_carddav_url(&self, account_id: &str, url: Option<&str>) -> Result<()> {
        self.conn().execute("UPDATE accounts SET carddav_url = ?1 WHERE id = ?2", params![url, account_id])?;
        Ok(())
    }

    /// The address book of the account chosen as the default on this device, if any.
    pub fn default_address_book(&self, account_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT book_id FROM address_book_prefs WHERE account_id = ?1 AND is_default = 1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Makes one address book of the account the default; the others stop being it.
    pub fn set_default_address_book(&self, account_id: &str, book_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("UPDATE address_book_prefs SET is_default = 0 WHERE account_id = ?1", [account_id])?;
        tx.execute(
            "INSERT INTO address_book_prefs (book_id, account_id, is_default) VALUES (?1, ?2, 1)
             ON CONFLICT (book_id) DO UPDATE SET is_default = 1",
            params![book_id, account_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn forget_address_book(&self, book_id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM address_book_prefs WHERE book_id = ?1", [book_id])?;
        Ok(())
    }

    fn account_from_row(row: &Row<'_>) -> rusqlite::Result<AccountRecord> {
        Ok(AccountRecord {
            id: row.get("id")?,
            name: row.get("name")?,
            email: row.get("email")?,
            display_name: row.get("display_name")?,
            color: AccountColor::parse(&row.get::<_, String>("color")?),
            auth: AuthKind::parse(&row.get::<_, String>("auth")?),
            username: row.get("username")?,
            imap: ServerSettings {
                host: row.get("imap_host")?,
                port: row.get("imap_port")?,
                security: Security::parse(&row.get::<_, String>("imap_security")?),
            },
            smtp: ServerSettings {
                host: row.get("smtp_host")?,
                port: row.get("smtp_port")?,
                security: Security::parse(&row.get::<_, String>("smtp_security")?),
            },
            protocol: Protocol::parse(&row.get::<_, String>("protocol")?),
            jmap_url: row.get("jmap_url")?,
        })
    }

    pub fn accounts(&self) -> Result<Vec<AccountRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT * FROM accounts ORDER BY created_at")?;
        let rows = stmt.query_map([], Self::account_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn account(&self, id: &str) -> Result<AccountRecord> {
        Ok(self.conn().query_row("SELECT * FROM accounts WHERE id = ?1", [id], Self::account_from_row)?)
    }

    /// Ids of every cached message of an account, e.g. to clear their attachment files.
    pub fn account_message_ids(&self, account_id: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut statement = conn.prepare("SELECT id FROM messages WHERE account_id = ?1")?;
        let ids = statement.query_map([account_id], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }

    pub fn delete_account(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM messages_fts WHERE rowid IN (SELECT rowid FROM messages WHERE account_id = ?1)", [id])?;
        // The senders learned or taken off from its mail, unless mail of theirs is left elsewhere;
        // other senders' choices stay (C2-3). Before its messages go, so they still say who.
        tx.execute(
            "DELETE FROM label_senders
             WHERE lower(address) IN (
                SELECT lower(json_extract(from_json, '$.email')) FROM messages
                WHERE account_id = ?1 AND json_extract(from_json, '$.email') IS NOT NULL)
               AND lower(address) NOT IN (
                SELECT lower(json_extract(from_json, '$.email')) FROM messages
                WHERE account_id <> ?1 AND json_extract(from_json, '$.email') IS NOT NULL)",
            [id],
        )?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        // What the labels of this device noted about its mail goes with it, and so does the choice
        // of its server for the AI of the other mailboxes.
        tx.execute("DELETE FROM assist_label_log WHERE account_id = ?1", [id])?;
        tx.execute("DELETE FROM label_examples WHERE message_id NOT IN (SELECT id FROM messages)", [])?;
        // Its hand corrections (subject and start of the text, sent to the model as examples).
        tx.execute("DELETE FROM label_shots WHERE message_id NOT IN (SELECT id FROM messages)", [])?;
        tx.execute("DELETE FROM assist_settings WHERE key = 'serverAssist' AND value = ?1", [id])?;
        // The consent to send mail to its server's AI (assist::consent) goes too.
        tx.execute("DELETE FROM assist_settings WHERE key = ?1", [format!("consent/server:{id}")])?;
        tx.commit()?;
        Ok(())
    }

    // ----------------------------------------------------------------- folders

    /// Creates or updates a folder and returns its id.
    pub fn upsert_folder(&self, account_id: &str, info: &FolderInfo<'_>) -> Result<String> {
        let conn = self.conn();
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM folders WHERE account_id = ?1 AND path = ?2",
                params![account_id, info.path],
                |row| row.get(0),
            )
            .optional()?;
        let role = info.role.map(FolderRole::as_str);
        if let Some(id) = existing {
            conn.execute(
                "UPDATE folders SET name = ?1, role = ?2, delimiter = ?3, selectable = ?4, parent_ref = ?5 WHERE id = ?6",
                params![info.name, role, info.delimiter, info.selectable, info.parent_ref, id],
            )?;
            return Ok(id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO folders (id, account_id, path, name, role, delimiter, selectable, parent_ref)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, account_id, info.path, info.name, role, info.delimiter, info.selectable, info.parent_ref],
        )?;
        Ok(id)
    }

    /// Drops folders that no longer exist on the server.
    pub fn retain_folders(&self, account_id: &str, paths: &HashSet<String>) -> Result<()> {
        let stale: Vec<(String, String)> = {
            let conn = self.conn();
            let mut stmt = conn.prepare("SELECT id, path FROM folders WHERE account_id = ?1")?;
            let rows = stmt.query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|(_, path)| !paths.contains(path)).collect()
        };
        for (id, _) in stale {
            self.delete_folder(&id)?;
        }
        Ok(())
    }

    pub fn folders(&self, account_id: Option<&str>) -> Result<Vec<Folder>> {
        let conn = self.conn();
        // Report mails collected in the report overview and grouped senders' inbox mail don't
        // count: nobody sees them in the list.
        let mut stmt = conn.prepare(&format!(
            "SELECT f.id, f.account_id, f.name, f.path, f.role, f.delimiter, f.selectable,
                    COUNT(m.id) AS total, COALESCE(SUM(m.seen = 0), 0) AS unread, f.parent_ref
             FROM folders f LEFT JOIN messages m ON m.folder_id = f.id AND {} AND {}
             WHERE ?1 IS NULL OR f.account_id = ?1
             GROUP BY f.id ORDER BY f.path",
            reports::hidden_clause(),
            groups::hidden_clause()
        ))?;
        let rows = stmt.query_map([account_id], |row| {
            Ok(FolderRow {
                folder: Folder {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    path: row.get(3)?,
                    role: row.get::<_, Option<String>>(4)?.as_deref().and_then(FolderRole::parse),
                    parent_id: None,
                    selectable: row.get(6)?,
                    total: row.get(7)?,
                    unread: row.get(8)?,
                },
                delimiter: row.get(5)?,
                parent_ref: row.get(9)?,
            })
        })?;
        let mut rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        assign_parents(&mut rows);
        Ok(rows.into_iter().map(|row| row.folder).collect())
    }

    fn folder_from_row(row: &Row<'_>) -> rusqlite::Result<FolderRecord> {
        Ok(FolderRecord {
            id: row.get("id")?,
            account_id: row.get("account_id")?,
            path: row.get("path")?,
            role: row.get::<_, Option<String>>("role")?.as_deref().and_then(FolderRole::parse),
            uid_validity: row.get("uid_validity")?,
            synced_uid: row.get("synced_uid")?,
            selectable: row.get("selectable")?,
            delimiter: row.get("delimiter")?,
        })
    }

    pub fn folder(&self, id: &str) -> Result<FolderRecord> {
        Ok(self.conn().query_row("SELECT * FROM folders WHERE id = ?1", [id], Self::folder_from_row)?)
    }

    pub fn folder_records(&self, account_id: &str) -> Result<Vec<FolderRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT * FROM folders WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], Self::folder_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn folder_by_role(&self, account_id: &str, role: FolderRole) -> Result<Option<FolderRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT * FROM folders WHERE account_id = ?1 AND role = ?2",
                params![account_id, role.as_str()],
                Self::folder_from_row,
            )
            .optional()?)
    }

    pub fn set_uid_validity(&self, id: &str, uid_validity: u32) -> Result<()> {
        self.conn().execute("UPDATE folders SET uid_validity = ?1 WHERE id = ?2", params![uid_validity, id])?;
        Ok(())
    }

    pub fn set_synced_uid(&self, id: &str, uid: u32) -> Result<()> {
        self.conn().execute("UPDATE folders SET synced_uid = ?1 WHERE id = ?2", params![uid, id])?;
        Ok(())
    }

    /// Removes all cached messages of a folder, e.g. after UIDVALIDITY changed.
    pub fn clear_folder(&self, folder_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        Self::clear_folder_in(&tx, folder_id)?;
        tx.commit()?;
        Ok(())
    }

    fn clear_folder_in(tx: &rusqlite::Transaction<'_>, folder_id: &str) -> Result<()> {
        tx.execute(
            "DELETE FROM messages_fts WHERE rowid IN (SELECT rowid FROM messages WHERE folder_id = ?1)",
            [folder_id],
        )?;
        tx.execute("DELETE FROM messages WHERE folder_id = ?1", [folder_id])?;
        tx.execute("UPDATE folders SET synced_uid = NULL WHERE id = ?1", [folder_id])?;
        Ok(())
    }

    /// Gives a folder a new name and path; folders inside it (paths below `old_path` plus the
    /// delimiter) move along, like the server moves them.
    pub fn rename_folder(&self, folder_id: &str, new_path: &str, name: &str) -> Result<()> {
        let folder = self.folder(folder_id)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("UPDATE folders SET path = ?1, name = ?2 WHERE id = ?3", params![new_path, name, folder_id])?;
        if let Some(delimiter) = folder.delimiter.filter(|d| !d.is_empty()) {
            let old_prefix = format!("{}{delimiter}", folder.path);
            let new_prefix = format!("{new_path}{delimiter}");
            tx.execute(
                "UPDATE folders SET path = ?1 || substr(path, length(?2) + 1)
                 WHERE account_id = ?3 AND substr(path, 1, length(?2)) = ?2",
                params![new_prefix, old_prefix, folder.account_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_folder_name(&self, folder_id: &str, name: &str) -> Result<()> {
        self.conn().execute("UPDATE folders SET name = ?1 WHERE id = ?2", params![name, folder_id])?;
        Ok(())
    }

    /// Forgets a folder and its cached mail.
    pub fn delete_folder(&self, folder_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        Self::clear_folder_in(&tx, folder_id)?;
        tx.execute("DELETE FROM folders WHERE id = ?1", [folder_id])?;
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- messages

    pub fn stored_flags(&self, folder_id: &str) -> Result<Vec<StoredFlags>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT uid, seen, flagged, answered, draft FROM messages WHERE folder_id = ?1 AND uid > 0")?;
        let rows = stmt.query_map([folder_id], |row| {
            Ok(StoredFlags {
                uid: row.get(0)?,
                flags: MessageFlags {
                    seen: row.get(1)?,
                    flagged: row.get(2)?,
                    answered: row.get(3)?,
                    draft: row.get(4)?,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Local ids of the given uids in a folder, for those already stored.
    pub fn ids_by_uid(&self, folder_id: &str, uids: &[u32]) -> Result<std::collections::HashMap<u32, String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM messages WHERE folder_id = ?1 AND uid = ?2")?;
        let mut found = std::collections::HashMap::new();
        for uid in uids {
            if let Some(id) = stmt.query_row(params![folder_id, uid], |row| row.get::<_, String>(0)).optional()? {
                found.insert(*uid, id);
            }
        }
        Ok(found)
    }

    /// Stores a message synced from the server. Returns the new id, or `None`
    /// when the message was already known.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_message(
        &self,
        account_id: &str,
        folder_id: &str,
        uid: u32,
        flags: MessageFlags,
        size: u64,
        internal_date: Option<i64>,
        parsed: &ParsedMessage,
    ) -> Result<Option<String>> {
        self.insert(account_id, folder_id, i64::from(uid), None, flags, size, internal_date, parsed)
    }

    /// Stores an email synced over JMAP. Returns `None` when it was already known.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_jmap_message(
        &self,
        account_id: &str,
        folder_id: &str,
        remote_id: &str,
        blob_id: &str,
        flags: MessageFlags,
        size: u64,
        received_at: Option<i64>,
        parsed: &ParsedMessage,
    ) -> Result<Option<String>> {
        let uid = remote_uid(remote_id);
        self.insert(account_id, folder_id, uid, Some((remote_id, blob_id)), flags, size, received_at, parsed)
    }

    #[allow(clippy::too_many_arguments)]
    fn insert(
        &self,
        account_id: &str,
        folder_id: &str,
        uid: i64,
        remote: Option<(&str, &str)>,
        flags: MessageFlags,
        size: u64,
        internal_date: Option<i64>,
        parsed: &ParsedMessage,
    ) -> Result<Option<String>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;

        let exists: bool = match remote {
            Some((remote_id, _)) => tx.query_row(
                "SELECT 1 FROM messages WHERE account_id = ?1 AND remote_id = ?2",
                params![account_id, remote_id],
                |_| Ok(()),
            ),
            None => tx.query_row(
                "SELECT 1 FROM messages WHERE folder_id = ?1 AND uid = ?2",
                params![folder_id, uid],
                |_| Ok(()),
            ),
        }
        .optional()?
        .is_some();
        if exists {
            return Ok(None);
        }

        // A local IMAP move leaves a placeholder with a negative uid until the target folder syncs.
        if remote.is_none()
            && let Some(message_id) = &parsed.message_id
        {
            let placeholder: Option<String> = tx
                .query_row(
                    "SELECT id FROM messages WHERE folder_id = ?1 AND uid < 0 AND message_id = ?2",
                    params![folder_id, message_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = placeholder {
                tx.execute("UPDATE messages SET uid = ?1 WHERE id = ?2", params![uid, id])?;
                tx.commit()?;
                return Ok(None);
            }
        }

        let id = uuid::Uuid::new_v4().to_string();
        let thread_id = Self::find_thread(&tx, account_id, parsed)?.unwrap_or_else(|| id.clone());
        let date = parsed.date.or(internal_date).unwrap_or_else(crate::mime::now);
        let from = parsed.from.clone().unwrap_or(Address { name: None, email: String::new() });
        let attachments: Vec<Attachment> = parsed
            .attachments
            .iter()
            .enumerate()
            .map(|(index, a)| Attachment {
                id: format!("{id}:{index}"),
                filename: a.filename.clone(),
                mime_type: a.mime_type.clone(),
                size: a.size,
                inline: a.inline,
                content_id: a.content_id.clone(),
            })
            .collect();

        tx.execute(
            "INSERT INTO messages (id, account_id, folder_id, uid, message_id, in_reply_to, refs, thread_id, subject,
                from_json, to_json, cc_json, reply_to_json, date, seen, flagged, answered, draft, snippet, size,
                has_body, body_html, body_text, has_remote, attachments_json, remote_id, blob_id, unsubscribe_json, bcc_json,
                label_headers, calendar, from_trusted, brand_address, system_notice)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20,
                ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34)",
            params![
                id,
                account_id,
                folder_id,
                uid,
                parsed.message_id,
                parsed.in_reply_to,
                parsed.references.join(" "),
                thread_id,
                parsed.subject,
                json(&from)?,
                json(&parsed.to)?,
                json(&parsed.cc)?,
                json(&parsed.reply_to)?,
                date,
                flags.seen,
                flags.flagged,
                flags.answered,
                flags.draft,
                parsed.snippet,
                i64::try_from(size).unwrap_or(i64::MAX),
                parsed.has_body,
                parsed.html,
                parsed.text,
                parsed.has_remote_content,
                json(&attachments)?,
                remote.map(|(remote_id, _)| remote_id),
                remote.map(|(_, blob_id)| blob_id),
                parsed.unsubscribe.as_ref().map(json).transpose()?,
                json(&parsed.bcc)?,
                json(&parsed.label_headers)?,
                parsed.calendar,
                parsed.from_trusted,
                parsed.brand_address,
                parsed.system_notice,
            ],
        )?;

        let rowid = tx.last_insert_rowid();
        Self::index(&tx, rowid, parsed, &from)?;
        for reference in parsed.references.iter().chain(&parsed.in_reply_to) {
            tx.prepare_cached(
                "INSERT OR IGNORE INTO message_refs (account_id, reference, message_id) VALUES (?1, ?2, ?3)",
            )?
            .execute(params![account_id, reference, id])?;
        }

        // Replies that arrived before their parent join this thread now.
        if let Some(message_id) = &parsed.message_id {
            let orphans: Vec<String> = {
                let mut stmt = tx.prepare(
                    "SELECT DISTINCT m.thread_id FROM message_refs r JOIN messages m ON m.id = r.message_id
                     WHERE r.account_id = ?1 AND r.reference = ?3 AND m.thread_id != ?2",
                )?;
                let rows = stmt.query_map(params![account_id, thread_id, message_id], |row| row.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for orphan in orphans {
                tx.execute(
                    "UPDATE messages SET thread_id = ?1 WHERE account_id = ?2 AND thread_id = ?3",
                    params![thread_id, account_id, orphan],
                )?;
            }
        }

        let when = date;
        let people: Vec<&Address> = std::iter::once(&from).chain(parsed.to.iter()).chain(parsed.cc.iter()).collect();
        for person in people.into_iter().filter(|p| !p.email.is_empty()) {
            tx.execute(
                "INSERT INTO contacts (email, name, times, last_used) VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT (email) DO UPDATE SET times = times + 1,
                    name = COALESCE(excluded.name, contacts.name),
                    last_used = MAX(last_used, excluded.last_used)",
                params![person.email, person.name, when],
            )?;
        }

        tx.commit()?;
        Ok(Some(id))
    }

    fn find_thread(tx: &rusqlite::Transaction<'_>, account_id: &str, parsed: &ParsedMessage) -> Result<Option<String>> {
        let mut candidates: Vec<&str> = parsed.references.iter().rev().map(String::as_str).collect();
        if let Some(parent) = &parsed.in_reply_to {
            candidates.insert(0, parent);
        }
        for candidate in candidates {
            let thread: Option<String> = tx
                .query_row(
                    "SELECT thread_id FROM messages WHERE account_id = ?1 AND message_id = ?2 LIMIT 1",
                    params![account_id, candidate],
                    |row| row.get(0),
                )
                .optional()?;
            if thread.is_some() {
                return Ok(thread);
            }
        }
        // The same message in another folder (e.g. Sent and Inbox) shares the thread.
        if let Some(message_id) = &parsed.message_id {
            return Ok(tx
                .query_row(
                    "SELECT thread_id FROM messages WHERE account_id = ?1 AND message_id = ?2 LIMIT 1",
                    params![account_id, message_id],
                    |row| row.get(0),
                )
                .optional()?);
        }
        Ok(None)
    }

    fn index(tx: &rusqlite::Transaction<'_>, rowid: i64, parsed: &ParsedMessage, from: &Address) -> Result<()> {
        let recipients = parsed
            .to
            .iter()
            .chain(parsed.cc.iter())
            .map(|a| format!("{} {}", a.name.as_deref().unwrap_or_default(), a.email))
            .collect::<Vec<_>>()
            .join(" ");
        let body = parsed
            .text
            .clone()
            .or_else(|| parsed.html.as_deref().map(crate::mime::html_to_text))
            .unwrap_or_else(|| parsed.snippet.clone());
        // Microsoft Safe Links are found by the links they wrap.
        let body = uwumail_tnef::safelinks::unwrap_in_text(&body);
        tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", [rowid])?;
        tx.execute(
            "INSERT INTO messages_fts (rowid, subject, sender, recipients, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                rowid,
                parsed.subject,
                format!("{} {}", from.name.as_deref().unwrap_or_default(), from.email),
                recipients,
                body
            ],
        )?;
        Ok(())
    }

    pub fn has_body(&self, id: &str) -> Result<bool> {
        Ok(self.conn().query_row("SELECT has_body FROM messages WHERE id = ?1", [id], |row| row.get(0))?)
    }

    /// Adds the body of a message that was synced headers-only.
    pub fn set_body(&self, id: &str, parsed: &ParsedMessage) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let (rowid, from_json): (i64, String) =
            tx.query_row("SELECT rowid, from_json FROM messages WHERE id = ?1", [id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let attachments: Vec<Attachment> = parsed
            .attachments
            .iter()
            .enumerate()
            .map(|(index, a)| Attachment {
                id: format!("{id}:{index}"),
                filename: a.filename.clone(),
                mime_type: a.mime_type.clone(),
                size: a.size,
                inline: a.inline,
                content_id: a.content_id.clone(),
            })
            .collect();
        tx.execute(
            "UPDATE messages SET has_body = 1, body_html = ?1, body_text = ?2, has_remote = ?3, snippet = ?4,
                attachments_json = ?5, unsubscribe_json = COALESCE(?7, unsubscribe_json), label_headers = ?8,
                calendar = ?9, from_trusted = ?10, brand_address = ?11 WHERE id = ?6",
            params![
                parsed.html,
                parsed.text,
                parsed.has_remote_content,
                parsed.snippet,
                json(&attachments)?,
                id,
                parsed.unsubscribe.as_ref().map(json).transpose()?,
                json(&parsed.label_headers)?,
                parsed.calendar,
                parsed.from_trusted,
                parsed.brand_address
            ],
        )?;
        let from: Address = serde_json::from_str(&from_json)?;
        Self::index(&tx, rowid, parsed, &from)?;
        tx.commit()?;
        Ok(())
    }

    /// The preview line of a message stored headers-only.
    pub fn set_snippet(&self, id: &str, snippet: &str) -> Result<()> {
        self.conn().execute("UPDATE messages SET snippet = ?1 WHERE id = ?2", params![snippet, id])?;
        Ok(())
    }

    /// Drops the downloaded bodies of messages from before `cutoff` (Unix
    /// seconds) to save space; subject, preview and search index stay, and
    /// the body loads again when such a message is opened.
    pub fn forget_bodies_before(&self, cutoff: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE messages SET has_body = 0, body_html = NULL, body_text = NULL
             WHERE has_body = 1 AND date < ?1",
            [cutoff],
        )?)
    }

    pub fn update_flags(&self, folder_id: &str, uid: u32, flags: MessageFlags) -> Result<bool> {
        let changed = self.conn().execute(
            "UPDATE messages SET seen = ?1, flagged = ?2, answered = ?3, draft = ?4
             WHERE folder_id = ?5 AND uid = ?6 AND (seen != ?1 OR flagged != ?2 OR answered != ?3 OR draft != ?4)",
            params![flags.seen, flags.flagged, flags.answered, flags.draft, folder_id, uid],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_uids(&self, folder_id: &str, uids: &[u32]) -> Result<usize> {
        if uids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut deleted = 0;
        for chunk in uids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(",");
            let mut values: Vec<Value> = vec![Value::Text(folder_id.to_string())];
            values.extend(chunk.iter().map(|uid| Value::Integer(i64::from(*uid))));
            tx.execute(
                &format!(
                    "DELETE FROM messages_fts WHERE rowid IN
                        (SELECT rowid FROM messages WHERE folder_id = ?1 AND uid IN ({placeholders}))"
                ),
                params_from_iter(values.iter()),
            )?;
            deleted += tx.execute(
                &format!("DELETE FROM messages WHERE folder_id = ?1 AND uid IN ({placeholders})"),
                params_from_iter(values.iter()),
            )?;
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// The local id of a message by its Message-ID header, preferring anything but drafts.
    pub fn message_by_header_id(&self, account_id: &str, header_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT m.id FROM messages m JOIN folders f ON f.id = m.folder_id
                 WHERE m.account_id = ?1 AND m.message_id = ?2
                 ORDER BY COALESCE(f.role, '') = 'drafts' LIMIT 1",
                params![account_id, header_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Inbox mail from an address, e.g. to archive a newsletter's old issues.
    pub fn inbox_messages_from(&self, email: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT m.id FROM messages m JOIN folders f ON f.id = m.folder_id
             WHERE f.role = 'inbox' AND lower(json_extract(m.from_json, '$.email')) = lower(?1)",
        )?;
        let ids = stmt.query_map([email.trim()], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Local ids of the messages in a folder with this Message-ID header.
    pub fn ids_by_header_id(&self, folder_id: &str, header_id: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM messages WHERE folder_id = ?1 AND message_id = ?2")?;
        let ids = stmt.query_map(params![folder_id, header_id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Thread id and Message-ID of the mail in a folder, newest first (at most `limit`); mail
    /// without a Message-ID is left out.
    pub fn header_ids_in_folder(&self, folder_id: &str, limit: usize) -> Result<Vec<(String, String, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT thread_id, id, message_id FROM messages WHERE folder_id = ?1 AND message_id IS NOT NULL
             ORDER BY date DESC LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![folder_id, limit as i64], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// The local id of the message with this IMAP uid in a folder.
    pub fn id_by_uid(&self, folder_id: &str, uid: u32) -> Result<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id FROM messages WHERE folder_id = ?1 AND uid = ?2",
                params![folder_id, i64::from(uid)],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The local id of the email with this JMAP id.
    pub fn id_by_remote_id(&self, account_id: &str, remote_id: &str) -> Result<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id FROM messages WHERE account_id = ?1 AND remote_id = ?2",
                params![account_id, remote_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn locations(&self, ids: &[String]) -> Result<Vec<MessageLocation>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT m.id, m.account_id, m.folder_id, f.path, m.uid, m.message_id, m.remote_id, m.blob_id
             FROM messages m JOIN folders f ON f.id = m.folder_id WHERE m.id = ?1",
        )?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(location) = stmt
                .query_row([id], |row| {
                    Ok(MessageLocation {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        folder_id: row.get(2)?,
                        folder_path: row.get(3)?,
                        uid: row.get(4)?,
                        message_id: row.get(5)?,
                        remote_id: row.get(6)?,
                        blob_id: row.get(7)?,
                    })
                })
                .optional()?
            {
                out.push(location);
            }
        }
        Ok(out)
    }

    /// Every JMAP email of an account by its server id.
    pub fn remote_messages(&self, account_id: &str) -> Result<std::collections::HashMap<String, RemoteMessage>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT remote_id, id, folder_id, seen, flagged, answered, draft FROM messages
             WHERE account_id = ?1 AND remote_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([account_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                RemoteMessage {
                    id: row.get(1)?,
                    folder_id: row.get(2)?,
                    flags: MessageFlags {
                        seen: row.get(3)?,
                        flagged: row.get(4)?,
                        answered: row.get(5)?,
                        draft: row.get(6)?,
                    },
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Updates folder and flags of a JMAP email. Returns whether anything changed.
    pub fn update_remote_message(&self, id: &str, folder_id: &str, flags: MessageFlags) -> Result<bool> {
        let changed = self.conn().execute(
            "UPDATE messages SET folder_id = ?1, seen = ?2, flagged = ?3, answered = ?4, draft = ?5
             WHERE id = ?6 AND (folder_id != ?1 OR seen != ?2 OR flagged != ?3 OR answered != ?4 OR draft != ?5)",
            params![folder_id, flags.seen, flags.flagged, flags.answered, flags.draft, id],
        )?;
        Ok(changed > 0)
    }

    /// Moves messages without a placeholder, for servers that confirm moves right away (JMAP).
    pub fn set_folder(&self, ids: &[String], folder_id: &str) -> Result<()> {
        let conn = self.conn();
        for id in ids {
            conn.execute("UPDATE messages SET folder_id = ?1 WHERE id = ?2", params![folder_id, id])?;
        }
        Ok(())
    }

    /// Seen and flagged of the given messages as a change that sets them back.
    pub fn flag_state(&self, ids: &[String]) -> Result<Vec<(String, FlagChange)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT seen, flagged FROM messages WHERE id = ?1")?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(change) = stmt
                .query_row([id], |row| Ok(FlagChange { seen: Some(row.get(0)?), flagged: Some(row.get(1)?) }))
                .optional()?
            {
                out.push((id.clone(), change));
            }
        }
        Ok(out)
    }

    pub fn apply_flag_change(&self, ids: &[String], change: FlagChange) -> Result<()> {
        let mut conn = self.conn();
        // One transaction: "mark all as read" can touch tens of thousands of rows.
        let tx = conn.transaction()?;
        {
            let mut seen_stmt = tx.prepare("UPDATE messages SET seen = ?1 WHERE id = ?2")?;
            let mut flagged_stmt = tx.prepare("UPDATE messages SET flagged = ?1 WHERE id = ?2")?;
            for id in ids {
                if let Some(seen) = change.seen {
                    seen_stmt.execute(params![seen, id])?;
                }
                if let Some(flagged) = change.flagged {
                    flagged_stmt.execute(params![flagged, id])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Moves messages locally. They keep a placeholder uid until the target folder syncs: minus
    /// the time in seconds times 1000, or lower when that is taken, so it is unique in the folder.
    pub fn move_local(&self, ids: &[String], target_folder_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let base = -crate::mime::now() * 1000;
        for id in ids {
            tx.execute(
                "UPDATE messages SET folder_id = ?1,
                    uid = MIN(?2, (SELECT COALESCE(MIN(uid), 0) FROM messages WHERE folder_id = ?1) - 1)
                 WHERE id = ?3",
                params![target_folder_id, base, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Puts messages back where they were before a local move whose server move failed. When the
    /// source synced the mail again meanwhile, the moved row is dropped instead.
    pub fn restore_locations(&self, locations: &[MessageLocation]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for location in locations {
            let restored = tx.execute(
                "UPDATE OR IGNORE messages SET folder_id = ?1, uid = ?2 WHERE id = ?3",
                params![location.folder_id, location.uid, location.id],
            )?;
            if restored == 0 {
                Self::delete_row(&tx, &location.id)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Drops IMAP placeholders of a folder made before `before` (Unix seconds). Called once the
    /// folder's new mail is stored, so their server copies are in by then or the move went wrong.
    pub fn delete_stale_placeholders(&self, folder_id: &str, before: i64) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // Placeholders with a Message-ID wait for their server copy, `insert` adopts them
        // (`imap::sync_folder` looks for those that never got one).
        let stale = "folder_id = ?1 AND uid < 0 AND remote_id IS NULL AND message_id IS NULL AND -uid < ?2";
        let values = params![folder_id, before.saturating_mul(1000)];
        tx.execute(
            &format!("DELETE FROM messages_fts WHERE rowid IN (SELECT rowid FROM messages WHERE {stale})"),
            values,
        )?;
        let deleted = tx.execute(&format!("DELETE FROM messages WHERE {stale}"), values)?;
        tx.commit()?;
        Ok(deleted)
    }

    /// The placeholders with a Message-ID made before `before` (Unix seconds), as (local id, Message-ID).
    pub fn waiting_placeholders(&self, folder_id: &str, before: i64, limit: u32) -> Result<Vec<(String, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, message_id FROM messages
             WHERE folder_id = ?1 AND uid < 0 AND remote_id IS NULL AND message_id IS NOT NULL AND -uid < ?2
             ORDER BY uid DESC LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![folder_id, before.saturating_mul(1000), limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_uid(&self, id: &str, uid: u32) -> Result<()> {
        self.conn().execute("UPDATE messages SET uid = ?1 WHERE id = ?2", params![uid, id])?;
        Ok(())
    }

    pub fn delete_messages(&self, ids: &[String]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for id in ids {
            Self::delete_row(&tx, id)?;
        }
        tx.commit()?;
        Ok(())
    }

    fn delete_row(conn: &Connection, id: &str) -> Result<()> {
        conn.execute("DELETE FROM messages_fts WHERE rowid = (SELECT rowid FROM messages WHERE id = ?1)", [id])?;
        conn.execute("DELETE FROM messages WHERE id = ?1", [id])?;
        Ok(())
    }

    // ----------------------------------------------------------------- threads

    fn view_clause(view: &MailboxView, values: &mut Vec<Value>) -> String {
        match view {
            MailboxView::Unified { role } => match role {
                UnifiedRole::Inbox => "f.role = 'inbox'".into(),
                UnifiedRole::Unread => "f.role = 'inbox' AND m.seen = 0".into(),
                UnifiedRole::Flagged => "m.flagged = 1 AND COALESCE(f.role, '') NOT IN ('trash', 'junk')".into(),
                UnifiedRole::Drafts => "f.role = 'drafts'".into(),
                UnifiedRole::Sent => "f.role = 'sent'".into(),
            },
            MailboxView::Folder { folder_id, .. } => {
                values.push(Value::Text(folder_id.clone()));
                format!("m.folder_id = ?{}", values.len())
            }
            MailboxView::Label { keyword, account_ids } => format!(
                "COALESCE(f.role, '') NOT IN ('trash', 'junk') AND {}",
                Self::label_clause(&LabelRef { keyword: keyword.clone(), account_ids: account_ids.clone() }, values)
            ),
            MailboxView::Group { group_id } => {
                values.push(Value::Text(group_id.clone()));
                groups::view_clause(&format!("?{}", values.len()))
            }
            MailboxView::Contact { addresses } => {
                format!("COALESCE(f.role, '') NOT IN ('trash', 'junk') AND {}", Self::contact_clause(addresses, values))
            }
        }
    }

    /// Mail with one of these addresses, whole, in From, To or Cc. The columns hold JSON: a quote in
    /// a name is escaped there, so only a real address reads `"email":"…"`.
    fn contact_clause(addresses: &[String], values: &mut Vec<Value>) -> String {
        let parts: Vec<String> = addresses
            .iter()
            .map(|address| address.trim().to_ascii_lowercase())
            .filter(|address| !address.is_empty())
            .take(50)
            .map(|address| {
                values.push(Value::Text(format!("\"email\":{}", serde_json::Value::from(address))));
                format!("instr(lower(m.from_json || m.to_json || m.cc_json), ?{}) > 0", values.len())
            })
            .collect();
        if parts.is_empty() { "0".into() } else { format!("({})", parts.join(" OR ")) }
    }

    /// A label on the mail, in one of its mailboxes. Keywords are kept space-separated.
    fn label_clause(label: &LabelRef, values: &mut Vec<Value>) -> String {
        // A keyword is one word: one with a space would match two neighbouring keywords.
        let keyword = label.keyword.trim();
        if label.account_ids.is_empty() || keyword.is_empty() || keyword.contains(char::is_whitespace) {
            return "0".into();
        }
        let accounts = Self::placeholders(&label.account_ids, values);
        values.push(Value::Text(format!(" {} ", label.keyword.trim().to_lowercase())));
        format!("(m.account_id IN ({accounts}) AND instr(' ' || m.keywords || ' ', ?{}) > 0)", values.len())
    }

    /// Any of these labels.
    fn any_label_clause(labels: &[LabelRef], values: &mut Vec<Value>) -> String {
        if labels.is_empty() {
            return "0".into();
        }
        let parts: Vec<String> = labels.iter().take(50).map(|label| Self::label_clause(label, values)).collect();
        format!("({})", parts.join(" OR "))
    }

    /// Per label, how much mail outside trash and junk carries it, and how much of that is unread.
    pub fn label_counts(&self, labels: &[LabelRef]) -> Result<Vec<LabelCount>> {
        let conn = self.conn();
        let mut out = Vec::with_capacity(labels.len());
        for label in labels.iter().take(200) {
            let mut values = Vec::new();
            let clause = Self::label_clause(label, &mut values);
            let (total, unread): (i64, i64) = conn.query_row(
                &format!(
                    "SELECT COUNT(*), COALESCE(SUM(m.seen = 0), 0) FROM messages m JOIN folders f ON f.id = m.folder_id
                     WHERE COALESCE(f.role, '') NOT IN ('trash', 'junk') AND {clause} AND {}",
                    reports::hidden_clause()
                ),
                params_from_iter(values.iter()),
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            out.push(LabelCount {
                total: u32::try_from(total).unwrap_or(u32::MAX),
                unread: u32::try_from(unread).unwrap_or(u32::MAX),
            });
        }
        Ok(out)
    }

    /// Whether a view is an account's trash folder.
    fn shows_trash(&self, view: &MailboxView) -> Result<bool> {
        let MailboxView::Folder { folder_id, .. } = view else { return Ok(false) };
        let role: Option<Option<String>> = self
            .conn()
            .query_row("SELECT role FROM folders WHERE id = ?1", [folder_id], |row| row.get(0))
            .optional()?;
        Ok(role.flatten().as_deref() == Some(FolderRole::Trash.as_str()))
    }

    pub fn list_threads(&self, query: &ThreadQuery) -> Result<ThreadPage> {
        self.threads(query, None)
    }

    /// The conversations of the given messages, e.g. server search results,
    /// with the query's filter but regardless of view and local search.
    pub fn list_threads_of(&self, query: &ThreadQuery, message_ids: &[String]) -> Result<ThreadPage> {
        self.threads(query, Some(message_ids))
    }

    /// The view's clause, with the folders the unified inbox takes in besides the inboxes.
    fn list_view_clause(view: &MailboxView, include_folder_ids: &[String], values: &mut Vec<Value>) -> String {
        match view {
            MailboxView::Unified { role: role @ (UnifiedRole::Inbox | UnifiedRole::Unread) }
                if !include_folder_ids.is_empty() =>
            {
                let ids: Vec<String> = include_folder_ids.iter().take(MAX_INCLUDED_FOLDERS).cloned().collect();
                let extra = Self::placeholders(&ids, values);
                let unread = if *role == UnifiedRole::Unread { " AND m.seen = 0" } else { "" };
                format!("(f.role = 'inbox' OR m.folder_id IN ({extra})){unread}")
            }
            _ => Self::view_clause(view, values),
        }
    }

    /// The unread mail "mark all as read" marks: a view's, as its list shows it (search and
    /// list filters aside), or a whole mailbox's but in trash and junk.
    pub fn unread_ids(&self, scope: &MarkReadScope) -> Result<Vec<String>> {
        let mut values: Vec<Value> = Vec::new();
        let clause = match scope {
            MarkReadScope::View { view, account_ids, include_folder_ids } => {
                let mut clauses = vec![Self::list_view_clause(view, include_folder_ids, &mut values)];
                match account_ids.as_deref() {
                    Some([]) => return Ok(Vec::new()),
                    Some(ids) => clauses.push(format!("m.account_id IN ({})", Self::placeholders(ids, &mut values))),
                    None => {}
                }
                if groups::hides_groups(view) {
                    clauses.push(groups::hidden_clause());
                }
                clauses.join(" AND ")
            }
            // Grouped inbox mail stays unread: the person reads it in the group's view.
            MarkReadScope::Account { account_id } => {
                values.push(Value::Text(account_id.clone()));
                format!(
                    "m.account_id = ?{} AND COALESCE(f.role, '') NOT IN ('trash', 'junk') AND {}",
                    values.len(),
                    groups::hidden_clause()
                )
            }
        };
        let sql = format!(
            "SELECT m.id FROM messages m JOIN folders f ON f.id = m.folder_id WHERE m.seen = 0 AND {clause} AND {}",
            reports::hidden_clause()
        );
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `?n, ?n+1, …` for each id, whose values join `values`.
    fn placeholders(ids: &[String], values: &mut Vec<Value>) -> String {
        ids.iter()
            .map(|id| {
                values.push(Value::Text(id.clone()));
                format!("?{}", values.len())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The search's operators as conditions on `m`. The text goes through the full-text index,
    /// unless the server already searched for it (`with_text` false: its results are what it
    /// found, also mail whose text isn't stored here).
    fn search_clauses<Tz: chrono::TimeZone>(
        search: &SearchQuery,
        zone: &Tz,
        with_text: bool,
        clauses: &mut Vec<String>,
        values: &mut Vec<Value>,
    ) {
        if search.unread {
            clauses.push("m.seen = 0".into());
        }
        if search.flagged {
            clauses.push("m.flagged = 1".into());
        }
        if search.has_attachment {
            clauses.push("m.attachments_json != '[]'".into());
        }
        let (before, after) = search.bounds(zone);
        if let Some(before) = before {
            values.push(Value::Integer(before));
            clauses.push(format!("m.date < ?{}", values.len()));
        }
        if let Some(after) = after {
            values.push(Value::Integer(after));
            clauses.push(format!("m.date >= ?{}", values.len()));
        }
        if let Some(fts) = search.fts().filter(|_| with_text) {
            values.push(Value::Text(fts));
            clauses.push(format!(
                "m.rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?{})",
                values.len()
            ));
        }
    }

    fn threads(&self, query: &ThreadQuery, only: Option<&[String]>) -> Result<ThreadPage> {
        let nothing = || Ok(ThreadPage { threads: Vec::new(), next_cursor: None });
        let mut values: Vec<Value> = Vec::new();
        let mut clauses = Vec::new();
        match only {
            Some([]) => return nothing(),
            Some(ids) => {
                clauses.push(format!("m.id IN ({})", Self::placeholders(ids, &mut values)));
                // Server search results of a label's, group's or contact's view stay within it.
                if matches!(
                    query.view,
                    MailboxView::Label { .. } | MailboxView::Group { .. } | MailboxView::Contact { .. }
                ) {
                    clauses.push(Self::view_clause(&query.view, &mut values));
                }
            }
            None => clauses.push(Self::list_view_clause(&query.view, &query.include_folder_ids, &mut values)),
        }
        for any in query.labels.iter().take(10) {
            clauses.push(Self::any_label_clause(any, &mut values));
        }
        match query.account_ids.as_deref() {
            Some([]) => return nothing(),
            Some(ids) => clauses.push(format!("m.account_id IN ({})", Self::placeholders(ids, &mut values))),
            None => {}
        }
        match query.filter {
            ListFilter::All => {}
            ListFilter::Unread => clauses.push("m.seen = 0".into()),
            ListFilter::Flagged => clauses.push("m.flagged = 1".into()),
            ListFilter::Attachments => clauses.push("m.attachments_json != '[]'".into()),
        }
        if !query.show_reports {
            clauses.push(reports::hidden_clause());
        }
        if groups::hides_groups(&query.view) {
            clauses.push(groups::hidden_clause());
        }
        let search = SearchQuery::parse(query.search.as_deref().unwrap_or_default());
        Self::search_clauses(&search, &chrono::Local, only.is_none(), &mut clauses, &mut values);
        let limit = query.limit.clamp(1, 500);
        let offset: u32 = query.cursor.as_deref().and_then(|c| c.parse().ok()).unwrap_or(0);
        let group = if query.conversations { "m.thread_id" } else { "m.id" };
        let trash = self.shows_trash(&query.view)?;

        // A conversation sorts by its newest message anywhere (a reply sent from Sent, too), the
        // date its row shows; otherwise "Today" turns up again further down the list.
        let last = if query.conversations {
            format!(
                "(SELECT MAX(t.date) FROM messages t JOIN folders tf ON tf.id = t.folder_id
                  WHERE t.thread_id = m.thread_id AND (COALESCE(tf.role, '') = 'trash') = {})",
                trash as i32
            )
        } else {
            "MAX(m.date)".to_string()
        };
        let sql = format!(
            "SELECT {group}, {last} AS last FROM messages m JOIN folders f ON f.id = m.folder_id
             WHERE {} GROUP BY {group} ORDER BY last DESC LIMIT {} OFFSET {offset}",
            clauses.join(" AND "),
            limit + 1
        );
        let keys: Vec<String> = {
            let conn = self.conn();
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(values.iter()), |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let has_more = keys.len() > limit as usize;
        let mut threads = Vec::with_capacity(keys.len().min(limit as usize));
        for key in keys.into_iter().take(limit as usize) {
            let (id, messages) = if query.conversations {
                let messages = self.thread_messages(&key, trash)?;
                (if trash { format!("{TRASHED_THREAD}{key}") } else { key }, messages)
            } else {
                let messages = self.messages_by_ids(std::slice::from_ref(&key))?;
                (format!("m:{key}"), messages)
            };
            if let Some(summary) = summarize(&id, &messages) {
                threads.push(summary);
            }
        }
        Ok(ThreadPage { threads, next_cursor: has_more.then(|| (offset + limit).to_string()) })
    }

    pub fn get_thread(&self, thread_id: &str, conversations: bool) -> Result<ThreadDetail> {
        let messages = if let Some(message_id) = thread_id.strip_prefix("m:") {
            self.messages_by_ids(&[message_id.to_string()])?
        } else if let Some(trashed) = thread_id.strip_prefix(TRASHED_THREAD) {
            self.thread_messages(trashed, true)?
        } else {
            self.thread_messages(thread_id, false)?
        };
        let thread = summarize(thread_id, &messages).ok_or_else(|| Error::not_found("Conversation not found"))?;
        let messages = if conversations || thread_id.starts_with("m:") {
            messages
        } else {
            messages.into_iter().last().into_iter().collect()
        };
        Ok(ThreadDetail { thread, messages })
    }

    const MESSAGE_COLUMNS: &'static str =
        "m.id, m.thread_id, m.account_id, m.folder_id, m.from_json, m.to_json, m.cc_json,
        m.reply_to_json, m.subject, m.date, m.seen, m.flagged, m.answered, m.draft, m.snippet, m.body_html,
        m.body_text, m.has_remote, m.attachments_json, m.message_id, m.unsubscribe_json, m.bcc_json, m.keywords,
        m.brand_address, m.system_notice, NOT m.has_body";

    fn message_from_row(row: &Row<'_>) -> rusqlite::Result<Message> {
        Ok(Message {
            id: row.get(0)?,
            thread_id: row.get(1)?,
            account_id: row.get(2)?,
            folder_id: row.get(3)?,
            from: serde_json::from_str(&row.get::<_, String>(4)?)
                .unwrap_or(Address { name: None, email: String::new() }),
            to: from_json(&row.get::<_, String>(5)?),
            cc: from_json(&row.get::<_, String>(6)?),
            bcc: from_json(&row.get::<_, String>(21)?),
            reply_to: from_json(&row.get::<_, String>(7)?),
            subject: row.get(8)?,
            date: iso8601(row.get(9)?),
            flags: MessageFlags {
                seen: row.get(10)?,
                flagged: row.get(11)?,
                answered: row.get(12)?,
                draft: row.get(13)?,
            },
            snippet: row.get(14)?,
            body_html: row.get(15)?,
            body_text: row.get(16)?,
            has_remote_content: row.get(17)?,
            attachments: from_json(&row.get::<_, String>(18)?),
            unsubscribe: row.get::<_, Option<String>>(20)?.and_then(|text| serde_json::from_str(&text).ok()),
            keywords: assist::keywords_list(&row.get::<_, String>(22)?),
            picture_address: row.get(23)?,
            system_notice: row.get(24)?,
            body_missing: row.get(25)?,
        })
    }

    /// The messages of a conversation, oldest first, without duplicates of the same message
    /// in several folders: only those in the trash, or all but those.
    pub fn thread_messages(&self, thread_id: &str, trashed: bool) -> Result<Vec<Message>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM messages m JOIN folders f ON f.id = m.folder_id
             WHERE m.thread_id = ?1 AND (COALESCE(f.role, '') = 'trash') = ?2 ORDER BY m.date",
            Self::MESSAGE_COLUMNS
        ))?;
        let mut seen_ids = HashSet::new();
        let mut out = Vec::new();
        let mut rows = stmt.query(params![thread_id, trashed])?;
        while let Some(row) = rows.next()? {
            let message_id: Option<String> = row.get(19)?;
            if let Some(mid) = message_id
                && !seen_ids.insert(mid)
            {
                continue;
            }
            out.push(Self::message_from_row(row)?);
        }
        Ok(out)
    }

    pub fn messages_by_ids(&self, ids: &[String]) -> Result<Vec<Message>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {} FROM messages m WHERE m.id = ?1", Self::MESSAGE_COLUMNS))?;
        let mut out = Vec::new();
        for id in ids {
            if let Some(message) = stmt.query_row([id], Self::message_from_row).optional()? {
                out.push(message);
            }
        }
        Ok(out)
    }

    /// Message-ID and References of a stored message, for replying to it.
    pub fn threading_headers(&self, id: &str) -> Result<Option<(String, String)>> {
        let row: Option<(Option<String>, String)> = self
            .conn()
            .query_row("SELECT message_id, refs FROM messages WHERE id = ?1", [id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        Ok(row.and_then(|(message_id, refs)| message_id.map(|mid| (mid, refs))))
    }

    // -------------------------------------------------------------- identities

    /// Stored identities (not the accounts' own addresses), by account.
    pub fn identities(&self) -> Result<Vec<Identity>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT i.id, i.account_id, i.email, i.name, i.server_id IS NOT NULL FROM identities i
             JOIN accounts a ON a.id = i.account_id
             WHERE i.email != a.email COLLATE NOCASE ORDER BY a.created_at, i.email",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Identity {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    email: row.get(2)?,
                    name: row.get(3)?,
                    primary: false,
                    from_server: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Adds an address typed in by hand. Returns `None` when the account already has it.
    pub fn insert_identity(&self, account_id: &str, email: &str, name: &str) -> Result<Option<String>> {
        let id = uuid::Uuid::new_v4().to_string();
        let inserted = self.conn().execute(
            "INSERT OR IGNORE INTO identities (id, account_id, email, name) VALUES (?1, ?2, ?3, ?4)",
            params![id, account_id, email, name],
        )?;
        Ok((inserted > 0).then_some(id))
    }

    pub fn rename_identity(&self, id: &str, name: &str) -> Result<bool> {
        Ok(self.conn().execute("UPDATE identities SET name = ?1 WHERE id = ?2", params![name, id])? > 0)
    }

    /// Removes an address added by hand; the server's own ones stay.
    pub fn delete_identity(&self, id: &str) -> Result<bool> {
        Ok(self.conn().execute("DELETE FROM identities WHERE id = ?1 AND server_id IS NULL", [id])? > 0)
    }

    /// Makes the server's identities of an account match `found` (server id, email, name).
    /// An address that was added by hand becomes the server's; names typed here stay.
    pub fn replace_server_identities(&self, account_id: &str, found: &[(String, String, String)]) -> Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut changed = 0;
        for (server_id, email, name) in found {
            changed += tx.execute(
                "INSERT INTO identities (id, account_id, email, name, server_id) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (account_id, email) DO UPDATE SET server_id = excluded.server_id,
                    name = CASE WHEN identities.name = '' THEN excluded.name ELSE identities.name END
                 WHERE identities.server_id IS NOT excluded.server_id OR identities.name = ''",
                params![uuid::Uuid::new_v4().to_string(), account_id, email, name, server_id],
            )?;
        }
        let keep: Vec<&str> = found.iter().map(|(server_id, _, _)| server_id.as_str()).collect();
        let stale: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT id, server_id FROM identities WHERE account_id = ?1 AND server_id IS NOT NULL")?;
            let rows = stmt.query_map([account_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
            rows.filter_map(|row| row.ok())
                .filter(|(_, server_id)| !keep.contains(&server_id.as_str()))
                .map(|(id, _)| id)
                .collect()
        };
        for id in &stale {
            changed += tx.execute("DELETE FROM identities WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    // --------------------------------------------------------- blocked senders

    pub fn blocked_senders(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT entry FROM blocked_senders ORDER BY entry")?;
        let rows = stmt.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn block_sender(&self, entry: &str) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO blocked_senders (entry, created_at) VALUES (?1, ?2)",
            params![entry, crate::mime::now()],
        )?;
        Ok(())
    }

    pub fn unblock_sender(&self, entry: &str) -> Result<()> {
        self.conn().execute("DELETE FROM blocked_senders WHERE entry = ?1", [entry])?;
        Ok(())
    }

    // -------------------------------------------------------------- signatures

    pub fn signatures(&self) -> Result<Vec<Signature>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT id, email, name, html, for_new, for_replies FROM signatures ORDER BY email, created_at")?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Signature {
                    id: row.get(0)?,
                    email: row.get(1)?,
                    name: row.get(2)?,
                    html: row.get(3)?,
                    for_new: row.get(4)?,
                    for_replies: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Adds or updates a signature; being the default for new mail or replies moves over from
    /// the address's other signatures.
    pub fn save_signature(&self, signature: &Signature) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if signature.for_new {
            tx.execute("UPDATE signatures SET for_new = 0 WHERE email = ?1", [&signature.email])?;
        }
        if signature.for_replies {
            tx.execute("UPDATE signatures SET for_replies = 0 WHERE email = ?1", [&signature.email])?;
        }
        tx.execute(
            "INSERT INTO signatures (id, email, name, html, for_new, for_replies, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET email = excluded.email, name = excluded.name, html = excluded.html,
                for_new = excluded.for_new, for_replies = excluded.for_replies",
            params![
                signature.id,
                signature.email,
                signature.name,
                signature.html,
                signature.for_new,
                signature.for_replies,
                crate::mime::now()
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_signature(&self, id: &str) -> Result<bool> {
        Ok(self.conn().execute("DELETE FROM signatures WHERE id = ?1", [id])? > 0)
    }

    // ------------------------------------------------------------------ outbox

    /// Queues a message; `send_at` in Unix milliseconds.
    pub fn insert_outbox(&self, id: &str, account_id: &str, message_json: &str, send_at: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO outbox (id, account_id, message_json, send_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, account_id, message_json, send_at],
        )?;
        Ok(())
    }

    /// Removes a queued message and hands it over, once: to whoever sends it or undoes it first.
    pub fn take_outbox(&self, id: &str) -> Result<Option<(String, String)>> {
        Ok(self
            .conn()
            .query_row(
                "DELETE FROM outbox WHERE id = ?1 AND claimed_at IS NULL RETURNING account_id, message_json",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    /// Every queued message with its send time.
    pub fn outbox(&self) -> Result<Vec<(String, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, send_at FROM outbox ORDER BY send_at")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    // ---------------------------------------------------------------- contacts

    pub fn remember_contacts(&self, addresses: &[Address]) -> Result<()> {
        let conn = self.conn();
        for address in addresses.iter().filter(|a| !a.email.is_empty()) {
            conn.execute(
                "INSERT INTO contacts (email, name, times, last_used) VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT (email) DO UPDATE SET times = times + 1,
                    name = COALESCE(excluded.name, contacts.name), last_used = excluded.last_used",
                params![address.email, address.name, crate::mime::now()],
            )?;
        }
        Ok(())
    }

    pub fn search_contacts(&self, query: &str, exclude: &[String]) -> Result<Vec<Contact>> {
        let conn = self.conn();
        let pattern = format!("%{}%", like_escaped(query.trim()));
        let mut stmt = conn.prepare(
            "SELECT email, name, times, last_used FROM contacts
             WHERE email LIKE ?1 ESCAPE '\\' OR name LIKE ?1 ESCAPE '\\'
             ORDER BY times DESC, last_used DESC LIMIT 20",
        )?;
        let excluded: HashSet<String> = exclude.iter().map(|e| e.to_lowercase()).collect();
        let rows = stmt.query_map([pattern], |row| {
            Ok(Contact {
                email: row.get(0)?,
                name: row.get(1)?,
                times_contacted: row.get(2)?,
                last_used: Some(iso8601(row.get(3)?)),
            })
        })?;
        Ok(rows
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|c| !excluded.contains(&c.email.to_lowercase()))
            .take(8)
            .collect())
    }
}

fn summarize(id: &str, messages: &[Message]) -> Option<ThreadSummary> {
    let last = messages.last()?;
    let mut participants: Vec<Address> = Vec::new();
    let mut picture_addresses = std::collections::HashMap::new();
    // A sender counts as the server only when every one of its mails here is the server's notice.
    let mut notices = std::collections::HashMap::new();
    let mut picture_messages = std::collections::HashMap::new();
    let mut seen = HashSet::new();
    for message in messages {
        let notice = notices.entry(message.from.email.to_lowercase()).or_insert(true);
        *notice &= message.system_notice;
        // Oldest first, so each sender's newest mail stays.
        picture_messages.insert(message.from.email.to_lowercase(), message.id.clone());
        if seen.insert(message.from.email.to_lowercase()) {
            participants.push(message.from.clone());
            if let Some(picture) = &message.picture_address {
                picture_addresses.insert(message.from.email.to_lowercase(), picture.clone());
            }
        }
    }
    let mut accounts = HashSet::new();
    let account_ids =
        messages.iter().filter(|m| accounts.insert(m.account_id.as_str())).map(|m| m.account_id.clone()).collect();
    Some(ThreadSummary {
        id: id.to_string(),
        account_ids,
        subject: messages[0].subject.clone(),
        participants,
        picture_addresses,
        system_senders: {
            let mut senders: Vec<String> =
                notices.into_iter().filter(|(_, notice)| *notice).map(|(sender, _)| sender).collect();
            senders.sort();
            senders
        },
        picture_messages,
        snippet: last.snippet.clone(),
        last_date: last.date.clone(),
        message_count: messages.len() as u32,
        unread_count: messages.iter().filter(|m| !m.flags.seen).count() as u32,
        flagged: messages.iter().any(|m| m.flags.flagged),
        has_attachments: messages.iter().any(|m| !m.attachments.is_empty()),
        has_draft: messages.iter().any(|m| m.flags.draft),
        keywords: {
            let mut keywords: Vec<String> = messages.iter().flat_map(|m| m.keywords.iter().cloned()).collect();
            keywords.sort();
            keywords.dedup();
            keywords.truncate(30);
            keywords
        },
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mime::parse;

    #[cfg(unix)]
    #[test]
    fn the_mail_is_the_owners_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A database from before, readable by everyone.
        let path = data.join("uwumail.db");
        drop(Store::open(&path).unwrap());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let store = Store::open(&path).unwrap();
        store.set_sync_state("acc", "Email", Some("s1")).ok();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&path), 0o600);
        let wal = data.join("uwumail.db-wal");
        if wal.exists() {
            assert_eq!(mode(&wal), 0o600);
        }
    }

    #[test]
    fn the_addon_storage_table_is_dropped() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.conn();
        let tables: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'addon_storage'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(tables, 0);
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
    }

    #[test]
    fn synced_uids_and_references_are_taken_over_from_an_older_database() {
        let conn = Connection::open_in_memory().unwrap();
        let before = MIGRATIONS.iter().position(|m| m.contains("ADD COLUMN synced_uid")).unwrap();
        for migration in &MIGRATIONS[..before] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", before as i64).unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, name, email, display_name, color, auth, username, imap_host, imap_port,
                imap_security, smtp_host, smtp_port, smtp_security, created_at)
             VALUES ('acc', 'a', 'mini@example.com', '', 'pink', 'password', '', '', 0, 'tls', '', 0, 'tls', 0);
             INSERT INTO folders (id, account_id, path, name, uid_validity, uid_next) VALUES
                ('done', 'acc', 'A', 'A', 1, 10), ('first', 'acc', 'B', 'B', NULL, NULL);
             INSERT INTO messages (id, account_id, folder_id, uid, thread_id, subject, from_json, to_json, cc_json,
                reply_to_json, date, seen, flagged, answered, draft, snippet, size, has_body, has_remote,
                attachments_json, in_reply_to, refs)
             VALUES ('m', 'acc', 'done', 20, 't', '', '{}', '[]', '[]', '[]', 0, 0, 0, 0, 0, '', 0, 0, 0, '[]',
                'b@x', 'a@x b@x');",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        // The last finished sync counts, not the newest mail an interrupted one stored.
        assert_eq!(store.folder("done").unwrap().synced_uid, Some(9));
        assert_eq!(store.folder("first").unwrap().synced_uid, None);
        let conn = store.conn();
        let mut stmt = conn.prepare("SELECT reference FROM message_refs ORDER BY reference").unwrap();
        let refs: Vec<String> = stmt.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(refs, ["a@x", "b@x"]);
    }

    #[test]
    fn mailboxes_named_after_their_domain_are_called_by_their_address() {
        let conn = Connection::open_in_memory().unwrap();
        // The database as it was before the mailbox names.
        let before = MIGRATIONS.iter().position(|m| m.contains("UPDATE accounts SET name = email")).unwrap();
        for migration in &MIGRATIONS[..before] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", before as i64).unwrap();
        let insert = |id: &str, name: &str, email: &str| {
            conn.execute(
                "INSERT INTO accounts (id, name, email, display_name, color, auth, username, imap_host, imap_port,
                    imap_security, smtp_host, smtp_port, smtp_security, created_at)
                 VALUES (?1, ?2, ?3, '', 'pink', 'password', ?3, '', 0, 'tls', '', 0, 'tls', 0)",
                params![id, name, email],
            )
            .unwrap();
        };
        insert("a", "example.com", "mini@Example.com");
        insert("b", "Work", "leni@example.org");
        let store = Store::init(conn).unwrap();
        let names: Vec<(String, String)> = store.accounts().unwrap().into_iter().map(|a| (a.id, a.name)).collect();
        assert!(names.contains(&("a".into(), "mini@Example.com".into())), "{names:?}");
        assert!(names.contains(&("b".into(), "Work".into())), "a name of its own stays");
        assert!(store.set_account_name("b", "Arbeit").unwrap());
        assert_eq!(store.account("b").unwrap().name, "Arbeit");
        assert!(!store.set_account_name("gone", "x").unwrap());
    }

    pub(crate) fn store_with_account() -> (Store, String, String, String) {
        let store = Store::open_in_memory().unwrap();
        let account = AccountRecord {
            id: "acc".into(),
            name: "Test".into(),
            email: "mini@uwumail.example".into(),
            display_name: "Mini".into(),
            color: AccountColor::Pink,
            auth: AuthKind::Password,
            username: "mini@uwumail.example".into(),
            imap: ServerSettings { host: "imap.example".into(), port: 993, security: Security::Tls },
            smtp: ServerSettings { host: "smtp.example".into(), port: 465, security: Security::Tls },
            protocol: Protocol::Imap,
            jmap_url: None,
        };
        store.insert_account(&account).unwrap();
        let inbox = folder(&store, "INBOX", Some(FolderRole::Inbox), ".");
        let sent = folder(&store, "Sent", Some(FolderRole::Sent), ".");
        (store, "acc".into(), inbox, sent)
    }

    fn folder(store: &Store, path: &str, role: Option<FolderRole>, delimiter: &str) -> String {
        let name = path.rsplit(delimiter).next().unwrap_or(path);
        store
            .upsert_folder(
                "acc",
                &FolderInfo { path, name, role, delimiter: Some(delimiter), selectable: true, parent_ref: None },
            )
            .unwrap()
    }

    fn parent_names(store: &Store) -> Vec<(String, Option<String>)> {
        let folders = store.folders(Some("acc")).unwrap();
        let name_of = |id: &Option<String>| {
            id.as_ref().and_then(|id| folders.iter().find(|f| &f.id == id)).map(|f| f.path.clone())
        };
        let mut pairs: Vec<_> = folders.iter().map(|f| (f.path.clone(), name_of(&f.parent_id))).collect();
        pairs.sort();
        pairs
    }

    #[test]
    fn nests_folders_by_their_path() {
        let (store, _, _, _) = store_with_account();
        folder(&store, "Projekte", None, ".");
        folder(&store, "Projekte.UwUMail", None, ".");
        folder(&store, "Projekte.UwUMail.Bugs", None, ".");
        folder(&store, "INBOX.Rechnungen", None, ".");
        assert_eq!(
            parent_names(&store),
            vec![
                ("INBOX".into(), None),
                ("INBOX.Rechnungen".into(), Some("INBOX".into())),
                ("Projekte".into(), None),
                ("Projekte.UwUMail".into(), Some("Projekte".into())),
                ("Projekte.UwUMail.Bugs".into(), Some("Projekte.UwUMail".into())),
                ("Sent".into(), None),
            ]
        );
    }

    #[test]
    fn remembers_caldav_addresses_and_calendar_choices() {
        let (store, account, _, _) = store_with_account();
        assert_eq!(store.caldav_url(&account).unwrap(), None);
        store.set_caldav_url(&account, Some("https://dav.example.org/")).unwrap();
        assert_eq!(store.caldav_url(&account).unwrap().as_deref(), Some("https://dav.example.org/"));

        store.set_calendar_hidden(&account, "acc:/cal/a/", true).unwrap();
        store.set_default_calendar(&account, "acc:/cal/a/").unwrap();
        store.set_default_calendar(&account, "acc:/cal/b/").unwrap();
        let prefs = store.calendar_prefs(&account).unwrap();
        assert_eq!(prefs["acc:/cal/a/"], CalendarPrefs { hidden: true, is_default: false });
        assert_eq!(prefs["acc:/cal/b/"], CalendarPrefs { hidden: false, is_default: true });
        store.forget_calendar("acc:/cal/a/").unwrap();
        assert!(!store.calendar_prefs(&account).unwrap().contains_key("acc:/cal/a/"));
        store.delete_account(&account).unwrap();
        assert!(store.calendar_prefs(&account).unwrap().is_empty());
    }

    #[test]
    fn remembers_carddav_addresses_and_the_default_address_book() {
        let (store, account, _, _) = store_with_account();
        assert_eq!(store.carddav_url(&account).unwrap(), None);
        store.set_carddav_url(&account, Some("https://dav.example.org/")).unwrap();
        assert_eq!(store.carddav_url(&account).unwrap().as_deref(), Some("https://dav.example.org/"));

        assert_eq!(store.default_address_book(&account).unwrap(), None);
        store.set_default_address_book(&account, "acc:/ab/a/").unwrap();
        store.set_default_address_book(&account, "acc:/ab/b/").unwrap();
        assert_eq!(store.default_address_book(&account).unwrap().as_deref(), Some("acc:/ab/b/"));
        store.forget_address_book("acc:/ab/b/").unwrap();
        assert_eq!(store.default_address_book(&account).unwrap(), None);
        store.set_default_address_book(&account, "acc:/ab/a/").unwrap();
        store.delete_account(&account).unwrap();
        assert_eq!(store.default_address_book(&account).unwrap(), None);
    }

    #[test]
    fn renaming_a_folder_moves_the_folders_inside_along() {
        let (store, _, _, _) = store_with_account();
        let projects = folder(&store, "Projekte", None, ".");
        folder(&store, "Projekte.UwUMail", None, ".");
        folder(&store, "Projekte.UwUMail.Bugs", None, ".");
        // Only real children move, not a folder that merely starts with the same letters.
        folder(&store, "Projektewoche", None, ".");
        store.rename_folder(&projects, "Arbeit", "Arbeit").unwrap();
        assert_eq!(
            parent_names(&store),
            vec![
                ("Arbeit".into(), None),
                ("Arbeit.UwUMail".into(), Some("Arbeit".into())),
                ("Arbeit.UwUMail.Bugs".into(), Some("Arbeit.UwUMail".into())),
                ("INBOX".into(), None),
                ("Projektewoche".into(), None),
                ("Sent".into(), None),
            ]
        );
        store.delete_folder(&projects).unwrap();
        assert!(store.folder(&projects).is_err());
    }

    #[test]
    fn treats_an_inbox_namespace_as_top_level() {
        let store = Store::open_in_memory().unwrap();
        store
            .insert_account(&AccountRecord {
                id: "acc".into(),
                name: "Courier".into(),
                email: "a@b.example".into(),
                display_name: "A".into(),
                color: AccountColor::Pink,
                auth: AuthKind::Password,
                username: "a".into(),
                imap: ServerSettings { host: "h".into(), port: 993, security: Security::Tls },
                smtp: ServerSettings { host: "h".into(), port: 465, security: Security::Tls },
                protocol: Protocol::Imap,
                jmap_url: None,
            })
            .unwrap();
        folder(&store, "INBOX", Some(FolderRole::Inbox), ".");
        folder(&store, "INBOX.Sent", Some(FolderRole::Sent), ".");
        folder(&store, "INBOX.Kunden", None, ".");
        folder(&store, "INBOX.Kunden.Firma A", None, ".");
        assert_eq!(
            parent_names(&store),
            vec![
                ("INBOX".into(), None),
                ("INBOX.Kunden".into(), None),
                ("INBOX.Kunden.Firma A".into(), Some("INBOX.Kunden".into())),
                ("INBOX.Sent".into(), None),
            ]
        );
    }

    fn raw(id: &str, subject: &str, from: &str, reply_to: Option<&str>, body: &str, date: &str) -> Vec<u8> {
        let mut raw = format!(
            "From: {from}\r\nTo: mini@uwumail.example\r\nSubject: {subject}\r\nDate: {date}\r\nMessage-ID: <{id}>\r\n"
        );
        if let Some(parent) = reply_to {
            raw.push_str(&format!("In-Reply-To: <{parent}>\r\nReferences: <{parent}>\r\n"));
        }
        raw.push_str(&format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n"));
        raw.into_bytes()
    }

    fn insert(store: &Store, folder: &str, uid: u32, bytes: &[u8]) -> Option<String> {
        store
            .insert_message("acc", folder, uid, MessageFlags::default(), bytes.len() as u64, None, &parse(bytes))
            .unwrap()
    }

    #[test]
    fn a_contacts_mail_is_from_or_to_exactly_their_addresses() {
        let (store, _, inbox, sent) = store_with_account();
        let trash = folder(&store, "Trash", Some(FolderRole::Trash), ".");
        let junk = folder(&store, "Junk", Some(FolderRole::Junk), ".");
        let mail = |folder: &str, uid: u32, subject: &str, from: &str, to: &str| {
            let text = format!(
                "Message-ID: <{uid}@x>\r\nSubject: {subject}\r\nFrom: {from}\r\nTo: {to}\r\nDate: Mon, 14 Sep 2026 09:0{uid}:00 +0000\r\n\r\nHi\r\n"
            );
            insert(&store, folder, uid, text.as_bytes()).unwrap()
        };
        let me = "Mini <mini@example.org>";
        mail(&inbox, 1, "from her", "Leni <Leni@Example.com>", me);
        mail(&sent, 2, "to her", me, "Otto <otto@example.net>, leni@example.com");
        mail(&sent, 3, "copy to her\r\nCc: leni.work@example.com", me, "otto@example.net");
        // Not hers: an address that ends or starts like it, one in a name or in the text.
        mail(&inbox, 4, "someone else", "magdaleni@example.com", me);
        mail(&inbox, 5, "someone else", "leni@example.com.example.net", me);
        mail(&inbox, 6, "leni@example.com", "\"\\\"email\\\":\\\"leni@example.com\\\"\" <x@example.net>", me);
        mail(&trash, 7, "gone", "leni@example.com", me);
        mail(&junk, 8, "junk", "leni@example.com", me);

        let query = |addresses: &[&str]| ThreadQuery {
            view: MailboxView::Contact { addresses: addresses.iter().map(|a| a.to_string()).collect() },
            filter: ListFilter::All,
            search: None,
            conversations: false,
            account_ids: None,
            cursor: None,
            limit: 50,
            labels: Vec::new(),
            include_folder_ids: Vec::new(),
            show_reports: false,
        };
        let subjects = |page: ThreadPage| page.threads.into_iter().map(|t| t.subject).collect::<Vec<_>>();
        let list = |addresses: &[&str]| subjects(store.list_threads(&query(addresses)).unwrap());
        assert_eq!(list(&[" LENI@example.com ", "leni.work@example.com"]), ["copy to her", "to her", "from her"]);
        assert_eq!(list(&["leni.work@example.com"]), ["copy to her"]);
        assert!(list(&[]).is_empty() && list(&["", " "]).is_empty() && list(&["leni"]).is_empty());
    }

    #[test]
    fn labels_show_across_folders_and_filter_the_list() {
        let (store, _, inbox, sent) = store_with_account();
        let trash = folder(&store, "Trash", Some(FolderRole::Trash), ".");
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        let bill = insert(&store, &inbox, 1, &raw("r@x", "Rechnung", "Shop <shop@x.example>", None, "12 €", date));
        let sent_bill =
            insert(&store, &sent, 2, &raw("s@x", "Deine Rechnung", "Mini <mini@uwumail.example>", None, "", date));
        let gone = insert(&store, &trash, 3, &raw("t@x", "Alte Rechnung", "Shop <shop@x.example>", None, "", date));
        let other = insert(&store, &inbox, 4, &raw("o@x", "Hallo", "Leni <leni@x.example>", None, "", date));
        for id in [&bill, &sent_bill, &gone] {
            store.set_keywords(id.as_ref().unwrap(), &["rechnungen".into()]).unwrap();
        }
        store.set_keywords(other.as_ref().unwrap(), &["rechnungen-alt".into()]).unwrap();
        let label = LabelRef { keyword: "rechnungen".into(), account_ids: vec!["acc".into()] };
        let query = |view: MailboxView, labels: Vec<Vec<LabelRef>>| ThreadQuery {
            view,
            filter: ListFilter::All,
            search: None,
            conversations: false,
            account_ids: None,
            cursor: None,
            limit: 50,
            labels,
            include_folder_ids: Vec::new(),
            show_reports: false,
        };
        let subjects = |page: ThreadPage| page.threads.into_iter().map(|t| t.subject).collect::<Vec<_>>();

        // The label's view: every folder but trash, and only the whole keyword.
        let view = MailboxView::Label { keyword: "rechnungen".into(), account_ids: vec!["acc".into()] };
        let mut found = subjects(store.list_threads(&query(view, Vec::new())).unwrap());
        found.sort();
        assert_eq!(found, ["Deine Rechnung", "Rechnung"]);
        // Another mailbox's label of the same keyword is a different label.
        let elsewhere = MailboxView::Label { keyword: "rechnungen".into(), account_ids: vec!["other".into()] };
        assert!(store.list_threads(&query(elsewhere, Vec::new())).unwrap().threads.is_empty());

        // As a filter on the inbox.
        let inbox_view = MailboxView::Unified { role: UnifiedRole::Inbox };
        assert_eq!(
            subjects(store.list_threads(&query(inbox_view.clone(), vec![vec![label.clone()]])).unwrap()),
            ["Rechnung"]
        );
        assert!(store.list_threads(&query(inbox_view, vec![vec![label.clone()], vec![]])).unwrap().threads.is_empty());

        assert_eq!(store.label_counts(std::slice::from_ref(&label)).unwrap(), [LabelCount { total: 2, unread: 2 }]);
    }

    #[test]
    fn a_message_id_with_wildcards_joins_no_conversation() {
        let (store, _, inbox, _) = store_with_account();
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        let first = insert(&store, &inbox, 1, &raw("a@x", "Clip", "Leni <leni@x.example>", None, "", date)).unwrap();
        let reply =
            insert(&store, &inbox, 2, &raw("b@x", "Re: Clip", "Mia <mia@x.example>", Some("a@x"), "", date)).unwrap();
        let thread = |id: &str| store.messages_by_ids(&[id.to_string()]).unwrap().pop().unwrap().thread_id;
        assert_eq!(thread(&reply), thread(&first));
        for (uid, id) in [(3, "%"), (4, "_@x"), (5, "%@x")] {
            let odd = insert(&store, &inbox, uid, &raw(id, "Hallo", "Tom <tom@x.example>", None, "", date)).unwrap();
            assert_ne!(thread(&first), thread(&odd), "{id}");
            assert_eq!(thread(&reply), thread(&first), "{id}");
        }
    }

    #[test]
    fn contacts_search_takes_wildcards_literally() {
        let (store, _, inbox, _) = store_with_account();
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        insert(&store, &inbox, 1, &raw("a@x", "Hi", "Leni <leni@x.example>", None, "", date));
        insert(&store, &inbox, 2, &raw("b@x", "Hi", "Tom <to_m@x.example>", None, "", date));
        let found =
            |query: &str| store.search_contacts(query, &[]).unwrap().into_iter().map(|c| c.email).collect::<Vec<_>>();
        assert_eq!(found("o_m"), ["to_m@x.example"]);
        assert!(found("l_ni").is_empty());
        assert!(found("%").is_empty() && found("\\").is_empty());
        assert_eq!(found("leni").len(), 1);
    }

    #[test]
    fn a_label_keyword_is_one_word() {
        let (store, _, inbox, _) = store_with_account();
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        let id = insert(&store, &inbox, 1, &raw("a@x", "Hi", "Leni <leni@x.example>", None, "", date)).unwrap();
        store.set_keywords(&id, &["privat".into(), "rechnungen".into()]).unwrap();
        let count = |keyword: &str| {
            store.label_counts(&[LabelRef { keyword: keyword.into(), account_ids: vec!["acc".into()] }]).unwrap()[0]
                .total
        };
        assert_eq!(count("privat"), 1);
        assert_eq!(count("privat rechnungen"), 0);
        assert_eq!(count("priv"), 0);
    }

    #[test]
    fn a_removed_account_takes_its_label_notes_and_server_choice_along() {
        let (store, _, inbox, _) = store_with_account();
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        let id = insert(&store, &inbox, 1, &raw("a@x", "Hi", "Leni <leni@x.example>", None, "", date)).unwrap();
        store.learn_label_example(&id, &[1, 2], Some(("g1", true)), 1, 10).unwrap();
        store
            .insert_label_log(&crate::store::LabelLogRecord {
                id: "l1".into(),
                account_id: "acc".into(),
                message_id: id.clone(),
                label_id: "g1".into(),
                name: "R".into(),
                keyword: "r".into(),
                reason: String::new(),
                source: "rule".into(),
                code: "rule".into(),
                params: "{}".into(),
                provider_name: None,
                model: None,
                created_at: 1,
                undone: false,
            })
            .unwrap();
        store.set_assist_setting("serverAssist", Some("acc")).unwrap();
        store.keep_label_shot("g1", &id, true, "x.example", "Hi", "Hallo Mini", 1).unwrap();
        store.count_label_sender("g1", "leni@x.example").unwrap();
        // Taken off for a sender with no mail in this account: that choice isn't this account's.
        store.block_label_sender("g1", "tom@x.example").unwrap();
        // A sender who also wrote to another mailbox stays learned there.
        let other =
            AccountRecord { id: "other".into(), email: "mini@other.example".into(), ..store.account("acc").unwrap() };
        store.insert_account(&other).unwrap();
        let info = FolderInfo {
            path: "INBOX",
            name: "INBOX",
            role: Some(FolderRole::Inbox),
            delimiter: Some("."),
            selectable: true,
            parent_ref: None,
        };
        let other_inbox = store.upsert_folder("other", &info).unwrap();
        let bytes = raw("b@x", "Hi", "Ana <Ana@x.example>", None, "", date);
        store
            .insert_message("other", &other_inbox, 1, MessageFlags::default(), bytes.len() as u64, None, &parse(&bytes))
            .unwrap();
        store.count_label_sender("g1", "ana@x.example").unwrap();

        store.delete_account("acc").unwrap();
        assert!(store.label_log(None, 10).unwrap().is_empty());
        assert!(store.label_examples().unwrap().is_empty());
        assert_eq!(store.assist_setting("serverAssist").unwrap(), None);
        assert!(store.label_shots().unwrap().is_empty(), "its corrections go to no model any more");
        assert!(store.label_senders("leni@x.example").unwrap().is_empty());
        assert_eq!(store.label_senders("tom@x.example").unwrap().get("g1"), Some(&-1));
        assert_eq!(store.label_senders("ana@x.example").unwrap().get("g1"), Some(&1));
    }

    #[test]
    fn groups_replies_into_conversations_even_out_of_order() {
        let (store, _, inbox, sent) = store_with_account();
        // The reply arrives before the message it answers.
        insert(
            &store,
            &inbox,
            2,
            &raw("b@x", "Re: Clip", "Leni <leni@x.example>", Some("a@x"), "Genau!", "Mon, 14 Sep 2026 10:00:00 +0000"),
        );
        insert(
            &store,
            &sent,
            1,
            &raw(
                "a@x",
                "Clip",
                "Mini <mini@uwumail.example>",
                None,
                "Hast du den Clip gesehen?",
                "Mon, 14 Sep 2026 09:00:00 +0000",
            ),
        );

        let page = store
            .list_threads(&ThreadQuery {
                view: MailboxView::Unified { role: UnifiedRole::Inbox },
                filter: ListFilter::All,
                search: None,
                conversations: true,
                account_ids: None,
                cursor: None,
                limit: 50,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            })
            .unwrap();
        assert_eq!(page.threads.len(), 1);
        let thread = &page.threads[0];
        assert_eq!(thread.message_count, 2);
        assert_eq!(thread.subject, "Clip");
        assert_eq!(thread.unread_count, 2);

        let detail = store.get_thread(&thread.id, true).unwrap();
        assert_eq!(detail.messages[0].body_text.as_deref().map(str::trim), Some("Hast du den Clip gesehen?"));
    }

    #[test]
    fn report_mails_leave_lists_counts_and_mark_read_of_collecting_mailboxes() {
        use crate::reports::tests::{DMARC_XML, TLS_JSON, arf, gzip, mail, zip};
        let (store, account, inbox, _) = store_with_account();
        let samples = [
            mail(
                "Report domain: example.com Submitter: google.com Report-ID: 1",
                "application/zip",
                "google.com!example.com!1796428800!1796515199.zip",
                &zip("r.xml", DMARC_XML.as_bytes()),
            ),
            mail(
                "[Preview] Report Domain: example.com Submitter: protection.outlook.com Report-ID: <2>",
                "application/gzip",
                "protection.outlook.com!example.com!1796428800!1796515199.xml.gz",
                &gzip(DMARC_XML.as_bytes()),
            ),
            mail("Fwd: numbers", "application/gzip", "mimecast.org!example.com!1!2!3.xml.gz", b"x"),
            mail("Report Domain: example.com Submitter: Yahoo Report-ID: <3>", "text/plain", "notes.txt", b"x"),
            mail("TLS", "application/tlsrpt+gzip", "report.bin", &gzip(TLS_JSON.as_bytes())),
            mail("TLS 2", "application/octet-stream", "microsoft.com!example.com!1!2.json.gz", b"x"),
            arf(),
            mail("DMARC Failure Report for example.com", "text/plain", "a.txt", b"x"),
            // Not reports.
            mail("Quarterly report: domain sales", "application/zip", "report.zip", b"x"),
            mail("Wow!!! Great!!!", "image/jpeg", "photo.jpg", b"x"),
            raw("p@x", "Hallo", "Leni <leni@example.org>", None, "Hi", "Wed, 02 Dec 2026 11:00:00 +0000"),
        ];
        let mut reports = 0;
        for (uid, sample) in samples.iter().enumerate() {
            let id = insert(&store, &inbox, uid as u32 + 1, sample).unwrap();
            let message = store.messages_by_ids(&[id]).unwrap().pop().unwrap();
            let is_report = crate::reports::kind_of(&message.subject, &message.attachments).is_some();
            assert_eq!(is_report, uid < 8, "{}", message.subject);
            reports += usize::from(is_report);
        }
        let query = |show_reports: bool| ThreadQuery {
            view: MailboxView::Folder { account_id: account.clone(), folder_id: inbox.clone() },
            filter: ListFilter::All,
            search: None,
            conversations: false,
            account_ids: None,
            cursor: None,
            limit: 100,
            labels: Vec::new(),
            include_folder_ids: Vec::new(),
            show_reports,
        };
        let listed = |show: bool| store.list_threads(&query(show)).unwrap().threads.len();
        let inbox_counts = || {
            let folder = store.folders(Some(&account)).unwrap().into_iter().find(|f| f.id == inbox).unwrap();
            (folder.total, folder.unread)
        };
        let scope = MarkReadScope::View {
            view: MailboxView::Folder { account_id: account.clone(), folder_id: inbox.clone() },
            account_ids: None,
            include_folder_ids: Vec::new(),
        };
        let now = 1_796_947_200; // 10 Dec 2026
        let [asked] = store.report_accounts(now).unwrap().try_into().unwrap();
        assert_eq!((asked.separate, asked.recent, asked.inbox_folder_id.as_ref()), (None, 8, Some(&inbox)));
        assert!((asked.share - 8.0 / 11.0).abs() < 1e-9);

        // Not asked or said no: everything stays.
        assert_eq!(listed(false), samples.len());
        store.set_reports_separate(&account, false).unwrap();
        assert_eq!(listed(false), samples.len());
        assert_eq!(inbox_counts(), (11, 11));

        // Collected: the SQL leaves out exactly what `kind_of` calls a report.
        store.set_reports_separate(&account, true).unwrap();
        assert!(store.reports_separate(&account).unwrap());
        assert_eq!(listed(false), samples.len() - reports);
        assert_eq!(listed(true), samples.len());
        assert_eq!(inbox_counts(), (3, 3));
        assert_eq!(store.unread_ids(&scope).unwrap().len(), 3);
        let rows = store.report_rows(now - 30 * 24 * 60 * 60).unwrap();
        assert_eq!(rows.len(), reports);

        // What was read is kept, and goes with the mail.
        let parsed = crate::reports::parse(&samples[0]).unwrap();
        store.save_report(&rows[0].message_id, &account, Ok(&parsed), None).unwrap();
        store.save_report(&rows[1].message_id, &account, Err("broken zip"), Some(now)).unwrap();
        let rows = store.report_rows(0).unwrap();
        assert!(rows[0].json.is_some());
        assert_eq!((rows[1].error.as_deref(), rows[1].retry_at), (Some("broken zip"), Some(now)));
        store.delete_account(&account).unwrap();
        let left: i64 = store.conn().query_row("SELECT COUNT(*) FROM report_data", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
        assert!(!store.reports_separate(&account).unwrap());
    }

    #[test]
    fn grouped_senders_leave_the_inbox_for_their_groups_view() {
        let (store, account, inbox, sent) = store_with_account();
        let archive = folder(&store, "Archive", Some(FolderRole::Archive), ".");
        let trash = folder(&store, "Trash", Some(FolderRole::Trash), ".");
        let date = "Wed, 02 Dec 2026 11:00:00 +0000";
        let mails = [
            (&inbox, "alerts@monitoring.example"),
            (&inbox, "nas@eu.storage.example"),
            (&inbox, "ALERTS@Monitoring.example"),
            (&inbox, "leni@evil-storage.example"),
            (&inbox, "support@storage.example.org"),
            (&inbox, "tom@other.example"),
            (&archive, "alerts@monitoring.example"),
            (&trash, "alerts@monitoring.example"),
            (&sent, "nas@storage.example"),
        ];
        for (uid, (folder, from)) in mails.iter().enumerate() {
            insert(&store, folder, uid as u32 + 1, &raw(&format!("g{uid}@x"), "Status", from, None, "Hi", date));
        }
        let group = SenderGroup {
            id: String::new(),
            name: "Systeme".into(),
            icon: "server".into(),
            rules: vec!["alerts@monitoring.example".into(), "@storage.example".into()],
            unread: 0,
        };
        let id = store.save_sender_group(&group, 1).unwrap();
        let listed = |view: MailboxView| {
            let query = ThreadQuery {
                view,
                filter: ListFilter::All,
                search: None,
                conversations: false,
                account_ids: None,
                cursor: None,
                limit: 100,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            };
            let mut senders: Vec<String> = store
                .list_threads(&query)
                .unwrap()
                .threads
                .iter()
                .map(|t| t.participants[0].email.to_lowercase())
                .collect();
            senders.sort();
            senders
        };
        let inbox_view = MailboxView::Folder { account_id: account.clone(), folder_id: inbox.clone() };
        // The inbox keeps the look-alikes: another domain that merely ends the same, or goes on.
        assert_eq!(
            listed(inbox_view.clone()),
            ["leni@evil-storage.example", "support@storage.example.org", "tom@other.example"]
        );
        assert_eq!(listed(MailboxView::Unified { role: UnifiedRole::Unread }).len(), 3);
        // The group: the address in any case, the domain with its subdomains, also archived;
        // not trash or sent.
        assert_eq!(
            listed(MailboxView::Group { group_id: id.clone() }),
            [
                "alerts@monitoring.example",
                "alerts@monitoring.example",
                "alerts@monitoring.example",
                "nas@eu.storage.example"
            ]
        );
        // Other folders keep theirs.
        assert_eq!(listed(MailboxView::Folder { account_id: account.clone(), folder_id: archive.clone() }).len(), 1);

        let counts = |folder: &str| {
            let f = store.folders(Some(&account)).unwrap().into_iter().find(|f| f.id == folder).unwrap();
            (f.total, f.unread)
        };
        assert_eq!(counts(&inbox), (3, 3));
        assert_eq!(counts(&archive), (1, 1));
        assert_eq!(store.sender_groups().unwrap()[0].unread, 4);
        let scope = MarkReadScope::View { view: inbox_view, account_ids: None, include_folder_ids: Vec::new() };
        assert_eq!(store.unread_ids(&scope).unwrap().len(), 3);
        let group_scope = MarkReadScope::View {
            view: MailboxView::Group { group_id: id.clone() },
            account_ids: None,
            include_folder_ids: Vec::new(),
        };
        assert_eq!(store.unread_ids(&group_scope).unwrap().len(), 4);

        // A rule moves between groups; without rules or the group, the mail is back.
        let other = store
            .save_sender_group(&SenderGroup { name: "NAS".into(), rules: Vec::new(), ..group.clone() }, 2)
            .unwrap();
        store.add_group_rule(&other, "@storage.example").unwrap();
        let groups = store.sender_groups().unwrap();
        assert_eq!(groups[0].rules, ["alerts@monitoring.example"]);
        assert_eq!((groups[1].rules.len(), groups[1].unread), (1, 1));
        store.remove_group_rule(&other, "@storage.example").unwrap();
        assert_eq!(counts(&inbox), (4, 4));
        store.delete_sender_group(&id).unwrap();
        assert_eq!(counts(&inbox), (6, 6));
        let left: i64 =
            store.conn().query_row("SELECT COUNT(*) FROM sender_group_rules", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_conversation_sorts_by_its_newest_message_even_a_sent_reply() {
        let (store, _, inbox, sent) = store_with_account();
        insert(
            &store,
            &inbox,
            1,
            &raw("a@x", "Alt", "Leni <leni@x.example>", None, "?", "Mon, 14 Sep 2026 08:00:00 +0000"),
        );
        insert(
            &store,
            &inbox,
            2,
            &raw("b@x", "Neu", "Ben <ben@x.example>", None, "?", "Mon, 14 Sep 2026 09:00:00 +0000"),
        );
        // My reply to the older mail, from Sent: that conversation is now the newest.
        insert(
            &store,
            &sent,
            3,
            &raw("c@x", "Re: Alt", "Mini <mini@uwumail.example>", Some("a@x"), "!", "Mon, 14 Sep 2026 10:00:00 +0000"),
        );
        let page = store
            .list_threads(&ThreadQuery {
                view: MailboxView::Unified { role: UnifiedRole::Inbox },
                filter: ListFilter::All,
                search: None,
                conversations: true,
                account_ids: None,
                cursor: None,
                limit: 50,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            })
            .unwrap();
        let order: Vec<_> = page.threads.iter().map(|t| t.subject.as_str()).collect();
        assert_eq!(order, ["Alt", "Neu"]);
    }

    #[test]
    fn keeps_the_blind_copies_of_sent_mail() {
        let (store, _, _, sent) = store_with_account();
        let bytes =
            b"From: Mini <mini@uwumail.example>\r\nTo: leni@x.example\r\nBcc: Ben <ben@y.example>, chef@z.example\r\n\
Reply-To: antwort@uwumail.example\r\nSubject: Geheim\r\nDate: Mon, 14 Sep 2026 09:00:00 +0000\r\nMessage-ID: <bcc@x>\r\n\
Content-Type: text/plain; charset=utf-8\r\n\r\nPsst\r\n";
        insert(&store, &sent, 1, bytes);
        let page = store
            .list_threads(&ThreadQuery {
                view: MailboxView::Unified { role: UnifiedRole::Sent },
                filter: ListFilter::All,
                search: None,
                conversations: true,
                account_ids: None,
                cursor: None,
                limit: 50,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            })
            .unwrap();
        let detail = store.get_thread(&page.threads[0].id, true).unwrap();
        let message = &detail.messages[0];
        let bcc: Vec<_> = message.bcc.iter().map(|a| (a.name.as_deref(), a.email.as_str())).collect();
        assert_eq!(bcc, vec![(Some("Ben"), "ben@y.example"), (None, "chef@z.example")]);
        assert_eq!(message.reply_to[0].email, "antwort@uwumail.example");
        let json = serde_json::to_value(message).unwrap();
        assert_eq!(json["bcc"][0]["email"], "ben@y.example");
    }

    #[test]
    fn the_trash_shows_the_trashed_part_of_a_conversation() {
        let (store, _, inbox, sent) = store_with_account();
        let trash = folder(&store, "Trash", Some(FolderRole::Trash), ".");
        insert(
            &store,
            &sent,
            1,
            &raw(
                "a@x",
                "Clip",
                "Mini <mini@uwumail.example>",
                None,
                "Hast du ihn gesehen?",
                "Mon, 14 Sep 2026 09:00:00 +0000",
            ),
        );
        let reply = insert(
            &store,
            &inbox,
            2,
            &raw("b@x", "Re: Clip", "Leni <leni@x.example>", Some("a@x"), "Genau!", "Mon, 14 Sep 2026 10:00:00 +0000"),
        )
        .unwrap();
        store.move_local(std::slice::from_ref(&reply), &trash).unwrap();

        let list = |folder_id: &str| {
            store
                .list_threads(&ThreadQuery {
                    view: MailboxView::Folder { account_id: "acc".into(), folder_id: folder_id.into() },
                    filter: ListFilter::All,
                    search: None,
                    conversations: true,
                    account_ids: None,
                    cursor: None,
                    limit: 50,
                    labels: Vec::new(),
                    include_folder_ids: Vec::new(),
                    show_reports: false,
                })
                .unwrap()
                .threads
        };
        // What's left of the conversation doesn't show the trashed reply.
        let kept = list(&sent);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].message_count, 1);
        assert_eq!(store.get_thread(&kept[0].id, true).unwrap().messages.len(), 1);

        // The trash shows just the reply, and opens just the reply.
        let trashed = list(&trash);
        assert_eq!(trashed.len(), 1);
        assert_eq!(trashed[0].message_count, 1);
        assert_ne!(trashed[0].id, kept[0].id);
        let detail = store.get_thread(&trashed[0].id, true).unwrap();
        assert_eq!(detail.thread.subject, "Re: Clip");
        assert_eq!(detail.messages.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [reply.as_str()]);
    }

    #[test]
    fn duplicate_uids_are_ignored() {
        let (store, _, inbox, _) = store_with_account();
        let bytes = raw("a@x", "Hi", "leni@x.example", None, "Hallo", "Mon, 14 Sep 2026 09:00:00 +0000");
        assert!(insert(&store, &inbox, 1, &bytes).is_some());
        assert!(insert(&store, &inbox, 1, &bytes).is_none());
    }

    #[test]
    fn search_operators_narrow_the_list() {
        let (store, _, inbox, _) = store_with_account();
        let bill = insert(
            &store,
            &inbox,
            1,
            &raw("a@x", "Rechnung Mai", "Shop <shop@x.example>", None, "Anbei", "Thu, 10 Sep 2026 12:00:00 +0000"),
        )
        .unwrap();
        insert(
            &store,
            &inbox,
            2,
            &raw(
                "b@x",
                "Spieleabend",
                "Noah <noah@x.example>",
                None,
                "Rechnung folgt",
                "Sun, 20 Sep 2026 12:00:00 +0000",
            ),
        );
        store
            .apply_flag_change(std::slice::from_ref(&bill), FlagChange { seen: Some(true), flagged: Some(true) })
            .unwrap();

        let subjects = |text: &str| -> Vec<String> {
            store
                .list_threads(&ThreadQuery {
                    view: MailboxView::Unified { role: UnifiedRole::Inbox },
                    filter: ListFilter::All,
                    search: Some(text.into()),
                    conversations: false,
                    account_ids: None,
                    cursor: None,
                    limit: 50,
                    labels: Vec::new(),
                    include_folder_ids: Vec::new(),
                    show_reports: false,
                })
                .unwrap()
                .threads
                .into_iter()
                .map(|t| t.subject)
                .collect()
        };
        assert_eq!(subjects("rechnung").len(), 2);
        assert_eq!(subjects("rechnung from:shop"), vec!["Rechnung Mai"]);
        assert_eq!(subjects("from:noah@x.example"), vec!["Spieleabend"]);
        assert_eq!(subjects("subject:rechnung"), vec!["Rechnung Mai"]);
        assert_eq!(subjects("to:mini"), subjects("rechnung"));
        assert_eq!(subjects("is:unread"), vec!["Spieleabend"]);
        assert_eq!(subjects("is:flagged"), vec!["Rechnung Mai"]);
        assert!(subjects("has:attachment").is_empty());
        assert_eq!(subjects("after:2026-09-15"), vec!["Spieleabend"]);
        assert_eq!(subjects("before:2026-09-15 rechnung"), vec!["Rechnung Mai"]);
        assert_eq!(subjects("\"rechnung folgt\""), vec!["Spieleabend"]);
        assert!(subjects("\"folgt rechnung\"").is_empty());
    }

    #[test]
    fn full_text_search_finds_body_words_with_prefixes() {
        let (store, _, inbox, _) = store_with_account();
        insert(
            &store,
            &inbox,
            1,
            &raw(
                "a@x",
                "Spieleabend",
                "noah@x.example",
                None,
                "Ich bring Snacks mit",
                "Mon, 14 Sep 2026 09:00:00 +0000",
            ),
        );
        insert(
            &store,
            &inbox,
            2,
            &raw("b@x", "Rechnung", "bank@x.example", None, "Dein Kontoauszug", "Mon, 14 Sep 2026 08:00:00 +0000"),
        );

        let query = |text: &str| {
            store
                .list_threads(&ThreadQuery {
                    view: MailboxView::Unified { role: UnifiedRole::Inbox },
                    filter: ListFilter::All,
                    search: Some(text.into()),
                    conversations: false,
                    account_ids: None,
                    cursor: None,
                    limit: 50,
                    labels: Vec::new(),
                    include_folder_ids: Vec::new(),
                    show_reports: false,
                })
                .unwrap()
                .threads
        };
        assert_eq!(query("snack").len(), 1);
        assert_eq!(query("konto").first().map(|t| t.subject.as_str()), Some("Rechnung"));
        assert!(query("\"unbalanced").is_empty());

        // The text inside a winmail.dat, and the links inside Safe Links.
        let tnef = uwumail_tnef::builder::mime_with_winmail(
            crate::tnef::tests::HEADERS,
            Some(""),
            &crate::tnef::tests::note(),
        );
        insert(&store, &inbox, 3, &tnef);
        assert_eq!(query("bericht").first().map(|t| t.subject.as_str()), Some("Umzug"));
        let safe = raw(
            "c@x",
            "Clip",
            "leni@x.example",
            None,
            "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwanders.example%2Fclip&amp;data=05",
            "Mon, 14 Sep 2026 07:00:00 +0000",
        );
        insert(&store, &inbox, 4, &safe);
        assert_eq!(query("wanders").first().map(|t| t.subject.as_str()), Some("Clip"));
    }

    #[test]
    fn unified_views_can_leave_out_mailboxes() {
        let (store, _, inbox, _) = store_with_account();
        store
            .insert_account(&AccountRecord {
                id: "biz".into(),
                name: "Studio".into(),
                email: "mini@studio.example".into(),
                display_name: "Mini".into(),
                color: AccountColor::Violet,
                auth: AuthKind::Password,
                username: "mini@studio.example".into(),
                imap: ServerSettings { host: "imap.example".into(), port: 993, security: Security::Tls },
                smtp: ServerSettings { host: "smtp.example".into(), port: 465, security: Security::Tls },
                protocol: Protocol::Imap,
                jmap_url: None,
            })
            .unwrap();
        let studio_inbox = store
            .upsert_folder(
                "biz",
                &FolderInfo {
                    path: "INBOX",
                    name: "INBOX",
                    role: Some(FolderRole::Inbox),
                    delimiter: Some("."),
                    selectable: true,
                    parent_ref: None,
                },
            )
            .unwrap();
        insert(
            &store,
            &inbox,
            1,
            &raw("a@x", "Spieleabend", "noah@x.example", None, "Freitag?", "Mon, 14 Sep 2026 09:00:00 +0000"),
        );
        let offer = raw("b@x", "Angebot", "emma@x.example", None, "Freitag passt", "Mon, 14 Sep 2026 10:00:00 +0000");
        store
            .insert_message("biz", &studio_inbox, 1, MessageFlags::default(), offer.len() as u64, None, &parse(&offer))
            .unwrap();

        let subjects = |account_ids: Option<Vec<String>>, search: Option<&str>| -> Vec<String> {
            let query = ThreadQuery {
                view: MailboxView::Unified { role: UnifiedRole::Inbox },
                filter: ListFilter::All,
                search: search.map(Into::into),
                conversations: true,
                account_ids,
                cursor: None,
                limit: 50,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            };
            store.list_threads(&query).unwrap().threads.into_iter().map(|t| t.subject).collect()
        };
        assert_eq!(subjects(None, None), vec!["Angebot", "Spieleabend"]);
        assert_eq!(subjects(Some(vec!["biz".into()]), None), vec!["Angebot"]);
        assert_eq!(subjects(Some(vec!["acc".into()]), Some("freitag")), vec!["Spieleabend"]);
        // A workspace without mailboxes shows nothing rather than everything.
        assert!(subjects(Some(Vec::new()), None).is_empty());
    }

    #[test]
    fn unified_inbox_takes_in_extra_folders_and_marks_all_read() {
        let (store, _, inbox, _) = store_with_account();
        let sorted = folder(&store, "Newsletters", None, ".");
        let other = folder(&store, "Projects", None, ".");
        let trash = folder(&store, "Trash", Some(FolderRole::Trash), ".");
        let mail = |id: &str, subject: &str, hour: u32| {
            raw(id, subject, "noah@x.example", None, "Hallo", &format!("Mon, 14 Sep 2026 {hour:02}:00:00 +0000"))
        };
        insert(&store, &inbox, 1, &mail("a@x", "Inbox", 9)).unwrap();
        let news = insert(&store, &sorted, 1, &mail("b@x", "News", 10)).unwrap();
        insert(&store, &other, 1, &mail("c@x", "Elsewhere", 11)).unwrap();
        insert(&store, &trash, 1, &mail("d@x", "Gone", 12)).unwrap();

        let query = |role: UnifiedRole, include: Vec<String>| ThreadQuery {
            view: MailboxView::Unified { role },
            filter: ListFilter::All,
            search: None,
            conversations: false,
            account_ids: None,
            cursor: None,
            limit: 50,
            labels: Vec::new(),
            include_folder_ids: include,
            show_reports: false,
        };
        let subjects = |query: ThreadQuery| -> Vec<String> {
            store.list_threads(&query).unwrap().threads.into_iter().map(|t| t.subject).collect()
        };
        assert_eq!(subjects(query(UnifiedRole::Inbox, Vec::new())), vec!["Inbox"]);
        assert_eq!(subjects(query(UnifiedRole::Inbox, vec![sorted.clone()])), vec!["News", "Inbox"]);
        // Only the inbox views take them in.
        assert!(subjects(query(UnifiedRole::Sent, vec![sorted.clone()])).is_empty());

        // Marking the unified inbox read covers the extra folder, nothing else.
        let scope = |include: Vec<String>, account_ids: Option<Vec<String>>| MarkReadScope::View {
            view: MailboxView::Unified { role: UnifiedRole::Unread },
            account_ids,
            include_folder_ids: include,
        };
        assert_eq!(store.unread_ids(&scope(vec![sorted.clone()], None)).unwrap().len(), 2);
        assert!(store.unread_ids(&scope(vec![sorted.clone()], Some(Vec::new()))).unwrap().is_empty());
        assert!(store.unread_ids(&scope(Vec::new(), Some(vec!["other".into()]))).unwrap().is_empty());
        // A whole mailbox: every folder but trash and junk.
        let whole = store.unread_ids(&MarkReadScope::Account { account_id: "acc".into() }).unwrap();
        assert_eq!(whole.len(), 3);

        store.apply_flag_change(std::slice::from_ref(&news), FlagChange { seen: Some(true), flagged: None }).unwrap();
        assert_eq!(subjects(query(UnifiedRole::Unread, vec![sorted.clone()])), vec!["Inbox"]);
        assert_eq!(store.unread_ids(&scope(vec![sorted], None)).unwrap().len(), 1);
    }

    #[test]
    fn flags_moves_and_deletes_update_the_cache() {
        let (store, _, inbox, _) = store_with_account();
        let archive = folder(&store, "Archive", Some(FolderRole::Archive), ".");
        let id = insert(
            &store,
            &inbox,
            7,
            &raw("a@x", "Hi", "leni@x.example", None, "Hallo", "Mon, 14 Sep 2026 09:00:00 +0000"),
        )
        .unwrap();

        store
            .apply_flag_change(std::slice::from_ref(&id), FlagChange { seen: Some(true), flagged: Some(true) })
            .unwrap();
        let folders = store.folders(Some("acc")).unwrap();
        assert_eq!(folders.iter().find(|f| f.id == inbox).unwrap().unread, 0);

        store.move_local(std::slice::from_ref(&id), &archive).unwrap();
        // When the archive syncs, the placeholder takes the real uid instead of duplicating.
        let bytes = raw("a@x", "Hi", "leni@x.example", None, "Hallo", "Mon, 14 Sep 2026 09:00:00 +0000");
        assert!(insert(&store, &archive, 3, &bytes).is_none());
        assert!(store.id_by_uid(&archive, 3).unwrap().is_some());

        assert_eq!(store.delete_uids(&archive, &[3]).unwrap(), 1);
        assert!(store.messages_by_ids(&[id]).unwrap().is_empty());
    }

    #[test]
    fn quick_moves_into_one_folder_get_their_own_placeholders() {
        let (store, _, inbox, _) = store_with_account();
        let archive = folder(&store, "Archive", Some(FolderRole::Archive), ".");
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        let ids: Vec<String> = (1..=3)
            .map(|uid| insert(&store, &inbox, uid, &raw(&format!("{uid}@x"), "Hi", "leni@x.example", None, "", date)))
            .map(Option::unwrap)
            .collect();
        // Pressing archive twice within a second, then a batch.
        store.move_local(&ids[..1], &archive).unwrap();
        store.move_local(&ids[1..2], &archive).unwrap();
        store.move_local(&ids[..2], &inbox).unwrap();
        store.move_local(&ids, &archive).unwrap();
        let locations = store.locations(&ids).unwrap();
        assert!(locations.iter().all(|l| l.folder_id == archive && l.uid < 0));
        let uids: HashSet<i64> = locations.iter().map(|l| l.uid).collect();
        assert_eq!(uids.len(), 3);
    }

    #[test]
    fn a_failed_server_move_puts_the_mail_back() {
        let (store, _, inbox, _) = store_with_account();
        let archive = folder(&store, "Archive", Some(FolderRole::Archive), ".");
        let date = "Mon, 14 Sep 2026 09:00:00 +0000";
        let a = insert(&store, &inbox, 7, &raw("a@x", "Hi", "leni@x.example", None, "", date)).unwrap();
        let b = insert(&store, &inbox, 8, &raw("b@x", "Hi", "leni@x.example", None, "", date)).unwrap();
        let before = store.locations(&[a.clone(), b.clone()]).unwrap();
        store.move_local(&[a.clone(), b.clone()], &archive).unwrap();
        // Meanwhile the inbox synced b again, as the server still has it there.
        let again = insert(&store, &inbox, 8, &raw("b@x", "Hi", "leni@x.example", None, "", date)).unwrap();

        store.restore_locations(&before).unwrap();
        let a_now = store.locations(std::slice::from_ref(&a)).unwrap().pop().unwrap();
        assert_eq!((a_now.folder_id.as_str(), a_now.uid), (inbox.as_str(), 7));
        assert!(store.locations(std::slice::from_ref(&b)).unwrap().is_empty(), "no ghost left in the archive");
        assert_eq!(store.id_by_uid(&inbox, 8).unwrap(), Some(again));
    }

    #[test]
    fn placeholders_without_a_message_id_go_once_the_target_synced() {
        let (store, _, inbox, _) = store_with_account();
        let archive = folder(&store, "Archive", Some(FolderRole::Archive), ".");
        let bytes = b"From: leni@x.example\r\nSubject: No id\r\n\r\nHallo\r\n";
        let id = insert(&store, &inbox, 7, bytes).unwrap();
        let with_id = insert(&store, &inbox, 8, &raw("w@x", "Hi", "leni@x.example", None, "", "")).unwrap();
        store.move_local(&[id.clone(), with_id.clone()], &archive).unwrap();
        // Without a Message-ID the server copy can't take over the placeholder.
        let copy = insert(&store, &archive, 3, bytes).unwrap();

        let now = crate::mime::now();
        assert_eq!(store.delete_stale_placeholders(&archive, now - 300).unwrap(), 0, "a fresh move stays");
        assert_eq!(store.delete_stale_placeholders(&archive, now + 1).unwrap(), 1);
        assert!(store.locations(std::slice::from_ref(&id)).unwrap().is_empty());
        assert_eq!(store.id_by_uid(&archive, 3).unwrap(), Some(copy));
        assert_eq!(store.locations(&[with_id]).unwrap().len(), 1, "a placeholder with a Message-ID waits");
    }

    #[test]
    fn keeps_jmap_emails_by_server_id() {
        let (store, _, inbox, _) = store_with_account();
        let mailbox = |path: &str, parent_ref: Option<&str>| {
            store
                .upsert_folder(
                    "acc",
                    &FolderInfo { path, name: path, role: None, delimiter: None, selectable: true, parent_ref },
                )
                .unwrap()
        };
        let projects = mailbox("m1", None);
        let bugs = mailbox("m2", Some("m1"));
        let folders = store.folders(Some("acc")).unwrap();
        assert_eq!(folders.iter().find(|f| f.id == bugs).unwrap().parent_id.as_deref(), Some(projects.as_str()));

        let bytes = raw("a@x", "Hi", "leni@x.example", None, "Hallo", "Mon, 14 Sep 2026 09:00:00 +0000");
        let flags = MessageFlags { seen: true, ..MessageFlags::default() };
        let insert = |remote_id: &str| {
            store.insert_jmap_message("acc", &inbox, remote_id, "blob-1", flags, 42, None, &parse(&bytes)).unwrap()
        };
        let id = insert("e1").unwrap();
        assert!(insert("e1").is_none(), "the same server id is stored once");

        let known = store.remote_messages("acc").unwrap();
        assert_eq!(known["e1"].id, id);
        assert!(known["e1"].flags.seen);
        let location = store.locations(std::slice::from_ref(&id)).unwrap().pop().unwrap();
        assert_eq!((location.remote_id.as_deref(), location.blob_id.as_deref()), (Some("e1"), Some("blob-1")));

        assert!(store.update_remote_message(&id, &bugs, MessageFlags::default()).unwrap());
        assert!(!store.update_remote_message(&id, &bugs, MessageFlags::default()).unwrap());
        assert_eq!(store.messages_by_ids(std::slice::from_ref(&id)).unwrap()[0].folder_id, bugs);

        store.set_sync_state("acc", "Email", Some("s1")).unwrap();
        assert_eq!(store.sync_state("acc", "Email").unwrap().as_deref(), Some("s1"));
        store.clear_account_mail("acc").unwrap();
        assert!(store.sync_state("acc", "Email").unwrap().is_none());
        assert!(store.folders(Some("acc")).unwrap().is_empty());
    }

    #[test]
    fn contacts_are_learned_from_mail() {
        let (store, _, inbox, _) = store_with_account();
        insert(
            &store,
            &inbox,
            1,
            &raw("a@x", "Hi", "Leni Wanders <leni@x.example>", None, "Hallo", "Mon, 14 Sep 2026 09:00:00 +0000"),
        );
        let contacts = store.search_contacts("len", &["mini@uwumail.example".into()]).unwrap();
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].name.as_deref(), Some("Leni Wanders"));
    }

    #[test]
    fn keeps_hand_made_and_server_identities_apart() {
        let (store, account, _, _) = store_with_account();
        assert!(store.insert_identity(&account, "hallo@uwumail.example", "Mini vom Studio").unwrap().is_some());
        assert!(store.insert_identity(&account, "HALLO@uwumail.example", "doppelt").unwrap().is_none());
        // The own address never shows up twice.
        store.insert_identity(&account, "mini@uwumail.example", "Mini").unwrap();
        assert_eq!(store.identities().unwrap().len(), 1);

        let server = |list: &[(&str, &str, &str)]| -> Vec<(String, String, String)> {
            list.iter().map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())).collect()
        };
        store
            .replace_server_identities(
                &account,
                &server(&[("s1", "hallo@uwumail.example", "Server"), ("s2", "news@uwumail.example", "News")]),
            )
            .unwrap();
        let identities = store.identities().unwrap();
        let hallo = identities.iter().find(|i| i.email == "hallo@uwumail.example").unwrap();
        assert!(hallo.from_server, "the server now manages the address typed in before");
        assert_eq!(hallo.name, "Mini vom Studio", "but the name typed here stays");
        assert!(!store.delete_identity(&hallo.id).unwrap(), "server identities can't be removed here");

        store.replace_server_identities(&account, &server(&[("s1", "hallo@uwumail.example", "Server")])).unwrap();
        assert!(store.identities().unwrap().iter().all(|i| i.email != "news@uwumail.example"));
    }

    #[test]
    fn one_default_signature_per_address() {
        let store = Store::open_in_memory().unwrap();
        let signature = |id: &str, email: &str, for_new: bool, for_replies: bool| Signature {
            id: id.into(),
            email: email.into(),
            name: id.into(),
            html: format!("<p>{id}</p>"),
            for_new,
            for_replies,
        };
        store.save_signature(&signature("lang", "mini@uwumail.example", true, true)).unwrap();
        store.save_signature(&signature("studio", "hallo@uwumail.example", true, false)).unwrap();
        store.save_signature(&signature("kurz", "MINI@uwumail.example", false, true)).unwrap();
        let all = store.signatures().unwrap();
        let get = |id: &str| all.iter().find(|s| s.id == id).unwrap().clone();
        assert!(get("lang").for_new && !get("lang").for_replies, "replies moved to the short one");
        assert!(get("kurz").for_replies);
        assert!(get("studio").for_new, "other addresses keep their defaults");

        store.save_signature(&Signature { html: "<p>Neu</p>".into(), ..get("lang") }).unwrap();
        assert_eq!(store.signatures().unwrap().len(), 3, "saving again updates");
        assert!(store.delete_signature("kurz").unwrap());
        assert_eq!(store.signatures().unwrap().len(), 2);
    }

    #[test]
    fn a_queued_message_is_taken_only_once() {
        let (store, account, _, _) = store_with_account();
        store.insert_outbox("q1", &account, "{}", 1_000).unwrap();
        store.insert_outbox("q2", &account, "{}", 500).unwrap();
        assert_eq!(store.outbox().unwrap(), vec![("q2".to_string(), 500), ("q1".to_string(), 1_000)]);
        assert_eq!(store.take_outbox("q1").unwrap(), Some((account.clone(), "{}".to_string())));
        assert_eq!(store.take_outbox("q1").unwrap(), None, "undo and sending can never both get it");
        store.delete_account(&account).unwrap();
        assert!(store.outbox().unwrap().is_empty(), "removing the mailbox empties its outbox");
    }
}
