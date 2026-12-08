//! The Miniflux side of the feeds: what the server keeps, and how to change it.
//!
//! UUMail does not fetch feeds: a Miniflux server does that, and this module only speaks its
//! REST API — categories, feeds, entries, read marks and bookmarks. Everything here is a thin,
//! typed wrapper, so the engine above can stay free of HTTP details.

use std::time::Duration;

use serde_json::{Value, json};
use url::Url;

use crate::error::{Error, Result};

/// How long a request may take; a feeds server that hangs must not hang the reader.
const TIMEOUT: Duration = Duration::from_secs(20);
/// How many entries one page holds; Miniflux allows at most 100 by default.
pub const PAGE: usize = 100;

/// A category, with what is unread in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub id: i64,
    pub title: String,
    pub unread: i64,
    pub feed_count: i64,
}

/// One subscription, as the server knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub id: i64,
    pub title: String,
    pub feed_url: String,
    pub site_url: Option<String>,
    pub category_id: Option<i64>,
    pub icon_id: Option<i64>,
    /// What the server last failed to do with the feed, e.g. a parser error.
    pub error: Option<String>,
    /// Unread entries, from the counters.
    pub unread: i64,
}

/// One article.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub feed_id: i64,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    /// Unix seconds.
    pub published_at: i64,
    /// The article's HTML, as the server rewrote it (scraper rules, media proxy) — untrusted.
    pub content: String,
    pub reading_time: i64,
    pub starred: bool,
    pub read: bool,
}

/// What a category or a feed holds, and what is unread in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    pub categories: Vec<Category>,
    pub feeds: Vec<Feed>,
}

/// Which entries the reader wants.
#[derive(Debug, Clone, Default)]
pub struct EntriesQuery {
    /// Only unread (`Some(false)`), only read (`Some(true)`), or both (`None`).
    pub read: Option<bool>,
    /// Only starred entries.
    pub starred: bool,
    pub feed_id: Option<i64>,
    pub category_id: Option<i64>,
    /// A search for the server's full text, when the local cache is not enough.
    pub search: Option<String>,
    /// Only entries with an id above this one: the sync cursor.
    pub after_entry_id: Option<i64>,
    pub limit: usize,
    pub offset: usize,
}

/// What "mark everything as read" applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadScope {
    Feed(i64),
    Category(i64),
    /// Everything of the signed-in user.
    All(i64),
}

/// A signed-in Miniflux server.
pub struct Miniflux {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Miniflux {
    /// A client for a server address and an API token. The address must be https, or plain
    /// http on this machine or the local network — the token goes over the wire.
    pub fn new(base_url: &str, token: impl Into<String>) -> Result<Self> {
        let base = checked_base(base_url)?;
        let http = crate::tls::http_client()?
            .timeout(TIMEOUT)
            .user_agent(concat!("UUMail/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| Error::internal(format!("HTTP client setup failed: {error}")))?;
        Ok(Self { http, base, token: token.into() })
    }

    /// The address as it is used, without a trailing slash.
    pub fn base_url(&self) -> &str {
        &self.base
    }

    /// The signed-in user's id, for "mark everything as read". Doubles as a credential check.
    pub async fn user_id(&self) -> Result<i64> {
        let me = self.get("me").await?;
        me.get("id").and_then(Value::as_i64).ok_or_else(|| Error::auth("The Miniflux server sent no user."))
    }

    /// Categories with their unread counts, and feeds, in one look.
    pub async fn tree(&self) -> Result<Tree> {
        let categories = self.get("categories?counts=true").await?;
        let feeds = self.get("feeds").await?;
        let counters = self.get("feeds/counters").await.unwrap_or(Value::Null);
        let unreads = counters.get("unreads");
        let unread_of = |id: i64| unreads.and_then(|map| map.get(id.to_string())).and_then(Value::as_i64).unwrap_or(0);
        let categories = categories
            .as_array()
            .ok_or_else(|| self.bad_answer())?
            .iter()
            .map(|category| Category {
                id: number(category, "id"),
                title: text(category, "title"),
                unread: category.get("total_unread").and_then(Value::as_i64).unwrap_or(0),
                feed_count: category.get("feed_count").and_then(Value::as_i64).unwrap_or(0),
            })
            .collect();
        let feeds = feeds
            .as_array()
            .ok_or_else(|| self.bad_answer())?
            .iter()
            .map(|feed| {
                let error = feed.get("parsing_error_message").and_then(Value::as_str).unwrap_or_default();
                Feed {
                    id: number(feed, "id"),
                    title: text(feed, "title"),
                    feed_url: text(feed, "feed_url"),
                    site_url: feed
                        .get("site_url")
                        .and_then(Value::as_str)
                        .filter(|url| !url.is_empty())
                        .map(String::from),
                    category_id: feed.get("category").and_then(|c| c.get("id")).and_then(Value::as_i64),
                    icon_id: feed.get("icon").and_then(|i| i.get("icon_id")).and_then(Value::as_i64),
                    error: (!error.is_empty()).then(|| error.to_string()),
                    unread: unread_of(number(feed, "id")),
                }
            })
            .collect();
        Ok(Tree { categories, feeds })
    }

    /// The unread count of every feed, cheap enough to ask often.
    pub async fn unread_counts(&self) -> Result<Vec<(i64, i64)>> {
        let counters = self.get("feeds/counters").await?;
        let mut counts: Vec<(i64, i64)> = counters
            .get("unreads")
            .and_then(Value::as_object)
            .map(|map| map.iter().filter_map(|(id, count)| Some((id.parse::<i64>().ok()?, count.as_i64()?))).collect())
            .unwrap_or_default();
        counts.sort_by_key(|(id, _)| *id);
        Ok(counts)
    }

    /// One page of entries, newest first.
    pub async fn entries(&self, query: &EntriesQuery) -> Result<Vec<Entry>> {
        // A cursor walks forward by id; everything else is the newest first by publication.
        let mut url = match query.after_entry_id {
            Some(after) => {
                format!("entries?order=id&direction=asc&after_entry_id={after}&limit={}", query.limit.min(PAGE))
            }
            None => format!("entries?order=published_at&direction=desc&limit={}", query.limit.min(PAGE)),
        };
        match query.read {
            Some(true) => url.push_str("&status=read"),
            Some(false) => url.push_str("&status=unread"),
            None => {}
        }
        if query.starred {
            url.push_str("&starred=true");
        }
        if let Some(feed) = query.feed_id {
            url.push_str(&format!("&feed_id={feed}"));
        }
        if let Some(category) = query.category_id {
            url.push_str(&format!("&category_id={category}"));
        }
        if let Some(search) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            url.push_str(&format!("&search={}", urlencode(search)));
        }
        if query.offset > 0 {
            url.push_str(&format!("&offset={}", query.offset));
        }
        let answer = self.get(&url).await?;
        let entries = answer.get("entries").and_then(Value::as_array).ok_or_else(|| self.bad_answer())?;
        Ok(entries.iter().map(entry_from).collect())
    }

    /// The ids the server still counts as unread in a scope. Used to put the local mirror right
    /// when someone read (or unread) articles elsewhere — in the web UI, on another device, or by
    /// a rule on the server.
    pub async fn unread_ids(&self, feed: Option<i64>, category: Option<i64>, limit: usize) -> Result<Vec<i64>> {
        let mut url = format!("entries?status=unread&order=id&direction=desc&limit={}", limit.min(PAGE));
        if let Some(feed) = feed {
            url.push_str(&format!("&feed_id={feed}"));
        }
        if let Some(category) = category {
            url.push_str(&format!("&category_id={category}"));
        }
        let answer = self.get(&url).await?;
        let entries = answer.get("entries").and_then(Value::as_array).ok_or_else(|| self.bad_answer())?;
        Ok(entries.iter().filter_map(|entry| entry.get("id").and_then(Value::as_i64)).collect())
    }

    /// The ids the server has bookmarked.
    pub async fn starred_ids(&self, limit: usize) -> Result<Vec<i64>> {
        let url = format!("entries?starred=true&order=id&direction=desc&limit={}", limit.min(PAGE));
        let answer = self.get(&url).await?;
        let entries = answer.get("entries").and_then(Value::as_array).ok_or_else(|| self.bad_answer())?;
        Ok(entries.iter().filter_map(|entry| entry.get("id").and_then(Value::as_i64)).collect())
    }

    /// One entry with its full content, for reading.
    pub async fn entry(&self, id: i64) -> Result<Entry> {
        Ok(entry_from(&self.get(&format!("entries/{id}")).await?))
    }

    /// Marks entries read or unread.
    pub async fn set_read(&self, ids: &[i64], read: bool) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        self.send(
            reqwest::Method::PUT,
            "entries",
            Some(json!({ "entry_ids": ids, "status": if read { "read" } else { "unread" } })),
        )
        .await
        .map(|_| ())
    }

    /// Flips one entry's bookmark. Miniflux has no "set", only toggle, so the caller passes the
    /// state it wants and this asks nothing.
    pub async fn set_bookmark(&self, ids: &[i64], starred: bool) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        // Since 2.3.2 one call can set the state for many entries at once; older servers only
        // know the toggle, which then needs one request per entry.
        let body = json!({ "entry_ids": ids, "starred": starred });
        match self.send(reqwest::Method::PUT, "entries", Some(body)).await {
            Ok(_) => Ok(()),
            Err(error) if error.code == crate::error::ErrorCode::InvalidInput => {
                for id in ids {
                    self.send(reqwest::Method::PUT, &format!("entries/{id}/bookmark"), None).await?;
                }
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Marks a whole feed, a whole category or everything as read.
    pub async fn mark_all_read(&self, scope: ReadScope) -> Result<()> {
        let path = match scope {
            ReadScope::Feed(id) => format!("feeds/{id}/mark-all-as-read"),
            ReadScope::Category(id) => format!("categories/{id}/mark-all-as-read"),
            ReadScope::All(user) => format!("users/{user}/mark-all-as-read"),
        };
        self.send(reqwest::Method::PUT, &path, None).await.map(|_| ())
    }

    /// Asks the server to fetch all feeds now (it does so in the background).
    pub async fn refresh(&self) -> Result<()> {
        self.send(reqwest::Method::PUT, "feeds/refresh", None).await.map(|_| ())
    }

    /// A feed's icon as PNG bytes, or nothing when it has none.
    pub async fn icon(&self, icon_id: i64) -> Result<Option<Vec<u8>>> {
        let answer = match self.get(&format!("icons/{icon_id}")).await {
            Ok(answer) => answer,
            Err(error) if error.code == crate::error::ErrorCode::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        // `"data": "image/png;base64,iVBOR…"`
        let data = answer.get("data").and_then(Value::as_str).unwrap_or_default();
        let encoded = data.split_once("base64,").map(|(_, rest)| rest).unwrap_or_default();
        Ok(base64_decode(encoded).filter(|bytes| !bytes.is_empty()))
    }

    async fn get(&self, path: &str) -> Result<Value> {
        self.send(reqwest::Method::GET, path, None).await
    }

    async fn send(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let url = format!("{}/v1/{}", self.base, path);
        let mut request = self.http.request(method, &url).header("X-Auth-Token", &self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let answer = request.send().await.map_err(|error| {
            if error.is_timeout() {
                Error::connection("The Miniflux server took too long to answer.")
            } else {
                Error::connection(format!("Couldn't reach the Miniflux server: {error}"))
            }
        })?;
        let status = answer.status();
        let body = answer.text().await.unwrap_or_default();
        if status.is_success() {
            if body.trim().is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_str(&body)
                .map_err(|_| Error::internal("The Miniflux server sent something unexpected."));
        }
        let message = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|body| body.get("error_message").and_then(Value::as_str).map(String::from))
            .filter(|message| !message.is_empty());
        Err(match status.as_u16() {
            401 | 403 => Error::auth("The Miniflux server refused the API token."),
            404 => Error::not_found("The Miniflux server doesn't know that."),
            400 => Error::invalid(message.unwrap_or_else(|| "The Miniflux server rejected the request.".into())),
            _ => Error::connection(format!("The Miniflux server answered {}.", status.as_u16())),
        })
    }

    fn bad_answer(&self) -> Error {
        Error::internal("The Miniflux server sent something unexpected.")
    }
}

/// The address a client may talk to: https anywhere, plain http only on this machine or the
/// local network — the API token travels in a header.
fn checked_base(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    let url = Url::parse(trimmed).map_err(|_| Error::invalid("That is not a server address."))?;
    let host = url.host_str().ok_or_else(|| Error::invalid("That is not a server address."))?;
    let local = host == "localhost"
        || host.ends_with(".local")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            std::net::IpAddr::V6(v6) => v6.is_loopback(),
        });
    match url.scheme() {
        "https" => {}
        "http" if local => {}
        "http" => {
            return Err(Error::invalid("Use an https address; the token would travel in the open."));
        }
        _ => return Err(Error::invalid("That is not a server address.")),
    }
    if url.path() != "/" && !url.path().is_empty() {
        // A reverse proxy may serve Miniflux below a path; keep it, without the trailing slash.
        return Ok(trimmed.to_string());
    }
    Ok(format!("{}://{}", url.scheme(), host_with_port(&url)))
}

fn host_with_port(url: &Url) -> String {
    match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_string(),
    }
}

fn entry_from(entry: &Value) -> Entry {
    Entry {
        id: number(entry, "id"),
        feed_id: entry
            .get("feed_id")
            .and_then(Value::as_i64)
            .or_else(|| entry.get("feed").and_then(|feed| feed.get("id")).and_then(Value::as_i64))
            .unwrap_or(0),
        title: text(entry, "title"),
        url: text(entry, "url"),
        author: entry.get("author").and_then(Value::as_str).filter(|a| !a.is_empty()).map(String::from),
        published_at: entry
            .get("published_at")
            .and_then(Value::as_str)
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map(|at| at.timestamp())
            .unwrap_or(0),
        content: text(entry, "content"),
        reading_time: entry.get("reading_time").and_then(Value::as_i64).unwrap_or(0),
        starred: entry.get("starred").and_then(Value::as_bool).unwrap_or(false),
        read: entry.get("status").and_then(Value::as_str) == Some("read"),
    }
}

fn number(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Percent-encodes what a query value may not hold literally.
fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Base64 without pulling in a crate: the icons are small and only decoded here.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A Miniflux server that answers each request with the next prepared answer, and keeps
    /// what it was asked.
    async fn fake(answers: Vec<(u16, Value)>) -> (String, Arc<Mutex<Vec<(String, String)>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            for (status, answer) in answers {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let Ok(read) = socket.read(&mut chunk).await else { return };
                    if read == 0 {
                        return;
                    }
                    buffer.extend_from_slice(&chunk[..read]);
                    let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buffer[..end]).to_string();
                    let length: usize = head
                        .lines()
                        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(str::to_string))
                        .and_then(|value| value.trim().parse().ok())
                        .unwrap_or(0);
                    if buffer.len() >= end + 4 + length {
                        let whole =
                            format!("{head}\r\n{}", String::from_utf8_lossy(&buffer[end + 4..end + 4 + length]));
                        log.lock().unwrap().push((head.lines().next().unwrap_or_default().to_string(), whole));
                        break;
                    }
                }
                let payload = answer.to_string();
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (base, seen)
    }

    #[test]
    fn an_address_with_an_open_token_must_be_https() {
        assert!(checked_base("https://reader.example.org/").is_ok());
        assert!(checked_base("http://192.168.1.9:8080").is_ok(), "the local network is fine");
        assert!(checked_base("http://127.0.0.1:8080").is_ok());
        assert!(checked_base("http://reader.example.org").is_err(), "the token would travel in the open");
        assert!(checked_base("reader.example.org").is_err());
        assert_eq!(checked_base("https://reader.example.org/").unwrap(), "https://reader.example.org");
        assert_eq!(checked_base("https://example.org/miniflux/").unwrap(), "https://example.org/miniflux");
    }

    #[tokio::test]
    async fn reads_the_tree_with_counts_and_errors() {
        let (base, seen) = fake(vec![
            (200, json!([{ "id": 1, "title": "Tech", "total_unread": 4, "feed_count": 2 }])),
            (
                200,
                json!([{
                    "id": 7, "title": "Ars", "feed_url": "https://arstechnica.com/feed",
                    "site_url": "https://arstechnica.com", "category": { "id": 1, "title": "Tech" },
                    "icon": { "icon_id": 3 }, "parsing_error_message": ""
                }]),
            ),
            (200, json!({ "reads": {}, "unreads": { "7": 4 } })),
        ])
        .await;
        let client = Miniflux::new(&base, "tok").unwrap();
        let tree = client.tree().await.unwrap();
        assert_eq!(tree.categories, vec![Category { id: 1, title: "Tech".into(), unread: 4, feed_count: 2 }]);
        assert_eq!(tree.feeds.len(), 1);
        assert_eq!(tree.feeds[0].unread, 4, "counted from the counters");
        assert_eq!(tree.feeds[0].icon_id, Some(3));
        assert_eq!(tree.feeds[0].error, None);
        let call = seen.lock().unwrap()[0].0.clone();
        assert!(call.contains("/v1/categories?counts=true"), "{call}");
    }

    #[tokio::test]
    async fn reads_entries_and_marks_them() {
        let (base, seen) = fake(vec![
            (
                200,
                json!({ "total": 1, "entries": [{
                    "id": 88, "feed_id": 7, "title": "Kernel 6.19", "url": "https://lwn.net/1",
                    "author": "", "content": "<p>Hi</p>", "published_at": "2026-12-01T08:00:00Z",
                    "status": "unread", "starred": false, "reading_time": 3
                }] }),
            ),
            (204, json!(null)),
            (204, json!(null)),
            (204, json!(null)),
        ])
        .await;
        let client = Miniflux::new(&base, "tok").unwrap();
        let entries =
            client.entries(&EntriesQuery { read: Some(false), limit: 30, ..Default::default() }).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Kernel 6.19");
        assert_eq!(entries[0].author, None, "an empty author is no author");
        assert_eq!(entries[0].published_at, 1_796_112_000);
        assert!(!entries[0].read);

        client.set_read(&[88], true).await.unwrap();
        client.set_bookmark(&[88], true).await.unwrap();
        client.mark_all_read(ReadScope::Feed(7)).await.unwrap();

        let calls = seen.lock().unwrap();
        assert!(calls[0].0.contains("limit=30") && calls[0].0.contains("status=unread"), "{}", calls[0].0);
        assert!(calls[1].1.contains("x-auth-token: tok"), "the token travels in the header");
        assert!(calls[1].1.contains("entry_ids"));
        assert!(calls[3].0.contains("/v1/feeds/7/mark-all-as-read"), "{}", calls[3].0);
    }

    #[tokio::test]
    async fn asks_for_the_unread_ids_of_one_feed() {
        let (base, seen) = fake(vec![(200, json!({ "total": 2, "entries": [{ "id": 12 }, { "id": 9 }] }))]).await;
        let client = Miniflux::new(&base, "tok").unwrap();
        let ids = client.unread_ids(Some(35), None, 500).await.unwrap();
        assert_eq!(ids, vec![12, 9]);
        let call = seen.lock().unwrap()[0].0.clone();
        assert!(call.contains("status=unread"), "{call}");
        assert!(call.contains("feed_id=35"), "{call}");
        assert!(call.contains("order=id"), "{call}");
        assert!(call.contains("limit=100"), "capped at a page: {call}");
    }

    #[tokio::test]
    async fn a_refused_token_says_so() {
        let (base, _) = fake(vec![(401, json!({ "error_message": "bad token" }))]).await;
        let client = Miniflux::new(&base, "nope").unwrap();
        let error = client.user_id().await.unwrap_err();
        assert_eq!(error.code, crate::error::ErrorCode::AuthFailed);
    }

    #[test]
    fn base64_icons_decode() {
        assert_eq!(base64_decode("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(base64_decode("SGVs\nbG8=").unwrap(), b"Hello");
        assert_eq!(base64_decode("").unwrap(), Vec::<u8>::new());
        assert!(base64_decode("!!!").is_none());
    }

    #[test]
    fn a_search_is_encoded_for_the_url() {
        assert_eq!(urlencode("rust & go"), "rust%20%26%20go");
    }
}
