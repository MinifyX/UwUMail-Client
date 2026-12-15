//! The spam filter (UwUMail-Server docs/jmap-senders.md, docs/jmap-spam-admin.md): which mailboxes
//! have one and whether the login is the server's admin; the page speaks the methods through
//! `spam_call` (`jmap_spam` keeps it to them, in the login's own account).

use serde_json::Value;

use super::*;
use crate::jmap_spam::{self, SpamAccount};

/// How long one server may take to say whether it has a spam filter.
const ASK_WAIT: Duration = Duration::from_secs(8);

impl Engine {
    /// The JMAP mailboxes whose server keeps sender lists for the login; shared mailboxes never,
    /// and servers that can't be asked right now are left out.
    pub async fn spam_accounts(&self) -> Result<Vec<SpamAccount>> {
        let accounts = self.inner.store.accounts()?;
        let asks =
            accounts.into_iter().filter(|account| account.protocol == Protocol::Jmap).map(|account| async move {
                if self.inner.jmap_share_of(&account.id).is_some() {
                    return None;
                }
                let client = tokio::time::timeout(ASK_WAIT, self.inner.jmap_client(&account.id)).await.ok()?.ok()?;
                (client.session.sender_lists || client.session.spam_admin).then(|| SpamAccount {
                    account_id: account.id,
                    admin: client.session.spam_admin,
                    portal_url: jmap_spam::portal_url(&client.session.api_url),
                })
            });
        Ok(futures::future::join_all(asks).await.into_iter().flatten().collect())
    }

    /// The spam filter's JMAP methods, in order, answered as they came (`error` answers included).
    pub async fn spam_call(&self, account_id: &str, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap
            || self.inner.jmap_share_of(account_id).is_some()
        {
            return Err(Error::not_supported("This mailbox has no spam filter to look after."));
        }
        let client = self.inner.jmap_client(account_id).await?;
        jmap_spam::call(&client, calls).await
    }
}
