//! Sender groups: mail from senders the person put in a group (an address or a whole domain)
//! leaves the inboxes and gets a view of its own, like the report overview does with reports.
//! Kept on this device; the mail itself stays where it is on the server.

use rusqlite::{OptionalExtension, params};

use super::Store;
use crate::error::Result;
use crate::model::{MailboxView, SenderGroup, UnifiedRole};

/// The migration of this feature, appended to `MIGRATIONS`.
pub(super) const MIGRATION: &str = r#"
CREATE TABLE sender_groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    icon TEXT NOT NULL,
    position INTEGER NOT NULL,
    created INTEGER NOT NULL
);
-- Lowercase: a whole address, or `@domain` for the domain and its subdomains. A rule belongs to
-- one group at a time.
CREATE TABLE sender_group_rules (
    group_id TEXT NOT NULL REFERENCES sender_groups(id) ON DELETE CASCADE,
    rule TEXT NOT NULL,
    PRIMARY KEY (group_id, rule)
);
CREATE INDEX sender_group_rules_by_rule ON sender_group_rules (rule);
"#;

/// The sender of `messages m`, as the rules are kept.
const SENDER: &str = "lower(json_extract(m.from_json, '$.email'))";

/// Whether a rule matching `which` (a condition on `r`) takes in the sender of `messages m`. A
/// domain rule takes the domain and its subdomains: the end of the address is `@domain` or
/// `.domain`, both as long as the rule, so `evil-example.com` doesn't pass for `@example.com`.
/// Compared by length, not LIKE: `_` in a domain would be a wildcard there.
fn rule_match(which: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM sender_group_rules r WHERE {which} AND (r.rule = {SENDER}
            OR (substr(r.rule, 1, 1) = '@' AND substr({SENDER}, -length(r.rule)) IN (r.rule, '.' || substr(r.rule, 2)))))"
    )
}

/// Leaves out the inbox mail of grouped senders; over `messages m` in `folders f`. Only inboxes:
/// the person put them there to get them out of the way of new mail, not out of their archive.
pub(super) fn hidden_clause() -> String {
    format!("NOT (COALESCE(f.role, '') = 'inbox' AND {})", rule_match("1"))
}

/// Whether a view leaves out grouped mail: the inbox views. Flagged mail, labels and the group's
/// own view show it.
pub(super) fn hides_groups(view: &MailboxView) -> bool {
    matches!(view, MailboxView::Unified { role: UnifiedRole::Inbox | UnifiedRole::Unread } | MailboxView::Folder { .. })
}

/// A group's view: its senders' mail in every folder but trash, junk, sent and drafts; `group`
/// is the SQL placeholder of its id.
pub(super) fn view_clause(group: &str) -> String {
    format!(
        "COALESCE(f.role, '') NOT IN ('trash', 'junk', 'sent', 'drafts') AND {}",
        rule_match(&format!("r.group_id = {group}"))
    )
}

impl Store {
    /// Every group in its order, with its rules and how much of its mail is unread.
    pub fn sender_groups(&self) -> Result<Vec<SenderGroup>> {
        let sql = format!(
            "SELECT g.id, g.name, g.icon,
                    (SELECT COUNT(*) FROM messages m JOIN folders f ON f.id = m.folder_id
                     WHERE m.seen = 0 AND {} AND {})
             FROM sender_groups g ORDER BY g.position, g.created",
            view_clause("g.id"),
            super::reports::hidden_clause()
        );
        let conn = self.conn();
        let mut groups: Vec<SenderGroup> = conn
            .prepare(&sql)?
            .query_map([], |row| {
                Ok(SenderGroup {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    rules: Vec::new(),
                    unread: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut stmt = conn.prepare("SELECT rule FROM sender_group_rules WHERE group_id = ?1 ORDER BY rule")?;
        for group in &mut groups {
            group.rules = stmt.query_map([&group.id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(groups)
    }

    pub fn sender_group_count(&self) -> Result<usize> {
        let count: i64 = self.conn().query_row("SELECT COUNT(*) FROM sender_groups", [], |row| row.get(0))?;
        Ok(count as usize)
    }

    pub fn sender_group_exists(&self, id: &str) -> Result<bool> {
        Ok(self.conn().query_row("SELECT 1 FROM sender_groups WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some())
    }

    /// Creates (`id` empty) or changes a group with these, already checked, rules; returns its id.
    /// Rules move here from any other group.
    pub fn save_sender_group(&self, group: &SenderGroup, now: i64) -> Result<String> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let id = if group.id.is_empty() {
            let id = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO sender_groups (id, name, icon, position, created)
                 VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), -1) + 1 FROM sender_groups), ?4)",
                params![id, group.name, group.icon, now],
            )?;
            id
        } else {
            tx.execute(
                "UPDATE sender_groups SET name = ?2, icon = ?3 WHERE id = ?1",
                params![group.id, group.name, group.icon],
            )?;
            tx.execute("DELETE FROM sender_group_rules WHERE group_id = ?1", [&group.id])?;
            group.id.clone()
        };
        for rule in &group.rules {
            tx.execute("DELETE FROM sender_group_rules WHERE rule = ?1", [rule])?;
            tx.execute("INSERT INTO sender_group_rules (group_id, rule) VALUES (?1, ?2)", params![id, rule])?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn delete_sender_group(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM sender_groups WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Puts a sender in a group, out of any other one.
    pub fn add_group_rule(&self, group_id: &str, rule: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM sender_group_rules WHERE rule = ?1", [rule])?;
        tx.execute("INSERT INTO sender_group_rules (group_id, rule) VALUES (?1, ?2)", params![group_id, rule])?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_group_rule(&self, group_id: &str, rule: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM sender_group_rules WHERE group_id = ?1 AND rule = ?2", params![group_id, rule])?;
        Ok(())
    }

    pub fn group_rule_count(&self, group_id: &str) -> Result<usize> {
        let count: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM sender_group_rules WHERE group_id = ?1",
            [group_id],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    /// Every rule of every group, for telling grouped new mail apart (it doesn't notify).
    pub fn all_group_rules(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT rule FROM sender_group_rules")?;
        let rules = stmt.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(rules)
    }
}
