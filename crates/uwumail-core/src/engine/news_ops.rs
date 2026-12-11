//! News (UwUMail-Server docs/news.md): the server reads the feeds, the page shows them and speaks
//! News's JMAP methods through `news_call` (`jmap_news` keeps it to those, in the login's own
//! account). Here: which mailboxes have News, pictures through the server's proxy, OPML, the
//! retention, and a newsletter's mail as this device's ids. Changes come as `news:changed`.

use serde_json::Value;

use super::*;
use crate::jmap_news::{self, NewsAccount, NewsEmail};

/// How long one server may take to say whether it has News.
const ASK_WAIT: Duration = Duration::from_secs(8);

impl Engine {
    /// The JMAP mailboxes whose own account has News; shared mailboxes never do, and servers that
    /// can't be asked right now are left out.
    pub async fn news_accounts(&self) -> Result<Vec<NewsAccount>> {
        let accounts = self.inner.store.accounts()?;
        let asks =
            accounts.into_iter().filter(|account| account.protocol == Protocol::Jmap).map(|account| async move {
                if self.inner.jmap_share_of(&account.id).is_some() {
                    return None;
                }
                let client = tokio::time::timeout(ASK_WAIT, self.inner.jmap_client(&account.id)).await.ok()?.ok()?;
                client.session.news.then_some(NewsAccount { account_id: account.id })
            });
        Ok(futures::future::join_all(asks).await.into_iter().flatten().collect())
    }

    /// The login of a mailbox with News.
    async fn news_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap
            || self.inner.jmap_share_of(account_id).is_some()
        {
            return Err(Error::not_supported("This mailbox has no News."));
        }
        let client = self.inner.jmap_client(account_id).await?;
        if !client.session.news {
            return Err(Error::not_supported("This mailbox has no News."));
        }
        Ok(client)
    }

    /// News's JMAP methods, in order, answered as they came (`error` answers included).
    pub async fn news_call(&self, account_id: &str, mut calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
        let client = self.news_client(account_id).await?;
        // The page knows mails by this device's ids; NewsSource/suggest wants the server's.
        for (method, args) in &mut calls {
            if method != "NewsSource/suggest" {
                continue;
            }
            let Some(email_id) = args.get("emailId").and_then(Value::as_str) else { continue };
            let location = self.inner.store.locations(&[email_id.to_string()])?.pop();
            let remote = location
                .filter(|location| location.account_id == account_id)
                .and_then(|location| location.remote_id)
                .ok_or_else(|| Error::not_found("The server doesn't know this mail."))?;
            args["emailId"] = Value::String(remote);
        }
        jmap_news::call(&client, calls).await
    }

    /// A picture of a news item through the server's picture proxy, as a `data:` address.
    pub async fn news_image(&self, account_id: &str, url: &str) -> Result<String> {
        let client = self.news_client(account_id).await?;
        let (media_type, bytes) =
            client.proxied_image(url).await?.ok_or_else(|| Error::not_found("The picture isn't there."))?;
        use base64::Engine as _;
        Ok(format!("data:{media_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    }

    /// Subscribes to the feeds of an OPML file handed over as `data` (base64, from the page's
    /// file picker): how many became sources and how many didn't.
    pub async fn news_opml_import(&self, account_id: &str, data: &str) -> Result<(usize, usize)> {
        let client = self.news_client(account_id).await?;
        if data.len() as u64 > jmap_news::MAX_OPML / 3 * 4 + 4 {
            return Err(Error::invalid("The OPML file is bigger than 2 MB."));
        }
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|_| Error::invalid("The OPML file didn't come through."))?;
        let outcome = jmap_news::opml_import(&client, bytes).await?;
        self.inner.emit(EngineEvent::NewsChanged { notices: Vec::new() });
        Ok(outcome)
    }

    /// The sources as an OPML file in the cache, to save.
    pub async fn news_opml_export(&self, account_id: &str) -> Result<AttachmentFile> {
        let client = self.news_client(account_id).await?;
        let bytes = jmap_news::opml_export(&client).await?;
        let filename = "UwUMail News.opml".to_string();
        let path = self.inner.attachments.store_message(&format!("news-opml-{account_id}"), &filename, &bytes)?;
        Ok(AttachmentFile {
            path,
            filename,
            mime_type: "text/x-opml".into(),
            size: bytes.len() as u64,
            dangerous: false,
        })
    }

    pub async fn news_retention(&self, account_id: &str) -> Result<u64> {
        jmap_news::retention(&*self.news_client(account_id).await?).await
    }

    pub async fn set_news_retention(&self, account_id: &str, days: u64) -> Result<()> {
        jmap_news::set_retention(&*self.news_client(account_id).await?, days).await
    }

    /// A newsletter item's mail (the server's `emailId`) as this device's thread and message, or
    /// `None` while it isn't stored here.
    pub fn news_email(&self, account_id: &str, email_id: &str) -> Result<Option<NewsEmail>> {
        if !jmap_news::is_id(email_id) {
            return Err(Error::invalid("That isn't a mail id."));
        }
        let local = self.inner.store.ids_by_remote(account_id, &[email_id.to_string()])?;
        let Some(message_id) = local.get(email_id) else { return Ok(None) };
        Ok(self
            .inner
            .store
            .messages_by_ids(std::slice::from_ref(message_id))?
            .into_iter()
            .next()
            .map(|message| NewsEmail { thread_id: message.thread_id, message_id: message.id }))
    }
}
