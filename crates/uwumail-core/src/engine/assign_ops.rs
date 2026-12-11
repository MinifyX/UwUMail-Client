//! Assigning mail and marking it done, mostly in shared mailboxes: both are own keywords on the
//! server, so everyone with the mailbox sees them. `erledigt` marks done, `zugewiesen:<name>` who
//! has it (the app writes the name lower case, spaces as `_`, other characters as `+hh` bytes).
//! Exchange keeps no own keywords over IMAP (MS-STANXIMAP 2.2.4), so there these are refused with
//! `not_supported` like labels.

use super::*;

/// The keyword of mail that is done.
pub const DONE_KEYWORD: &str = "erledigt";
/// The start of the keyword of mail assigned to someone.
pub const ASSIGNED_PREFIX: &str = "zugewiesen:";

/// Whether a keyword assigns mail to someone.
fn is_assignment(keyword: &str) -> bool {
    keyword.len() > ASSIGNED_PREFIX.len() && keyword.starts_with(ASSIGNED_PREFIX)
}

/// The keyword changes that leave the mail assigned to `keyword` alone (or to no one): every other
/// assignment the messages carry comes off.
fn assignment_changes<'a>(
    keywords: impl IntoIterator<Item = &'a String>,
    keyword: Option<&str>,
) -> HashMap<String, bool> {
    let mut changes: HashMap<String, bool> = keywords
        .into_iter()
        .filter(|k| is_assignment(k) && Some(k.as_str()) != keyword)
        .map(|k| (k.clone(), false))
        .collect();
    if let Some(keyword) = keyword {
        changes.insert(keyword.to_owned(), true);
    }
    changes
}

impl Engine {
    /// Assigns mail to the person `keyword` names (`zugewiesen:<name>`), or to no one. Unlike
    /// labels set by hand this teaches nothing.
    pub async fn set_assignee(&self, message_ids: &[String], keyword: Option<&str>) -> Result<()> {
        let keyword = keyword.map(|k| k.trim().to_lowercase());
        if let Some(bad) = keyword.as_deref().filter(|k| !is_assignment(k)) {
            return Err(Error::invalid(format!("\"{bad}\" doesn't assign mail.")));
        }
        let messages = self.inner.store.messages_by_ids(message_ids)?;
        let changes = assignment_changes(messages.iter().flat_map(|m| &m.keywords), keyword.as_deref());
        self.apply_keywords(message_ids, &changes).await
    }

    /// Marks mail done, or open again.
    pub async fn set_done(&self, message_ids: &[String], done: bool) -> Result<()> {
        self.apply_keywords(message_ids, &HashMap::from([(DONE_KEYWORD.to_owned(), done)])).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_assignment_replaces_the_others() {
        let on = ["zugewiesen:mia".to_owned(), "erledigt".to_owned(), "zugewiesen:ben".to_owned()];
        let changes = assignment_changes(&on, Some("zugewiesen:ben"));
        assert_eq!(changes, HashMap::from([("zugewiesen:mia".to_owned(), false), ("zugewiesen:ben".to_owned(), true)]));
        let cleared = assignment_changes(&on, None);
        assert_eq!(cleared.len(), 2);
        assert!(cleared.values().all(|on| !on));
        assert!(!is_assignment("zugewiesen:") && !is_assignment("rechnungen"));
    }

    /// Tauri runs commands as spawned futures: these must stay `Send`.
    #[allow(dead_code)]
    fn marks_can_be_spawned(engine: Engine) {
        let ids = vec![String::new()];
        let other = engine.clone();
        let more = ids.clone();
        drop(tokio::spawn(async move { engine.set_assignee(&ids, Some("zugewiesen:mia")).await }));
        drop(tokio::spawn(async move { other.set_done(&more, true).await }));
    }
}
