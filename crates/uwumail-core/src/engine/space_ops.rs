//! Space (UwUMail-Server docs/jmap-space.md): notes, journal and tasks the server keeps; the page
//! speaks Space's JMAP methods through `space_call` (`jmap_space` keeps it to those, in the login's
//! own account). Changes come as `space:changed`.

use serde_json::Value;

use super::*;
use crate::jmap_space::{self, SpaceAccount};

/// How long one server may take to say whether it has Space.
const ASK_WAIT: Duration = Duration::from_secs(8);

impl Engine {
    /// The JMAP mailboxes whose own account has Space; shared mailboxes never do. Servers that can't
    /// be asked right now come back `offline` (the page knows whether they had Space).
    pub async fn space_accounts(&self) -> Result<Vec<SpaceAccount>> {
        let accounts = self.inner.store.accounts()?;
        let asks =
            accounts.into_iter().filter(|account| account.protocol == Protocol::Jmap).map(|account| async move {
                if self.inner.jmap_share_of(&account.id).is_some() {
                    return None;
                }
                match tokio::time::timeout(ASK_WAIT, self.inner.jmap_client(&account.id)).await {
                    Ok(Ok(client)) => {
                        client.session.space.then_some(SpaceAccount { account_id: account.id, offline: false })
                    }
                    _ => Some(SpaceAccount { account_id: account.id, offline: true }),
                }
            });
        Ok(futures::future::join_all(asks).await.into_iter().flatten().collect())
    }

    /// Space's JMAP methods, in order, answered as they came (`error` answers included).
    pub async fn space_call(&self, account_id: &str, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap
            || self.inner.jmap_share_of(account_id).is_some()
        {
            return Err(Error::not_supported("This mailbox has no Space."));
        }
        let client = self.inner.jmap_client(account_id).await?;
        let writes = jmap_space::writes(&calls);
        let answers = jmap_space::call(&client, calls).await?;
        if writes {
            self.inner.emit(EngineEvent::SpaceChanged { reminders: Vec::new() });
        }
        Ok(answers)
    }
}
