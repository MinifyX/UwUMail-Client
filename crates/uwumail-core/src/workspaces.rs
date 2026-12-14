//! Private and business workspaces (the Tauri app's `lib/workspaces.ts`): every mailbox belongs
//! to one of them, and while the feature is on the app only shows the active workspace's
//! mailboxes. The choice lives on the device, not on a server.

use serde::{Deserialize, Serialize};

use crate::model::{Folder, FolderRole};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Workspace {
    #[default]
    Private,
    Business,
}

impl Workspace {
    pub const ALL: [Workspace; 2] = [Workspace::Private, Workspace::Business];

    pub fn other(self) -> Workspace {
        match self {
            Workspace::Private => Workspace::Business,
            Workspace::Business => Workspace::Private,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Workspaces {
    /// Private and business mailboxes shown apart, one workspace at a time.
    pub enabled: bool,
    pub active: Workspace,
    /// Own names; empty keeps the app's "Private" and "Business".
    pub private_name: String,
    pub business_name: String,
    /// Mailboxes in the business workspace; all others are private, also ones added later. Kept
    /// while the feature is off.
    pub business: Vec<String>,
}

impl Workspaces {
    pub fn of(&self, account_id: &str) -> Workspace {
        if self.business.iter().any(|id| id == account_id) { Workspace::Business } else { Workspace::Private }
    }

    /// Whether the mailbox shows now: always while workspaces are off.
    pub fn shows(&self, account_id: &str) -> bool {
        !self.enabled || self.of(account_id) == self.active
    }

    /// The mailboxes a list may take mail from (`ThreadQuery::account_ids`); `None` while
    /// workspaces are off. An empty workspace gives an empty list: it shows nothing, not all.
    pub fn account_filter<'a>(&self, account_ids: impl IntoIterator<Item = &'a str>) -> Option<Vec<String>> {
        self.enabled.then(|| account_ids.into_iter().filter(|id| self.shows(id)).map(str::to_string).collect())
    }

    pub fn set(&mut self, account_id: &str, workspace: Workspace) {
        self.business.retain(|id| id != account_id);
        if workspace == Workspace::Business {
            self.business.push(account_id.to_string());
        }
    }

    /// The own name of a workspace, if it has one.
    pub fn own_name(&self, workspace: Workspace) -> Option<&str> {
        let name = match workspace {
            Workspace::Private => &self.private_name,
            Workspace::Business => &self.business_name,
        };
        Some(name.trim()).filter(|n| !n.is_empty())
    }

    /// Shared mailboxes follow their account: `(id, parent)` of every mailbox. Answers whether
    /// anything changed.
    pub fn follow_parents<'a>(&mut self, accounts: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> bool {
        let mut changed = false;
        for (id, parent) in accounts {
            let Some(parent) = parent else { continue };
            let wanted = self.of(parent);
            if self.of(id) != wanted {
                self.set(id, wanted);
                changed = true;
            }
        }
        changed
    }

    /// Unread mail in the inboxes of each workspace, `[private, business]`.
    pub fn unread_inboxes(&self, folders: &[Folder]) -> [u32; 2] {
        let mut unread = [0, 0];
        for folder in folders.iter().filter(|f| f.role == Some(FolderRole::Inbox)) {
            unread[self.of(&folder.account_id) as usize] += folder.unread;
        }
        unread
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inbox(account: &str, unread: u32) -> Folder {
        Folder {
            id: format!("{account}/inbox"),
            account_id: account.into(),
            name: "INBOX".into(),
            path: "INBOX".into(),
            role: Some(FolderRole::Inbox),
            parent_id: None,
            selectable: true,
            unread,
            total: unread,
        }
    }

    #[test]
    fn splits_mailboxes_and_their_unread_mail() {
        let mut spaces = Workspaces::default();
        let all = ["home", "work", "team"];
        assert_eq!(spaces.account_filter(all), None);
        assert!(spaces.shows("work"));

        spaces.enabled = true;
        spaces.set("work", Workspace::Business);
        assert_eq!(spaces.account_filter(all), Some(vec!["home".into(), "team".into()]));
        assert!(!spaces.shows("work"));

        // The shared mailbox "team" of "work" follows it.
        assert!(spaces.follow_parents([("work", None), ("team", Some("work"))]));
        assert!(!spaces.follow_parents([("team", Some("work"))]));
        spaces.active = Workspace::Business;
        assert_eq!(spaces.account_filter(all), Some(vec!["work".into(), "team".into()]));
        assert_eq!(spaces.unread_inboxes(&[inbox("home", 3), inbox("work", 2), inbox("team", 1)]), [3, 3]);

        // A workspace without mailboxes shows nothing.
        spaces.set("work", Workspace::Private);
        spaces.set("team", Workspace::Private);
        assert_eq!(spaces.account_filter(all), Some(Vec::new()));
    }

    #[test]
    fn names_and_stored_form() {
        let mut spaces = Workspaces { business_name: "  Firma ".into(), ..Workspaces::default() };
        assert_eq!(spaces.own_name(Workspace::Business), Some("Firma"));
        assert_eq!(spaces.own_name(Workspace::Private), None);
        spaces.set("a", Workspace::Business);
        let json = serde_json::to_string(&spaces).unwrap();
        assert_eq!(serde_json::from_str::<Workspaces>(&json).unwrap(), spaces);
        // Missing keys keep their defaults.
        assert_eq!(serde_json::from_str::<Workspaces>("{\"enabled\":true}").unwrap().active, Workspace::Private);
    }
}
