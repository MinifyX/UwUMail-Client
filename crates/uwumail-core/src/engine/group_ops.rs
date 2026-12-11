//! Sender groups (`crate::store::groups`): the person puts senders together, their inbox mail
//! leaves the inboxes for the group's view and doesn't notify. Every change loads the lists and
//! counts again (`mail:changed`).

use super::*;

/// More would no longer fit the sidebar's menu, nor anyone's head.
const MAX_GROUPS: usize = 50;
const MAX_GROUP_RULES: usize = 500;
const MAX_NAME: usize = 60;

impl Engine {
    pub fn sender_groups(&self) -> Result<Vec<SenderGroup>> {
        self.inner.store.sender_groups()
    }

    /// Creates (empty `id`) or changes a group, its rules included; returns it as kept. A sender
    /// already in another group moves here.
    pub fn save_sender_group(&self, group: &SenderGroup) -> Result<SenderGroup> {
        let name = group.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(Error::invalid(format!("A group's name has 1 to {MAX_NAME} characters.")));
        }
        let icon = group.icon.trim();
        if icon.is_empty() || icon.len() > 32 || !icon.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(Error::invalid("That isn't an icon."));
        }
        let mut rules = group.rules.iter().map(|rule| sender_entry(rule)).collect::<Result<Vec<_>>>()?;
        rules.sort();
        rules.dedup();
        if rules.len() > MAX_GROUP_RULES {
            return Err(Error::invalid(format!("A group takes up to {MAX_GROUP_RULES} senders.")));
        }
        if group.id.is_empty() {
            if self.inner.store.sender_group_count()? >= MAX_GROUPS {
                return Err(Error::invalid(format!("There can be up to {MAX_GROUPS} groups.")));
            }
        } else {
            self.group_must_exist(&group.id)?;
        }
        let checked =
            SenderGroup { id: group.id.clone(), name: name.to_string(), icon: icon.to_string(), rules, unread: 0 };
        let id = self.inner.store.save_sender_group(&checked, mime::now())?;
        self.groups_changed();
        self.inner
            .store
            .sender_groups()?
            .into_iter()
            .find(|g| g.id == id)
            .ok_or_else(|| Error::not_found("The group is gone."))
    }

    /// The group goes; its senders' mail is back in the inboxes.
    pub fn delete_sender_group(&self, id: &str) -> Result<()> {
        self.inner.store.delete_sender_group(id)?;
        self.groups_changed();
        Ok(())
    }

    /// Puts an address or `@domain` in a group, out of any other one.
    pub fn add_group_rule(&self, group_id: &str, rule: &str) -> Result<()> {
        let rule = sender_entry(rule)?;
        self.group_must_exist(group_id)?;
        if self.inner.store.group_rule_count(group_id)? >= MAX_GROUP_RULES {
            return Err(Error::invalid(format!("A group takes up to {MAX_GROUP_RULES} senders.")));
        }
        self.inner.store.add_group_rule(group_id, &rule)?;
        self.groups_changed();
        Ok(())
    }

    pub fn remove_group_rule(&self, group_id: &str, rule: &str) -> Result<()> {
        self.inner.store.remove_group_rule(group_id, &rule.trim().to_lowercase())?;
        self.groups_changed();
        Ok(())
    }

    fn group_must_exist(&self, id: &str) -> Result<()> {
        if self.inner.store.sender_group_exists(id)? { Ok(()) } else { Err(Error::not_found("The group is gone.")) }
    }

    /// Lists and counts of every mailbox change; the UI loads them all on `mail:changed` anyway.
    fn groups_changed(&self) {
        self.inner.emit(EngineEvent::MailChanged { account_id: String::new() });
    }
}

impl Inner {
    /// New inbox mail that may notify: without what the inbox doesn't show, the reports of a
    /// mailbox that collects them in the overview and grouped senders' mail.
    pub(super) fn without_hidden(&self, account_id: &str, mails: Vec<Message>) -> Vec<Message> {
        let mut mails = self.without_reports(account_id, mails);
        let rules = self.store.all_group_rules().unwrap_or_default();
        if !rules.is_empty() {
            mails.retain(|m| !is_blocked(&rules, &m.from.email));
        }
        mails
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> (tempfile::TempDir, Engine) {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        (dir, engine)
    }

    fn group(name: &str, rules: &[&str]) -> SenderGroup {
        SenderGroup {
            id: String::new(),
            name: name.into(),
            icon: "server".into(),
            rules: rules.iter().map(|r| r.to_string()).collect(),
            unread: 0,
        }
    }

    #[tokio::test]
    async fn groups_are_checked_and_changes_reload_the_lists() {
        let (_dir, engine) = engine();
        let mut events = engine.subscribe();
        let saved = engine
            .save_sender_group(&group("  Systeme ", &[" Alerts@Monitoring.example", "@storage.example"]))
            .unwrap();
        assert_eq!((saved.name.as_str(), saved.rules.len()), ("Systeme", 2));
        assert_eq!(saved.rules[0], "@storage.example");
        assert!(matches!(events.try_recv(), Ok(EngineEvent::MailChanged { .. })));

        for bad in [group("", &[]), group(&"x".repeat(61), &[]), group("X", &["storage.example"]), group("X", &["@x"])]
        {
            assert!(engine.save_sender_group(&bad).is_err(), "{bad:?}");
        }
        assert!(engine.save_sender_group(&SenderGroup { icon: "<svg>".into(), ..group("X", &[]) }).is_err());
        assert!(engine.save_sender_group(&SenderGroup { id: "gone".into(), ..group("X", &[]) }).is_err());
        assert!(engine.add_group_rule("gone", "a@b.example").is_err());
        assert!(engine.add_group_rule(&saved.id, "not an address").is_err());

        engine.add_group_rule(&saved.id, "NAS@Storage.example").unwrap();
        engine.remove_group_rule(&saved.id, "@storage.example").unwrap();
        assert_eq!(engine.sender_groups().unwrap()[0].rules, ["alerts@monitoring.example", "nas@storage.example"]);

        // New mail from them doesn't notify (`without_hidden` matches like blocked senders).
        let rules = engine.inner.store.all_group_rules().unwrap();
        assert!(is_blocked(&rules, "NAS@storage.example") && !is_blocked(&rules, "leni@storage.example"));

        engine.delete_sender_group(&saved.id).unwrap();
        assert!(engine.sender_groups().unwrap().is_empty());
    }
}
