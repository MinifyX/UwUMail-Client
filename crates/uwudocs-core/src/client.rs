//! A blocking client for the sealed API. Every request is sealed to the server's transport key
//! (HPKE) and every reply must open with the key of that request, so a TLS proxy or a wrong
//! certificate sees and can change nothing. The key is pinned on first contact: the app stores
//! `server_key()` and passes it back on the next `connect`.

use std::collections::HashMap;
use std::io::Read as _;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use uwudocs_crypto::transport::seal_request;
use zeroize::Zeroizing;

use crate::wire::{IntakeHead, RequestHead, ResponseHead, frame, unframe};

/// The server takes up to 100 MiB; its reply carries a little more.
const MAX_REPLY: u64 = 101 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The server could not be reached.
    Network(String),
    /// The server answers with another key than the pinned one: another server, or someone in between.
    KeyChanged,
    /// Wrong name or password, or the session ended.
    Unauthorized,
    TooManyAttempts,
    NotFound,
    /// Any other refusal, with the server's reason.
    Server {
        status: u16,
        message: String,
        /// False when the refusal came unsealed (a proxy, or the server before opening the
        /// request): not authenticated, and often temporary.
        sealed: bool,
    },
    /// The reply did not open or made no sense.
    Protocol(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Network(e) => write!(f, "Server nicht erreichbar: {e}"),
            Error::KeyChanged => f.write_str(
                "Der Schlüssel des Servers hat sich geändert. Das kann ein Angriff sein; verbinde dich nur neu, wenn du den Server selbst neu aufgesetzt hast.",
            ),
            Error::Unauthorized => f.write_str("Name oder Passwort stimmt nicht, oder die Sitzung ist abgelaufen."),
            Error::TooManyAttempts => f.write_str("Zu viele Fehlversuche. Bitte später noch einmal versuchen."),
            Error::NotFound => f.write_str("Nicht gefunden."),
            Error::Server { status, message, .. } => write!(f, "Der Server lehnt ab ({status}): {message}"),
            Error::Protocol(e) => write!(f, "Unerwartete Antwort vom Server: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// One document as the list shows it. Fields past `created_at` default when a server leaves them out.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Document {
    pub id: String,
    pub filename: String,
    pub content_type: String,
    /// Unix seconds.
    pub created_at: i64,
    /// `pending`, `done` or `unreadable`.
    #[serde(default)]
    pub status: String,
    /// What was recognised (title, sender, date, total_cents, ...), `null` while pending. Kept as
    /// JSON so a server with newer kinds or fields does not break an older app.
    #[serde(default)]
    pub fields: Option<Value>,
    /// Ids of the areas (see `areas()`) it sits in.
    #[serde(default)]
    pub areas: Vec<String>,
    /// The areas were chosen by hand; otherwise sorted automatically.
    #[serde(default)]
    pub area_by_hand: bool,
    /// Where the intake agent took it from, e.g. `uwumail:<emailId>/<blobId>`.
    #[serde(default)]
    pub source: Option<String>,
}

/// An area documents are sorted into.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Area {
    pub id: String,
    pub name: String,
    /// Words that put a document into this area.
    #[serde(default)]
    pub words: Vec<String>,
}

/// A connection to one server. Cheap to clone; clones share the login.
#[derive(Clone)]
pub struct Client {
    base: String,
    server_key: Vec<u8>,
    agent: ureq::Agent,
    token: Arc<Mutex<Option<Zeroizing<String>>>>,
}

impl Client {
    /// Fetches the server's transport key. With `pinned` (hex, from an earlier `server_key()`),
    /// a different key is refused with `Error::KeyChanged`.
    pub fn connect(base_url: &str, pinned: Option<&str>) -> Result<Self, Error> {
        let base = base_url.trim().trim_end_matches('/').to_owned();
        // With a pinned key the sealed channel is authenticated; only first contact needs a safe path.
        let plain_ok = pinned.is_some() || base.strip_prefix("http://").is_some_and(is_local_host);
        if !(base.starts_with("https://") || base.starts_with("http://") && plain_ok) {
            return Err(Error::Network(
                "die Adresse muss mit https:// beginnen (http:// nur für localhost und private IP-Adressen)".into(),
            ));
        }
        // Per read and write, not for the whole request: a large upload over a slow line may take long.
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(60))
            .timeout_write(Duration::from_secs(60))
            .build();
        let text = agent.get(&format!("{base}/api/server-key")).call().map_err(network)?.into_string();
        let v: Value = text
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or(Error::Protocol("kein UwUDocs-Server unter dieser Adresse"))?;
        let server_key = v["public_key"]
            .as_str()
            .and_then(from_hex)
            .filter(|k| k.len() == 32)
            .ok_or(Error::Protocol("kein UwUDocs-Server unter dieser Adresse"))?;
        if pinned.is_some_and(|p| from_hex(p.trim()).as_deref() != Some(&server_key[..])) {
            return Err(Error::KeyChanged);
        }
        Ok(Self { base, server_key, agent, token: Arc::default() })
    }

    /// The transport key to pin, as hex.
    pub fn server_key(&self) -> String {
        self.server_key.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    pub fn logged_in(&self) -> bool {
        self.token.lock().expect("token lock").is_some()
    }

    /// The session token, for the app to keep (e.g. in the OS keychain). Sessions end on the
    /// server after 30 idle days or at logout; then calls fail with `Error::Unauthorized`.
    pub fn token(&self) -> Option<Zeroizing<String>> {
        self.token.lock().expect("token lock").clone()
    }

    /// Takes up a session kept from an earlier `token()`, without logging in again.
    pub fn set_token(&self, token: &str) {
        *self.token.lock().expect("token lock") = Some(Zeroizing::new(token.to_owned()));
    }

    /// Creates the first account with the one-time code from the server log. Returns the
    /// recovery key, shown this once. Does not log in.
    pub fn setup(&self, name: &str, password: &str, setup_code: &str) -> Result<Zeroizing<String>, Error> {
        let v = self.json("/api/setup", json!({ "name": name, "password": password, "setup_code": setup_code }))?;
        v["recovery_key"]
            .as_str()
            .map(|k| Zeroizing::new(k.to_owned()))
            .ok_or(Error::Protocol("kein Wiederherstellungsschlüssel"))
    }

    pub fn login(&self, name: &str, password: &str) -> Result<(), Error> {
        let v = self.json("/api/login", json!({ "name": name, "password": password }))?;
        self.take_token(&v)
    }

    /// Sets a new password with the recovery key and logs in.
    pub fn recover(&self, name: &str, recovery_key: &str, new_password: &str) -> Result<(), Error> {
        let v = self.json(
            "/api/recover",
            json!({ "name": name, "recovery_key": recovery_key, "new_password": new_password }),
        )?;
        self.take_token(&v)
    }

    /// Ends the session on the server; locally it ends either way.
    pub fn logout(&self) -> Result<(), Error> {
        let result = self.call("POST", "/api/logout", &[], &[]).map(drop);
        *self.token.lock().expect("token lock") = None;
        result
    }

    /// Newest first.
    pub fn documents(&self) -> Result<Vec<Document>, Error> {
        let body = self.call("GET", "/api/documents", &[], &[])?;
        #[derive(Deserialize)]
        struct List {
            documents: Vec<Document>,
        }
        serde_json::from_slice::<List>(&body).map(|l| l.documents).map_err(|_| Error::Protocol("Liste unlesbar"))
    }

    pub fn areas(&self) -> Result<Vec<Area>, Error> {
        let body = self.call("GET", "/api/areas", &[], &[])?;
        #[derive(Deserialize)]
        struct List {
            areas: Vec<Area>,
        }
        serde_json::from_slice::<List>(&body).map(|l| l.areas).map_err(|_| Error::Protocol("Bereiche unlesbar"))
    }

    /// Puts the document into these areas by hand (`Some(&[])`: into none); `None` hands it back
    /// to automatic sorting.
    pub fn set_area(&self, id: &str, areas: Option<&[String]>) -> Result<(), Error> {
        let body = json!({ "areas": areas }).to_string();
        let path = format!("/api/documents/{}/area", percent_encode(id));
        self.call("PUT", &path, &[("content-type", "application/json")], body.as_bytes()).map(drop)
    }

    /// Returns the new document's id.
    pub fn upload(&self, filename: &str, content_type: &str, bytes: &[u8]) -> Result<String, Error> {
        self.upload_dated(filename, content_type, bytes, None)
    }

    /// Like `upload`, keeping the date (Unix seconds) the document had elsewhere, for imports.
    pub fn upload_dated(
        &self,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
        created_at: Option<i64>,
    ) -> Result<String, Error> {
        let name = percent_encode(filename);
        let date = created_at.map(|t| t.to_string());
        let mut headers = vec![("x-filename", name.as_str()), ("content-type", content_type)];
        if let Some(date) = &date {
            headers.push(("x-created-at", date));
        }
        let body = self.call("POST", "/api/documents", &headers, bytes)?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| Error::Protocol("Antwort unlesbar"))?;
        v["id"].as_str().map(str::to_owned).ok_or(Error::Protocol("keine Dokument-ID"))
    }

    /// How far reading the document got: `pending`, `done` or `unreadable`.
    pub fn status(&self, id: &str) -> Result<String, Error> {
        let body = self.call("GET", &format!("/api/documents/{}/details", percent_encode(id)), &[], &[])?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| Error::Protocol("Antwort unlesbar"))?;
        v["status"].as_str().map(str::to_owned).ok_or(Error::Protocol("kein Status"))
    }

    pub fn download(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.call("GET", &format!("/api/documents/{}", percent_encode(id)), &[], &[])
    }

    pub fn delete(&self, id: &str) -> Result<(), Error> {
        self.call("DELETE", &format!("/api/documents/{}", percent_encode(id)), &[], &[]).map(drop)
    }

    /// Logged in: a new token for the intake agent and the owner's intake key (hex), to seal to.
    pub fn pair_agent(&self) -> Result<(Zeroizing<String>, String), Error> {
        let v = self.json("/api/intake/pair", json!({}))?;
        match (v["token"].as_str(), v["public_key"].as_str()) {
            (Some(t), Some(k)) => Ok((Zeroizing::new(t.to_owned()), k.to_owned())),
            _ => Err(Error::Protocol("keine Agent-Daten")),
        }
    }

    /// Logged in: every agent token stops working.
    pub fn revoke_agents(&self) -> Result<(), Error> {
        self.json("/api/intake/revoke", json!({})).map(drop)
    }

    /// The intake agent, without login: seals the file to the owner's intake key, so the server
    /// can only read it once the owner is logged in.
    pub fn send_to_inbox(
        &self,
        agent_token: &str,
        intake_key: &str,
        head: &IntakeHead,
        bytes: &[u8],
    ) -> Result<(), Error> {
        let key = from_hex(intake_key.trim())
            .filter(|k| k.len() == 32)
            .ok_or(Error::Protocol("Eingangsschlüssel ungültig"))?;
        let head = serde_json::to_vec(head).expect("serializable head");
        let plain = Zeroizing::new(frame(&head, bytes));
        let (sealed, _) = seal_request(&key, &plain).map_err(|_| Error::Protocol("Eingangsschlüssel ungültig"))?;
        drop(plain);
        self.call("POST", "/api/intake", &[("x-intake-token", agent_token)], &sealed).map(drop)
    }

    fn take_token(&self, v: &Value) -> Result<(), Error> {
        let token = v["token"].as_str().ok_or(Error::Protocol("keine Sitzung"))?;
        *self.token.lock().expect("token lock") = Some(Zeroizing::new(token.to_owned()));
        Ok(())
    }

    fn json(&self, path: &str, body: Value) -> Result<Value, Error> {
        let body = Zeroizing::new(body.to_string());
        let reply = self.call("POST", path, &[("content-type", "application/json")], body.as_bytes())?;
        serde_json::from_slice(&reply).map_err(|_| Error::Protocol("Antwort unlesbar"))
    }

    /// One sealed round trip. Returns the body of a 2xx reply.
    fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, Error> {
        let mut head = RequestHead {
            method: method.to_owned(),
            path: path.to_owned(),
            headers: headers.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect::<HashMap<_, _>>(),
            ts: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX)),
        };
        if let Some(token) = self.token.lock().expect("token lock").as_ref() {
            head.headers.insert("authorization".into(), format!("Bearer {}", token.as_str()));
        }
        let head = Zeroizing::new(serde_json::to_vec(&head).expect("serializable head"));
        let plain = Zeroizing::new(frame(&head, body));
        let (wire, reply_key) =
            seal_request(&self.server_key, &plain).map_err(|_| Error::Protocol("Schlüssel ungültig"))?;
        drop(plain);

        let res = self
            .agent
            .post(&format!("{}/api/sealed", self.base))
            .set("content-type", "application/octet-stream")
            .send_bytes(&wire);
        let res = match res {
            Ok(res) => res,
            // Refusals before the request was opened (busy, unreadable) come unsealed: shown, never trusted.
            Err(ureq::Error::Status(status, res)) => {
                let message = res.into_string().unwrap_or_default().chars().take(200).collect();
                return Err(Error::Server { status, message, sealed: false });
            }
            Err(e) => return Err(network(e)),
        };
        let mut sealed = Vec::new();
        res.into_reader().take(MAX_REPLY).read_to_end(&mut sealed).map_err(|e| Error::Network(e.to_string()))?;
        let plain = reply_key.open(&sealed).map_err(|_| Error::Protocol("Antwort nicht vom gepinnten Server"))?;
        let (head, body) = unframe(&plain).ok_or(Error::Protocol("Antwort beschädigt"))?;
        let head: ResponseHead = serde_json::from_slice(head).map_err(|_| Error::Protocol("Antwort beschädigt"))?;
        if (200..300).contains(&head.status) {
            return Ok(Zeroizing::new(body.to_vec()));
        }
        if head.status == 401 {
            // The session is gone on the server (restart, idle): forget it here too.
            *self.token.lock().expect("token lock") = None;
        }
        let message = serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| String::from_utf8_lossy(body).chars().take(200).collect());
        Err(match head.status {
            401 => Error::Unauthorized,
            404 => Error::NotFound,
            429 => Error::TooManyAttempts,
            status => Error::Server { status, message, sealed: true },
        })
    }
}

fn network(e: ureq::Error) -> Error {
    match e {
        ureq::Error::Status(status, _) => {
            Error::Server { status, message: "keine UwUDocs-Antwort".into(), sealed: false }
        }
        ureq::Error::Transport(t) => Error::Network(t.to_string()),
    }
}

/// Plain http only where no one else sits on the path: this host, or a literal private address.
/// Anywhere else an attacker could hand out their own transport key on first contact.
fn is_local_host(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => host.eq_ignore_ascii_case("localhost"),
    }
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_only_for_local_hosts() {
        for ok in ["127.0.0.1:8080/", "localhost", "192.168.1.5", "10.0.0.2:80/x", "[::1]:8080", "[fd00::1]"] {
            assert!(is_local_host(ok), "{ok}");
        }
        for bad in ["docs.example.com", "203.0.113.5", "[2001:db8::1]:80", "127.0.0.1.example.com", "a@docs.test"] {
            assert!(!is_local_host(bad), "{bad}");
        }
        assert!(matches!(Client::connect("http://docs.example.com", None), Err(Error::Network(_))));
    }
}
