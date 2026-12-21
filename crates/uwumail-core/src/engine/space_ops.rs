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
        let client = self.space_client(account_id).await?;
        let writes = jmap_space::writes(&calls);
        let answers = jmap_space::call(&client, calls).await?;
        if writes {
            self.inner.emit(EngineEvent::SpaceChanged { reminders: Vec::new(), review: None, year_review: None });
        }
        Ok(answers)
    }

    /// Uploads a journal photo the page read as base64; returns its blob id.
    pub async fn space_upload(&self, account_id: &str, base64: &str, mime_type: &str) -> Result<String> {
        use base64::Engine as _;
        if base64.len() > jmap_space::MAX_PHOTO / 3 * 4 + 4 {
            return Err(Error::invalid("A photo may be at most 15 MB."));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64)
            .map_err(|_| Error::invalid("That photo could not be read."))?;
        let client = self.space_client(account_id).await?;
        jmap_space::upload_photo(&client, bytes, mime_type).await
    }

    /// A journal photo as a `data:` URL.
    pub async fn space_photo(&self, account_id: &str, blob_id: &str) -> Result<String> {
        let client = self.space_client(account_id).await?;
        jmap_space::photo(&client, blob_id).await
    }

    /// The server's id of one of the mailbox's mails (the app's id), for a link; `None` when not a
    /// mail of this mailbox's server.
    pub fn space_email_id(&self, account_id: &str, message_id: &str) -> Result<Option<String>> {
        let found = self.inner.store.locations(&[message_id.to_string()])?;
        Ok(found.into_iter().find(|location| location.account_id == account_id).and_then(|location| location.remote_id))
    }

    async fn space_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap
            || self.inner.jmap_share_of(account_id).is_some()
        {
            return Err(Error::not_supported("This mailbox has no Space."));
        }
        self.inner.jmap_client(account_id).await
    }
}
