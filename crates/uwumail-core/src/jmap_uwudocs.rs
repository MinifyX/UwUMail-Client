//! Filing mail in UwUDocs through a UwUMail server (`urn:uwumail:jmap:uwudocs`, UwUMail-Server
//! docs/jmap-uwudocs.md). The server holds the link (pairing code, intake token) and seals what it
//! sends; the app only pastes the code, switches automatic receipts and asks it to file a mail or
//! one of its attachments. The token never comes back.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Error, ErrorCode, Result};
use crate::jmap::{Client, MethodError};

/// The server may take up to 120 seconds to hand a file to UwUDocs.
const SEND_WAIT: Duration = Duration::from_secs(150);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UwuDocsStatus {
    pub connected: bool,
    pub url: Option<String>,
    pub auto_receipts: bool,
    pub last_error: Option<String>,
    /// When it last filed something (RFC 3339, as the server writes it).
    pub last_sent_at: Option<String>,
    /// UwUDocs' transport key (hex), to pin when this app talks to UwUDocs itself.
    pub server_key: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UwuDocsPatch {
    /// A pairing code (`uwudocs1:…`) from UwUDocs; the server checks it.
    #[serde(default)]
    pub code: Option<String>,
    /// Another address for the same UwUDocs, e.g. an internal one.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub auto_receipts: Option<bool>,
    #[serde(default)]
    pub disconnect: bool,
}

pub fn available(client: &Client) -> bool {
    client.session.uwudocs
}

fn require(client: &Client) -> Result<()> {
    if available(client) { Ok(()) } else { Err(Error::not_supported("This server files nothing in UwUDocs.")) }
}

/// The server's own words (German), bounded; never a sign-in problem, whatever its `type`.
fn refusal(error: MethodError) -> Error {
    let text: String = error.description.chars().filter(|c| !c.is_control()).take(300).collect();
    let text = if text.is_empty() { format!("UwUDocs: {}", error.kind) } else { text };
    if error.kind == "alreadyFiled" { Error::new(ErrorCode::AlreadyFiled, text) } else { Error::invalid(text) }
}

fn text(raw: &Value, key: &str, max: usize) -> Option<String> {
    raw.get(key)
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty() && t.len() <= max)
        .map(|t| t.replace(char::is_control, ""))
}

fn status_from(raw: &Value) -> UwuDocsStatus {
    UwuDocsStatus {
        connected: raw.get("connected").and_then(Value::as_bool) == Some(true),
        url: text(raw, "url", 2048),
        auto_receipts: raw.get("autoReceipts").and_then(Value::as_bool) == Some(true),
        last_error: text(raw, "lastError", 1000),
        last_sent_at: text(raw, "lastSentAt", 64),
        server_key: text(raw, "serverKey", 64)
            .filter(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())),
    }
}

pub async fn get(client: &Client) -> Result<UwuDocsStatus> {
    require(client)?;
    let responses = client.call(vec![("UwUDocs/get", json!({ "accountId": client.account_id() }))]).await?;
    Ok(status_from(responses.get(0, "UwUDocs/get").map_err(refusal)?))
}

/// Connects with a pairing code, changes the address or the automatic receipts, or disconnects.
pub async fn set(client: &Client, patch: &UwuDocsPatch) -> Result<UwuDocsStatus> {
    require(client)?;
    let mut arguments = json!({ "accountId": client.account_id() });
    if patch.disconnect {
        arguments["disconnect"] = json!(true);
    } else {
        if let Some(code) = patch.code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            arguments["code"] = json!(code);
        }
        if let Some(url) = patch.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
            arguments["url"] = json!(url);
        }
        if let Some(on) = patch.auto_receipts {
            arguments["autoReceipts"] = json!(on);
        }
    }
    let responses = client.call(vec![("UwUDocs/set", arguments)]).await?;
    // The server answers like UwUDocs/get.
    Ok(status_from(responses.get(0, "UwUDocs/set").map_err(refusal)?))
}

/// Files a mail (`email_id` as the server knows it) as `.eml`, or one attachment of it by `blob_id`.
/// What went there already is refused (`ErrorCode::AlreadyFiled`) unless `again`.
pub async fn send(client: &Client, email_id: &str, blob_id: Option<&str>, again: bool) -> Result<()> {
    require(client)?;
    let mut arguments = json!({ "accountId": client.account_id(), "emailId": email_id });
    if let Some(blob_id) = blob_id {
        arguments["blobId"] = json!(blob_id);
    }
    if again {
        arguments["again"] = json!(true);
    }
    let responses = client.call_within(vec![("UwUDocs/send", arguments)], SEND_WAIT).await?;
    responses.get(0, "UwUDocs/send").map_err(refusal)?;
    Ok(())
}

/// What of the account's mail went to UwUDocs, as `(emailId, blobId)` the server's ids; `blobId`
/// is `None` for a whole mail.
pub async fn filed(client: &Client) -> Result<Vec<(String, Option<String>)>> {
    require(client)?;
    let responses = client.call(vec![("UwUDocs/filed", json!({ "accountId": client.account_id() }))]).await?;
    Ok(filed_from(responses.get(0, "UwUDocs/filed").map_err(refusal)?))
}

fn filed_from(raw: &Value) -> Vec<(String, Option<String>)> {
    let list = raw.get("list").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(|entry| Some((text(entry, "emailId", 255)?, text(entry, "blobId", 255)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status_with_bounds() {
        let status = status_from(&json!({
            "connected": true, "url": "https://docs.example.com", "autoReceipts": true,
            "lastError": "Zeitüberschreitung\n", "lastSentAt": "2026-12-15T08:00:00Z", "token": "never"
        }));
        assert!(status.connected && status.auto_receipts);
        assert_eq!(status.url.as_deref(), Some("https://docs.example.com"));
        assert_eq!(status.last_error.as_deref(), Some("Zeitüberschreitung"));
        assert_eq!(status.last_sent_at.as_deref(), Some("2026-12-15T08:00:00Z"));
        assert_eq!(status.server_key, None);
        let key = "ab".repeat(32);
        assert_eq!(status_from(&json!({ "serverKey": key })).server_key, Some(key));
        assert_eq!(status_from(&json!({ "serverKey": "zz".repeat(32) })).server_key, None);
        assert_eq!(status_from(&json!({ "url": "" })), UwuDocsStatus::default());
    }

    #[test]
    fn refusals_keep_the_servers_words_and_never_sign_out() {
        let error = refusal(MethodError { kind: "forbidden".into(), description: "Kein gültiger Code.".into() });
        assert_eq!(error.code, crate::error::ErrorCode::InvalidInput);
        assert_eq!(error.message, "Kein gültiger Code.");
        assert_eq!(
            refusal(MethodError { kind: "serverFail".into(), description: String::new() }).message,
            "UwUDocs: serverFail"
        );
        let filed =
            refusal(MethodError { kind: "alreadyFiled".into(), description: "Das liegt schon in UwUDocs.".into() });
        assert_eq!(filed.code, ErrorCode::AlreadyFiled);
    }

    #[test]
    fn reads_what_was_filed() {
        let list = filed_from(&json!({ "list": [
            { "emailId": "e1", "blobId": null, "filedAt": "2026-12-15T08:00:00Z" },
            { "emailId": "e2", "blobId": "pab_2" },
            { "blobId": "pab_3" },
        ] }));
        assert_eq!(list, [("e1".to_string(), None), ("e2".to_string(), Some("pab_2".to_string()))]);
        assert!(filed_from(&json!({})).is_empty());
    }
}
