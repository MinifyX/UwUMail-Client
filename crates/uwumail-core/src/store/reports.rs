//! Report mails (`crate::reports`): which mailboxes collect them in the report overview instead
//! of their lists (asked once per mailbox, kept on this device), and what was read from them.

use rusqlite::{OptionalExtension, params};

use super::Store;
use crate::error::Result;
use crate::model::{Attachment, ReportAccount};
use crate::reports::{Parsed, SQL_MATCH};

/// The migration of this feature, appended to `MIGRATIONS`.
pub(super) const MIGRATION: &str = r#"
-- Whether a mailbox's DMARC/TLS reports go to the report overview instead of its lists (1), stay
-- (0); no row: not asked yet.
CREATE TABLE report_accounts (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    separate INTEGER NOT NULL
);
-- What was read from a report mail; `error` when it couldn't be, `retry_at` when that may pass
-- (a failed download), else it isn't tried again.
CREATE TABLE report_data (
    message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    account_id TEXT NOT NULL,
    kind TEXT,
    domain TEXT,
    org TEXT,
    begin INTEGER,
    end INTEGER,
    json TEXT,
    error TEXT,
    retry_at INTEGER
);
"#;

/// Leaves out the report mails of mailboxes that collect them in the overview; over `messages m`.
pub(super) fn hidden_clause() -> String {
    format!("NOT (m.account_id IN (SELECT account_id FROM report_accounts WHERE separate = 1) AND {SQL_MATCH})")
}

/// A report mail of a collecting mailbox, with what was read from it so far.
pub struct ReportRow {
    pub message_id: String,
    pub account_id: String,
    pub subject: String,
    pub attachments: Vec<Attachment>,
    /// Unix seconds.
    pub date: i64,
    pub size: u64,
    pub json: Option<String>,
    pub error: Option<String>,
    pub retry_at: Option<i64>,
}

/// Far more report mails than real senders send in 400 days (a few a day per reporter).
const MAX_REPORT_ROWS: u32 = 5_000;

impl Store {
    /// Every mailbox with its choice and how many reports its inbox got in the 30 days to `now`.
    pub fn report_accounts(&self, now: i64) -> Result<Vec<ReportAccount>> {
        let since = now - 30 * 24 * 60 * 60;
        let sql = format!(
            "WITH a AS (
                SELECT a.id, r.separate,
                       (SELECT id FROM folders WHERE account_id = a.id AND role = 'inbox' ORDER BY path LIMIT 1) AS inbox
                FROM accounts a LEFT JOIN report_accounts r ON r.account_id = a.id
             )
             SELECT a.id, a.separate, a.inbox,
                    (SELECT COUNT(*) FROM messages m WHERE m.folder_id = a.inbox AND m.date >= ?1 AND {SQL_MATCH}),
                    (SELECT COUNT(*) FROM messages m WHERE m.folder_id = a.inbox AND m.date >= ?1)
             FROM a ORDER BY a.id"
        );
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([since], |row| {
            let recent: u32 = row.get(3)?;
            let all: u32 = row.get(4)?;
            Ok(ReportAccount {
                account_id: row.get(0)?,
                separate: row.get::<_, Option<bool>>(1)?,
                recent,
                share: if all == 0 { 0.0 } else { f64::from(recent) / f64::from(all) },
                inbox_folder_id: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_reports_separate(&self, account_id: &str, separate: bool) -> Result<()> {
        self.conn().execute(
            "INSERT INTO report_accounts (account_id, separate) VALUES (?1, ?2)
             ON CONFLICT (account_id) DO UPDATE SET separate = excluded.separate",
            params![account_id, separate],
        )?;
        Ok(())
    }

    /// Whether a mailbox collects its reports in the overview.
    pub fn reports_separate(&self, account_id: &str) -> Result<bool> {
        let separate: Option<bool> = self
            .conn()
            .query_row("SELECT separate FROM report_accounts WHERE account_id = ?1", [account_id], |row| row.get(0))
            .optional()?;
        Ok(separate == Some(true))
    }

    /// The report mails since `since` (Unix seconds) of the collecting mailboxes, but in trash,
    /// newest first, at most [`MAX_REPORT_ROWS`]: a flood of them costs no more.
    pub fn report_rows(&self, since: i64) -> Result<Vec<ReportRow>> {
        let sql = format!(
            "SELECT m.id, m.account_id, m.subject, m.attachments_json, m.date, m.size, d.json, d.error, d.retry_at
             FROM messages m JOIN folders f ON f.id = m.folder_id
             LEFT JOIN report_data d ON d.message_id = m.id
             WHERE m.date >= ?1 AND COALESCE(f.role, '') <> 'trash'
               AND m.account_id IN (SELECT account_id FROM report_accounts WHERE separate = 1)
               AND {SQL_MATCH}
             ORDER BY m.date DESC LIMIT {MAX_REPORT_ROWS}"
        );
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([since], |row| {
            let attachments: String = row.get(3)?;
            Ok(ReportRow {
                message_id: row.get(0)?,
                account_id: row.get(1)?,
                subject: row.get(2)?,
                attachments: serde_json::from_str(&attachments).unwrap_or_default(),
                date: row.get(4)?,
                size: row.get::<_, i64>(5)?.max(0) as u64,
                json: row.get(6)?,
                error: row.get(7)?,
                retry_at: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps what was read from a report mail, or why it couldn't be (`retry_at`: may be tried
    /// again then).
    pub fn save_report(
        &self,
        message_id: &str,
        account_id: &str,
        read: std::result::Result<&Parsed, &str>,
        retry_at: Option<i64>,
    ) -> Result<()> {
        let (kind, domain, org, begin, end, json, error) = match read {
            Ok(parsed) => {
                let (begin, end) = parsed.range();
                let kind = serde_json::to_value(parsed.kind()).ok().and_then(|v| v.as_str().map(str::to_owned));
                (kind, Some(parsed.domain()), Some(parsed.org()), begin, end, serde_json::to_string(parsed).ok(), None)
            }
            Err(error) => (None, None, None, None, None, None, Some(error)),
        };
        self.conn().execute(
            "INSERT OR REPLACE INTO report_data (message_id, account_id, kind, domain, org, begin, end, json, error, retry_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![message_id, account_id, kind, domain, org, begin, end, json, error, retry_at],
        )?;
        Ok(())
    }
}
