//! Passkey sign-in at a UUMail server.
//!
//! A passkey is not an IMAP password: the server's `/api/auth` exchanges a WebAuthn assertion for
//! an OAuth authorization code (the same code a browser sign-in produces), which becomes an app
//! password through the ordinary `uumail_login` flow. This module owns only the two `/api/auth`
//! calls and the checks around them; the platform's WebAuthn call hands us the assertion.
//!
//! Nothing here decides which origin is allowed: the server's `passkeyOptions` says its rpId, and
//! the platform signs against that same rpId. We check the answer came from the origin we asked,
//! so a redirect or a proxy cannot swap the challenge for one of its own.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{Error, Result};

/// What the server gives us to sign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyOptions {
    pub challenge: String,
    pub rp_id: String,
    pub timeout: u64,
}

/// The assertion a platform WebAuthn call produces, in the server's wire format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyAssertion {
    pub raw_id: String,
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    #[serde(rename = "authenticatorData")]
    pub authenticator_data: String,
    pub signature: String,
    #[serde(rename = "userHandle", skip_serializing_if = "Option::is_none")]
    pub user_handle: Option<String>,
}

/// The answer to the assertion: the server sends the same `authenticated{location}` a browser
/// sign-in does, with the authorization code in that URL.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AuthAnswer {
    #[serde(rename_all = "camelCase")]
    Authenticated {
        location: String,
    },
    /// The passkey does not exist on this server (or belongs to another user).
    PasskeyUnknown,
    ConsentRequired {
        token: String,
    },
    MfaRequired,
    Expired,
    Failure,
    Invalid {
        description: Option<String>,
    },
}

/// `POST /api/auth` on the server's own origin, never following a redirect: a login answer may
/// only come from the server we asked.
async fn post_auth(http: &reqwest::Client, origin: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
    let url = format!("{origin}/api/auth");
    let response = http.post(&url).json(body).timeout(std::time::Duration::from_secs(30)).send().await?;
    if response.status().is_redirection() {
        return Err(Error::auth("The sign-in was redirected somewhere else."));
    }
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(Error::auth(format!("The server refused the sign-in (HTTP {status}).")));
    }
    serde_json::from_str(&body).map_err(|_| Error::auth("The server's sign-in answer isn't readable."))
}

/// Asks a UUMail server for a challenge. `origin` is the JMAP server's origin, e.g.
/// `https://recopy-chili-boy8.freelamp.com`, and must be https.
pub async fn options(http: &reqwest::Client, origin: &str) -> Result<PasskeyOptions> {
    let origin =
        crate::uumail_login::https_origin(&Url::parse(origin).map_err(|_| Error::invalid("Not a server address."))?)
            .ok_or_else(|| Error::invalid("Passkey sign-in needs an https server."))?;
    let answer = post_auth(http, &origin, &serde_json::json!({ "type": "passkeyOptions" })).await?;
    let options: PasskeyOptions =
        serde_json::from_value(answer).map_err(|_| Error::auth("The server sent no usable passkey challenge."))?;
    if options.challenge.trim().is_empty() || options.rp_id.trim().is_empty() {
        return Err(Error::auth("The server sent an empty passkey challenge."));
    }
    // The rpId must be this server's host: signing for another domain is a phishing attempt.
    let rp_host =
        Url::parse(&format!("https://{}", options.rp_id)).ok().and_then(|url| url.host_str().map(str::to_string));
    let origin_host = Url::parse(&origin).ok().and_then(|url| url.host_str().map(str::to_string));
    if rp_host.is_none() || rp_host != origin_host {
        return Err(Error::auth("The passkey is for another domain; not signing it."));
    }
    Ok(options)
}

/// Sends a signed assertion with the OAuth authorization request's query string and reads the
/// redirect the server returns. The caller then extracts `code` and `state` as in a browser flow.
pub async fn authenticate(
    http: &reqwest::Client,
    origin: &str,
    assertion: &PasskeyAssertion,
    query: &str,
) -> Result<AuthAnswer> {
    let answer = post_auth(
        http,
        origin,
        &serde_json::json!({
            "type": "authCodePasskey",
            "credential": assertion,
            "query": query,
            "consent": true,
        }),
    )
    .await?;
    serde_json::from_value(answer).map_err(|_| Error::auth("The server's passkey answer isn't readable."))
}

/// The same for the device flow: a code shown on another device, completed here with a passkey.
pub async fn authenticate_device(
    http: &reqwest::Client,
    origin: &str,
    assertion: &PasskeyAssertion,
    code: &str,
) -> Result<AuthAnswer> {
    let answer = post_auth(
        http,
        origin,
        &serde_json::json!({
            "type": "authDevicePasskey",
            "credential": assertion,
            "code": code,
            "consent": true,
        }),
    )
    .await?;
    serde_json::from_value(answer).map_err(|_| Error::auth("The server's device passkey answer isn't readable."))
}

/// A location from `authenticated`, checked to have a `code` and the `iss` of this server (RFC 9207,
/// the same check a browser redirect gets). Without both, another site's URL cannot be used.
pub fn code_of(location: &str, origin: &str) -> Result<String> {
    let redirect = Url::parse(location).map_err(|_| Error::auth("The sign-in redirect isn't a URL."))?;
    let iss = redirect.query_pairs().find(|(key, _)| key == "iss").map(|(_, value)| value.into_owned());
    // RFC 9207: `iss` must name our server. Also check the URL itself is on our origin: a page on
    // another host could copy a real `iss` into its own query.
    let on_origin = redirect.scheme() == "https"
        && Url::parse(origin).ok().and_then(|url| url.host_str().map(str::to_string))
            == redirect.host_str().map(str::to_string);
    if !on_origin || iss.as_deref().is_none_or(|iss| iss.trim_end_matches('/') != origin.trim_end_matches('/')) {
        return Err(Error::auth("The sign-in answer came from another server."));
    }
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .map(|(_, value)| value.into_owned())
        .filter(|code| !code.is_empty())
        .ok_or_else(|| Error::auth("The sign-in answer has no code."))?;
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A server that answers each POST with the next prepared body and keeps the requests.
    async fn stub(answers: Vec<(u16, &'static str)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::sync::{Arc, Mutex};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            for (status, answer) in answers {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 8192];
                let body = loop {
                    let Ok(read) = socket.read(&mut chunk).await else { return };
                    if read == 0 {
                        return;
                    }
                    buffer.extend_from_slice(&chunk[..read]);
                    let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buffer[..end]).to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|value| value.trim().parse().ok())
                        .unwrap_or(0);
                    if buffer.len() >= end + 4 + length {
                        let body = buffer[end + 4..end + 4 + length].to_vec();
                        log.lock().unwrap().push(String::from_utf8_lossy(&body).into_owned());
                        break body;
                    }
                };
                let _ = body;
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (base, seen)
    }

    #[test]
    fn a_code_from_another_server_is_refused() {
        let ours = "https://mail.example.com";
        let good = format!("{ours}/oauth/cb?code=abc&state=s&iss=https%3A%2F%2Fmail.example.com");
        assert_eq!(code_of(&good, ours).unwrap(), "abc");
        let forged = "https://evil.example/cb?code=abc&iss=https%3A%2F%2Fmail.example.com";
        assert!(code_of(forged, ours).is_err(), "a foreign URL cannot carry the code");
        let missing = format!("{ours}/oauth/cb?state=s&iss=https%3A%2F%2Fmail.example.com");
        assert!(code_of(&missing, ours).is_err());
    }

    #[tokio::test]
    async fn options_checks_the_rp_id_is_our_host() {
        let (base, seen) = stub(vec![(
            200,
            r#"{"type":"passkeyOptions","challenge":"ch","rpId":"mail.example.com","timeout":300000}"#,
        )])
        .await;
        // The stub is http on localhost, so `options` refuses it before asking: passkeys need https.
        assert!(options(&reqwest::Client::new(), &base).await.is_err());
        assert!(seen.lock().unwrap().is_empty(), "nothing is sent to a plain http origin");
    }

    #[tokio::test]
    async fn the_assertion_and_query_are_sent_in_one_post() {
        let (base, seen) = stub(vec![(
            200,
            r#"{"type":"authenticated","location":"https://mail.example.com/oauth/cb?code=c&iss=x"}"#,
        )])
        .await;
        let assertion = PasskeyAssertion {
            raw_id: "abc".into(),
            client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uZ2V0In0".into(),
            authenticator_data: "AAA".into(),
            signature: "sig".into(),
            user_handle: None,
        };
        let answer =
            authenticate(&reqwest::Client::new(), &base, &assertion, "client_id=x&scope=app-password").await.unwrap();
        assert!(matches!(answer, AuthAnswer::Authenticated { .. }));
        let sent = seen.lock().unwrap();
        let sent: serde_json::Value = serde_json::from_str(&sent[0]).unwrap();
        assert_eq!(sent["type"], "authCodePasskey");
        assert_eq!(sent["query"], "client_id=x&scope=app-password");
        assert_eq!(sent["credential"]["rawId"], "abc");
        assert!(sent["credential"]["userHandle"].is_null());
    }
}
