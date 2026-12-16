//! The person's UwUDocs documents in the Dokumente view. The app talks to UwUDocs itself, over its
//! sealed API (`uwudocs_core`), at the address and with the transport key the mailbox's UwUMail
//! server names (`UwUDocs/get`); the server never sees the password or a document. One login per
//! linked mailbox: the session token lives in the keychain (`uwudocs:<account id>`) together with
//! the address and key it was made for, and is used only while the server still names those; the
//! password lives nowhere. `uwudocs_core` blocks (ureq), so every call runs on a blocking thread.

use serde::Serialize;
use serde_json::Value;
use uwudocs_core::Client as DocsClient;

use super::*;
use crate::attachments::{AttachmentFile, is_dangerous};
use crate::jmap_uwudocs;
use crate::secrets::Secret;

/// What the Dokumente view shows of one mailbox linked with UwUDocs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UwuDocsLibrary {
    pub account_id: String,
    /// UwUDocs' address; its web interface opens a document at `<url>/#/d/<id>`.
    pub url: String,
    /// `ok`, `loggedOut` (no login on this device), `expired` (the session ended) or `failed`.
    pub state: &'static str,
    pub error: Option<String>,
    pub documents: Vec<UwuDocsDocument>,
    pub areas: Vec<UwuDocsArea>,
    /// What of the mailbox's mail the server filed there, also without a login here.
    pub filed: Vec<MailPart>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UwuDocsDocument {
    pub id: String,
    pub filename: String,
    pub content_type: String,
    /// Unix seconds.
    pub created_at: i64,
    /// `pending`, `done` or `unreadable`.
    pub status: String,
    /// What UwUDocs recognised, the fields the view shows; anything else it sent is dropped.
    pub fields: Option<UwuDocsFields>,
    pub areas: Vec<String>,
    pub area_by_hand: bool,
    /// The mail (or attachment) it was filed from, when it came from this mailbox.
    pub source: Option<MailPart>,
}

/// UwUDocs' `fields`, checked: bounded strings without control characters, the total in cents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UwuDocsFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invoice_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_cents: Option<i64>,
}

fn fields_from(raw: &Value) -> Option<UwuDocsFields> {
    let text = |key: &str| {
        let text: String = raw.get(key)?.as_str()?.chars().filter(|c| !c.is_control()).take(500).collect();
        Some(text).filter(|t| !t.trim().is_empty())
    };
    raw.is_object().then(|| UwuDocsFields {
        title: text("title"),
        sender: text("sender"),
        date: text("date"),
        kind: text("kind"),
        invoice_number: text("invoice_number"),
        total_cents: raw.get("total_cents").and_then(Value::as_i64),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UwuDocsArea {
    pub id: String,
    pub name: String,
}

/// A mail or one of its attachments: `email_id` this device's message id (None when the mail
/// isn't stored here), `blob_id` the server's attachment blob (None for the whole mail).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailPart {
    pub email_id: Option<String>,
    pub blob_id: Option<String>,
}

fn entry(account_id: &str) -> String {
    format!("uwudocs:{account_id}")
}

/// UwUDocs' answer in the app's terms; a session that ended asks to log in again.
fn docs_error(error: uwudocs_core::Error) -> Error {
    use uwudocs_core::Error as E;
    let text = error.to_string();
    match error {
        E::Unauthorized => Error::sign_in_again(text),
        E::Network(_) => Error::connection(text),
        E::NotFound => Error::not_found(text),
        E::Server { sealed: false, .. } => Error::connection(text),
        E::KeyChanged | E::TooManyAttempts | E::Server { .. } | E::Protocol(_) => Error::invalid(text),
    }
}

async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> std::result::Result<T, uwudocs_core::Error> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(call).await.map_err(|_| Error::internal("UwUDocs call stopped."))?.map_err(docs_error)
}

/// Document ids end up in a link and a cache path: only what UwUDocs makes (hex) passes.
fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `uwumail:<emailId>[/<blobId>]` as the server's ids; anything else is no source.
fn parse_source(source: &str) -> Option<(String, Option<String>)> {
    if !uwudocs_core::wire::valid_source(source) {
        return None;
    }
    let rest = source.strip_prefix("uwumail:")?;
    Some(match rest.split_once('/') {
        Some((mail, blob)) => (mail.to_owned(), Some(blob.to_owned())),
        None => (rest.to_owned(), None),
    })
}

impl Engine {
    /// Every mailbox linked with UwUDocs, with its documents when this device is logged in there.
    /// Mailboxes whose server can't be asked right now are left out.
    pub async fn uwudocs_libraries(&self) -> Result<Vec<UwuDocsLibrary>> {
        let accounts = self.inner.store.accounts()?;
        let asks = accounts
            .into_iter()
            .filter(|account| account.protocol == Protocol::Jmap && self.inner.jmap_share_of(&account.id).is_none())
            .map(|account| async move { self.uwudocs_library(&account.id).await.ok().flatten() });
        Ok(futures::future::join_all(asks).await.into_iter().flatten().collect())
    }

    async fn uwudocs_library(&self, account_id: &str) -> Result<Option<UwuDocsLibrary>> {
        let server = self.server_client(account_id).await?;
        if !jmap_uwudocs::available(&server) {
            return Ok(None);
        }
        // Without the pinned key (servers before it) no login could work: nothing to show then.
        let Some((url, key)) = address(jmap_uwudocs::get(&server).await?) else { return Ok(None) };
        // Older servers don't remember what they filed: then nothing is marked.
        let filed = jmap_uwudocs::filed(&server).await.unwrap_or_default();
        let local = |remote: Vec<String>| self.inner.store.ids_by_remote(account_id, &remote).unwrap_or_default();
        let filed_local = local(filed.iter().map(|(mail, _)| mail.clone()).collect());
        let filed = filed
            .into_iter()
            .map(|(mail, blob_id)| MailPart { email_id: filed_local.get(&mail).cloned(), blob_id })
            .collect();
        let mut library = UwuDocsLibrary {
            account_id: account_id.to_owned(),
            url: url.clone(),
            state: "ok",
            error: None,
            documents: Vec::new(),
            areas: Vec::new(),
            filed,
        };
        if self.uwudocs_token(account_id, &url, &key).is_none() {
            library.state = "loggedOut";
            return Ok(Some(library));
        }
        let listed = self.uwudocs_call_at(account_id, (url, key), |docs| Ok((docs.documents()?, docs.areas()?))).await;
        let (documents, areas) = match listed {
            Ok(listed) => listed,
            Err(error) => {
                library.state = if error.code == ErrorCode::SignInAgain { "expired" } else { "failed" };
                library.error = Some(error.message);
                return Ok(Some(library));
            }
        };
        let sources: Vec<_> = documents.iter().map(|d| d.source.as_deref().and_then(parse_source)).collect();
        let source_local = local(sources.iter().flatten().map(|(mail, _)| mail.clone()).collect());
        library.documents = documents
            .into_iter()
            .zip(sources)
            .filter(|(document, _)| valid_id(&document.id))
            .map(|(document, source)| UwuDocsDocument {
                id: document.id,
                filename: document.filename,
                content_type: document.content_type,
                created_at: document.created_at,
                status: document.status,
                fields: document.fields.as_ref().and_then(fields_from),
                areas: document.areas,
                area_by_hand: document.area_by_hand,
                source: source.map(|(mail, blob_id)| MailPart { email_id: source_local.get(&mail).cloned(), blob_id }),
            })
            .collect();
        library.areas = areas.into_iter().map(|area| UwuDocsArea { id: area.id, name: area.name }).collect();
        Ok(Some(library))
    }

    /// Logs in at the mailbox's UwUDocs with its name and password; keeps only the session.
    pub async fn uwudocs_login(&self, account_id: &str, name: &str, password: &str) -> Result<()> {
        let (url, key) = self.uwudocs_address(account_id).await?;
        let (name, password) = (name.trim().to_owned(), password.to_owned());
        let (url_kept, key_kept) = (url.clone(), key.clone());
        let docs = blocking(move || {
            let docs = DocsClient::connect(&url, Some(&key))?;
            docs.login(&name, &password)?;
            Ok(docs)
        })
        .await
        .map_err(|error| {
            if error.code == ErrorCode::SignInAgain { Error::auth("Name oder Passwort stimmt nicht.") } else { error }
        })?;
        let token = docs.token().ok_or_else(|| Error::internal("UwUDocs gave no session."))?;
        let secret = Secret::UwuDocs { token: token.to_string(), url: url_kept, server_key: key_kept };
        self.inner.secrets.set(&entry(account_id), &secret)?;
        self.inner.uwudocs.lock().unwrap().insert(account_id.to_owned(), docs);
        Ok(())
    }

    /// Ends the session at UwUDocs (if it answers) and forgets it on this device.
    pub async fn uwudocs_logout(&self, account_id: &str) -> Result<()> {
        // Best effort: the session ends on its own after 30 idle days.
        let _ = self.uwudocs_call(account_id, |docs| docs.logout()).await;
        self.forget_uwudocs(account_id)
    }

    /// One document's file, in the cache, to show or save.
    pub async fn uwudocs_document(&self, account_id: &str, id: &str, filename: &str) -> Result<AttachmentFile> {
        if !valid_id(id) {
            return Err(Error::invalid("Not a UwUDocs document."));
        }
        let id_owned = id.to_owned();
        let bytes = self.uwudocs_call(account_id, move |docs| docs.download(&id_owned)).await?;
        let filename = if filename.trim().is_empty() { "Dokument" } else { filename };
        let path = self.inner.attachments.store_message(&format!("uwudocs-{account_id}-{id}"), filename, &bytes)?;
        Ok(AttachmentFile {
            path,
            filename: filename.to_owned(),
            mime_type: mime_of(filename).into(),
            size: bytes.len() as u64,
            dangerous: is_dangerous(filename),
        })
    }

    /// Deletes a document in UwUDocs, for good.
    pub async fn delete_uwudocs_document(&self, account_id: &str, id: &str) -> Result<()> {
        let id_owned = id.to_owned();
        self.uwudocs_call(account_id, move |docs| docs.delete(&id_owned)).await?;
        self.inner.attachments.remove_message(&format!("uwudocs-{account_id}-{id}"));
        Ok(())
    }

    /// Puts a document into these areas by hand; `None` sorts it automatically again.
    pub async fn set_uwudocs_area(&self, account_id: &str, id: &str, areas: Option<Vec<String>>) -> Result<()> {
        let id = id.to_owned();
        self.uwudocs_call(account_id, move |docs| docs.set_area(&id, areas.as_deref())).await
    }

    /// Where the mailbox's UwUDocs is and its pinned key, as its server says.
    async fn uwudocs_address(&self, account_id: &str) -> Result<(String, String)> {
        let status = jmap_uwudocs::get(&*self.server_client(account_id).await?).await?;
        address(status).ok_or_else(|| Error::not_supported("Dieses Postfach ist nicht mit UwUDocs verbunden."))
    }

    /// The kept session, only for the UwUDocs it was made with; one for another address or key
    /// (relinked, or a server that says otherwise now) is forgotten instead of sent there.
    fn uwudocs_token(&self, account_id: &str, url: &str, key: &str) -> Option<String> {
        match self.inner.secrets.get(&entry(account_id)) {
            Ok(Secret::UwuDocs { token, url: kept_url, server_key: kept_key })
                if kept_url == url && kept_key.eq_ignore_ascii_case(key) =>
            {
                Some(token)
            }
            Ok(_) => {
                let _ = self.forget_uwudocs(account_id);
                None
            }
            Err(_) => None,
        }
    }

    /// Runs `call` with the logged-in UwUDocs of the mailbox, where its server says it is now.
    async fn uwudocs_call<T: Send + 'static>(
        &self,
        account_id: &str,
        call: impl FnOnce(&DocsClient) -> std::result::Result<T, uwudocs_core::Error> + Send + 'static,
    ) -> Result<T> {
        let address = self.uwudocs_address(account_id).await?;
        self.uwudocs_call_at(account_id, address, call).await
    }

    /// `uwudocs_call` at a known address. A session that ended is forgotten; after any other
    /// failure (a changed key, a reply that didn't open) the next call connects afresh.
    async fn uwudocs_call_at<T: Send + 'static>(
        &self,
        account_id: &str,
        (url, key): (String, String),
        call: impl FnOnce(&DocsClient) -> std::result::Result<T, uwudocs_core::Error> + Send + 'static,
    ) -> Result<T> {
        let base = url.trim().trim_end_matches('/');
        let cached = (self.inner.uwudocs.lock().unwrap().get(account_id))
            .filter(|docs| docs.base_url() == base && docs.server_key().eq_ignore_ascii_case(&key))
            .cloned();
        let docs = match cached {
            Some(docs) => docs,
            None => {
                let Some(token) = self.uwudocs_token(account_id, &url, &key) else {
                    return Err(Error::sign_in_again("Bei UwUDocs anmelden."));
                };
                let docs = blocking(move || DocsClient::connect(&url, Some(&key))).await?;
                docs.set_token(&token);
                self.inner.uwudocs.lock().unwrap().insert(account_id.to_owned(), docs.clone());
                docs
            }
        };
        let result = blocking(move || call(&docs)).await;
        match &result {
            Err(error) if error.code == ErrorCode::SignInAgain => self.forget_uwudocs(account_id)?,
            Err(_) => drop(self.inner.uwudocs.lock().unwrap().remove(account_id)),
            Ok(_) => {}
        }
        result
    }

    /// Drops the session, its cached client and the documents opened with it on this device.
    fn forget_uwudocs(&self, account_id: &str) -> Result<()> {
        self.inner.uwudocs.lock().unwrap().remove(account_id);
        self.inner.attachments.remove_prefixed(&format!("uwudocs-{account_id}-"));
        self.inner.secrets.delete(&entry(account_id))
    }

    /// When a mailbox goes or its UwUDocs is unlinked or relinked: its UwUDocs session too.
    pub(super) fn forget_uwudocs_quietly(&self, account_id: &str) {
        let _ = self.forget_uwudocs(account_id);
    }
}

/// Address and pinned key of a linked UwUDocs, when the server names both.
fn address(status: jmap_uwudocs::UwuDocsStatus) -> Option<(String, String)> {
    match (status.connected, status.url, status.server_key) {
        (true, Some(url), Some(key)) => Some((url, key)),
        _ => None,
    }
}

/// The type the preview goes by; UwUDocs' own `content_type` is not trusted for that.
fn mime_of(filename: &str) -> &'static str {
    match filename.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("eml") => "message/rfc822",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_uwumail_sources() {
        assert_eq!(parse_source("uwumail:e12"), Some(("e12".into(), None)));
        assert_eq!(parse_source("uwumail:e12/pab_4"), Some(("e12".into(), Some("pab_4".into()))));
        for bad in ["", "uwumail:", "other:e1", "uwumail:e1/", "uwumail:e 1", "uwumail:a/b/c"] {
            assert_eq!(parse_source(bad), None, "{bad}");
        }
    }

    #[test]
    fn document_ids_and_types() {
        assert!(valid_id(&"a1".repeat(32)));
        assert!(!valid_id("../x") && !valid_id("") && !valid_id(&"a".repeat(129)));
        assert_eq!(mime_of("Rechnung.PDF"), "application/pdf");
        assert_eq!(mime_of("Scan.jpeg"), "image/jpeg");
        assert_eq!(mime_of("mail.eml"), "message/rfc822");
        assert_eq!(mime_of("noext"), "application/octet-stream");
    }

    #[test]
    fn keeps_only_the_fields_the_view_shows() {
        let raw = serde_json::json!({ "title": 5, "sender": { "x": 1 }, "date": "2026-12-01", "kind": "invoice\u{7}",
            "invoice_number": " ", "total_cents": 1249, "extra": "x" });
        let fields = fields_from(&raw).unwrap();
        assert_eq!((fields.title, fields.sender, fields.invoice_number), (None, None, None));
        assert_eq!((fields.date.as_deref(), fields.kind.as_deref()), (Some("2026-12-01"), Some("invoice")));
        assert_eq!(fields.total_cents, Some(1249));
        assert_eq!(fields_from(&Value::Null), None);
    }

    #[test]
    fn an_ended_session_asks_to_sign_in_again() {
        assert_eq!(docs_error(uwudocs_core::Error::Unauthorized).code, ErrorCode::SignInAgain);
        assert_eq!(docs_error(uwudocs_core::Error::Network("x".into())).code, ErrorCode::ConnectionFailed);
        assert_eq!(docs_error(uwudocs_core::Error::KeyChanged).code, ErrorCode::InvalidInput);
    }
}
