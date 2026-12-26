//! Filing mail in UwUDocs, Paperless-ngx or Papra through a UwUMail server
//! (`urn:uwumail:jmap:uwudocs`, UwUMail-Server docs/jmap-uwudocs.md). The server holds the one
//! connection of the account and hands the files over; the app only connects it and asks it to file
//! a mail or one of its attachments. The token never comes back.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Error, ErrorCode, Result};
use crate::jmap::{Client, MethodError};

/// The server may take up to 120 seconds to hand a file to UwUDocs.
const SEND_WAIT: Duration = Duration::from_secs(150);

/// The document services this app knows, as the server names them.
const KINDS: [&str; 3] = ["uwudocs", "paperless", "papra"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UwuDocsStatus {
    pub connected: bool,
    /// Which service is connected (`uwudocs`, `paperless`, `papra`).
    pub kind: Option<String>,
    pub url: Option<String>,
    /// Papra's organization the files go to.
    pub organization_id: Option<String>,
    pub last_error: Option<String>,
    /// When it last filed something (RFC 3339, as the server writes it).
    pub last_sent_at: Option<String>,
}

/// No `Debug`: it carries a pairing code or a token.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UwuDocsPatch {
    /// A pairing code (`uwudocs1:…`) from UwUDocs; the server checks it.
    #[serde(default)]
    pub code: Option<String>,
    /// `paperless` or `papra`, connected with `url` and `token`.
    #[serde(default)]
    pub kind: Option<String>,
    /// The address of `kind`; alone, another address for the connected UwUDocs.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub organization_id: Option<String>,
    #[serde(default)]
    pub disconnect: bool,
}

/// What of one mail was filed already: the mail itself, and which attachments (the app's ids).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct UwuDocsFiled {
    pub mail: bool,
    pub attachments: Vec<String>,
}

/// The services a server's capability names; one without `kinds` knows only UwUDocs.
pub fn kinds(capability: &Value) -> Vec<String> {
    match capability.get("kinds").and_then(Value::as_array) {
        Some(named) => KINDS.iter().filter(|kind| named.contains(&json!(kind))).map(|kind| kind.to_string()).collect(),
        None => vec!["uwudocs".to_owned()],
    }
}

fn require(client: &Client) -> Result<()> {
    if client.session.uwudocs.is_empty() {
        return Err(Error::not_supported("This server files no mail in a document service."));
    }
    Ok(())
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
    let connected = raw.get("connected").and_then(Value::as_bool) == Some(true);
    // Servers from before there were several services name none.
    let kind = text(raw, "kind", 32).or_else(|| raw.get("kind").is_none().then(|| "uwudocs".to_owned()));
    UwuDocsStatus {
        connected,
        kind: kind.filter(|_| connected),
        url: text(raw, "url", 2048),
        organization_id: text(raw, "organizationId", 255),
        last_error: text(raw, "lastError", 1000),
        last_sent_at: text(raw, "lastSentAt", 64),
    }
}

pub async fn get(client: &Client) -> Result<UwuDocsStatus> {
    require(client)?;
    let responses = client.call(vec![("UwUDocs/get", json!({ "accountId": client.account_id() }))]).await?;
    Ok(status_from(responses.get(0, "UwUDocs/get").map_err(refusal)?))
}

/// Connects a service, changes the address of a UwUDocs connection, or disconnects.
pub async fn set(client: &Client, patch: &UwuDocsPatch) -> Result<UwuDocsStatus> {
    require(client)?;
    let mut arguments = set_arguments(patch, &client.session.uwudocs)?;
    arguments["accountId"] = json!(client.account_id());
    let responses = client.call(vec![("UwUDocs/set", arguments)]).await?;
    // The server answers like UwUDocs/get.
    Ok(status_from(responses.get(0, "UwUDocs/set").map_err(refusal)?))
}

fn set_arguments(patch: &UwuDocsPatch, kinds: &[String]) -> Result<Value> {
    fn given(field: &Option<String>) -> Option<&str> {
        field.as_deref().map(str::trim).filter(|value| !value.is_empty())
    }
    if patch.disconnect {
        return Ok(json!({ "disconnect": true }));
    }
    if let Some(code) = given(&patch.code) {
        let mut arguments = json!({ "code": code });
        // Where the server reaches UwUDocs, when that isn't the code's own address.
        if let Some(url) = given(&patch.url) {
            arguments["url"] = json!(url);
        }
        return Ok(arguments);
    }
    let Some(kind) = given(&patch.kind) else {
        return Ok(json!({ "url": given(&patch.url) }));
    };
    // An older server would take the address for UwUDocs' and ignore the rest.
    if !kinds.iter().any(|known| known == kind) {
        return Err(Error::not_supported("This server doesn't know this document service."));
    }
    let mut arguments = json!({ "kind": kind, "url": given(&patch.url), "token": given(&patch.token) });
    if let Some(organization_id) = given(&patch.organization_id) {
        arguments["organizationId"] = json!(organization_id);
    }
    Ok(arguments)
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

/// What of a mail (`email_id` as the server knows it) was filed: `None` for the whole mail, else an
/// attachment's blob.
pub async fn filed(client: &Client, email_id: &str) -> Result<Vec<Option<String>>> {
    require(client)?;
    let arguments = json!({ "accountId": client.account_id(), "emailIds": [email_id] });
    let responses = client.call(vec![("UwUDocs/filed", arguments)]).await?;
    Ok(filed_from(responses.get(0, "UwUDocs/filed").map_err(refusal)?, email_id))
}

fn filed_from(raw: &Value, email_id: &str) -> Vec<Option<String>> {
    let list = raw.get("list").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .filter(|entry| entry.get("emailId").and_then(Value::as_str) == Some(email_id))
        .map(|entry| text(entry, "blobId", 255))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_kinds_and_the_status() {
        assert_eq!(kinds(&json!({ "maxSizeFile": 1 })), ["uwudocs"], "a server from before there were several");
        assert_eq!(kinds(&json!({ "kinds": ["papra", "uwudocs", "other", 1] })), ["uwudocs", "papra"]);
        assert!(kinds(&json!({ "kinds": [] })).is_empty());

        let status = status_from(&json!({
            "connected": true, "kind": "papra", "url": "https://papra.example.com", "organizationId": "org_1",
            "lastError": "Zeitüberschreitung\n", "lastSentAt": "2026-12-15T08:00:00Z", "token": "never"
        }));
        assert!(status.connected);
        assert_eq!(status.kind.as_deref(), Some("papra"));
        assert_eq!(status.organization_id.as_deref(), Some("org_1"));
        assert_eq!(status.last_error.as_deref(), Some("Zeitüberschreitung"));
        assert_eq!(status_from(&json!({ "connected": true })).kind.as_deref(), Some("uwudocs"));
        assert_eq!(status_from(&json!({ "connected": false, "kind": null, "url": "" })), UwuDocsStatus::default());
    }

    #[test]
    fn a_token_only_goes_out_with_its_service() {
        let all = kinds(&json!({ "kinds": KINDS }));
        let set = |patch: Value, kinds: &[String]| set_arguments(&serde_json::from_value(patch).unwrap(), kinds);
        assert_eq!(set(json!({ "code": " uwudocs1:x " }), &all).unwrap(), json!({ "code": "uwudocs1:x" }));
        let elsewhere = json!({ "code": "uwudocs1:x", "url": "https://docs.example.com" });
        assert_eq!(set(elsewhere.clone(), &all).unwrap(), elsewhere);
        let papra =
            json!({ "kind": "papra", "url": "https://papra.example.com", "token": "t", "organizationId": "org_1" });
        assert_eq!(set(papra.clone(), &all).unwrap(), papra);
        let address = json!({ "url": "https://docs.example.com" });
        assert_eq!(set(json!({ "url": "https://docs.example.com", "token": "t" }), &all).unwrap(), address);
        assert_eq!(set(json!({ "disconnect": true, "url": "x" }), &all).unwrap(), json!({ "disconnect": true }));
        assert_eq!(set(papra, &kinds(&json!({}))).unwrap_err().code, ErrorCode::NotSupported);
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
        let raw = json!({ "list": [
            { "emailId": "e1", "blobId": null, "filedAt": "2026-12-15T08:00:00Z" },
            { "emailId": "e1", "blobId": "pab_2" },
            { "emailId": "e2", "blobId": "pab_3" },
            { "blobId": "pab_4" },
        ] });
        assert_eq!(filed_from(&raw, "e1"), [None, Some("pab_2".to_string())]);
        assert!(filed_from(&json!({}), "e1").is_empty());
    }
}
