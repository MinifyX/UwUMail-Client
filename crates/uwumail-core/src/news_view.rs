//! News as typed values for a page that doesn't speak JMAP itself (the native app): sources,
//! collections and items as `Engine::news_call` answers them, the filter of a view, and the
//! server's refusals as errors (UwUMail-Server docs/news.md). The Tauri app builds the same calls
//! in `features/news`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};

/// Items one list shows at most, newest first.
pub const PAGE: usize = 300;
/// Method calls in one News request at most (the server takes 16).
pub const MAX_CALLS: usize = 16;
/// Objects one `/set` may change at most.
pub const MAX_SET: usize = 500;
/// List items carry no HTML; the reader asks for it.
const LIST_PROPERTIES: [&str; 13] = [
    "sourceId",
    "emailId",
    "title",
    "link",
    "author",
    "publishedAt",
    "receivedAt",
    "summary",
    "imageUrl",
    "hasFullText",
    "isRead",
    "isStarred",
    "starredAt",
];

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewsMatcher {
    /// `sender`, `domain` or `listId`.
    #[serde(rename = "type")]
    pub kind: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewsSource {
    pub id: String,
    /// `feed` or `mail`.
    pub kind: String,
    pub matcher: Option<NewsMatcher>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub feed_title: Option<String>,
    pub site_url: Option<String>,
    pub notify: bool,
    pub full_text: bool,
    pub position: i64,
    pub folder: Option<String>,
    pub last_fetch_at: Option<String>,
    pub last_error: Option<String>,
    pub failures: u32,
}

impl NewsSource {
    /// The person's name for it, the feed's, the newsletter's sender, else its address.
    pub fn name(&self) -> String {
        [
            self.title.as_deref(),
            self.feed_title.as_deref(),
            self.matcher.as_ref().map(|m| m.value.as_str()),
            self.url.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find(|name| !name.trim().is_empty())
        .unwrap_or_default()
        .to_string()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewsCollection {
    pub id: String,
    pub name: String,
    pub position: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewsItem {
    pub id: String,
    pub source_id: String,
    /// A newsletter: the server's mail to show.
    pub email_id: Option<String>,
    pub title: String,
    pub link: Option<String>,
    pub author: Option<String>,
    pub published_at: Option<String>,
    pub received_at: String,
    pub summary: String,
    pub image_url: Option<String>,
    pub has_full_text: bool,
    pub is_read: bool,
    pub is_starred: bool,
    /// Only when asked for one item.
    pub content_html: Option<String>,
    pub full_text_html: Option<String>,
}

impl NewsItem {
    pub fn date(&self) -> &str {
        self.published_at.as_deref().unwrap_or(&self.received_at)
    }
}

/// What a list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsFilter {
    All,
    Unread,
    Starred,
    Source(String),
    Collection(String),
}

impl NewsFilter {
    /// `NewsItem/query`'s filter.
    pub fn to_json(&self) -> Value {
        match self {
            NewsFilter::All => json!({}),
            NewsFilter::Unread => json!({ "isUnread": true }),
            NewsFilter::Starred => json!({ "isStarred": true }),
            NewsFilter::Source(id) => json!({ "sourceId": id }),
            NewsFilter::Collection(id) => json!({ "collectionId": id }),
        }
    }

    /// The same view's unread items.
    pub fn unread(&self) -> Value {
        let mut filter = self.to_json();
        filter["isUnread"] = Value::Bool(true);
        filter
    }
}

/// The error a News answer is (`error`, or a `/set`'s first refusal): `invalid` with the JMAP
/// type as its message (`feedNotFound`, `alreadyExists`, `overQuota`, `multipleFeeds` …),
/// `not_found` for `notFound`.
fn refusal(args: &Value) -> Error {
    let kind = args.get("type").and_then(Value::as_str).unwrap_or("serverFail");
    if kind == "notFound" { Error::not_found(kind) } else { Error::invalid(kind) }
}

/// One answer's arguments; an `error` answer is the error.
pub fn answer((name, args): (String, Value)) -> Result<Value> {
    if name == "error" { Err(refusal(&args)) } else { Ok(args) }
}

/// The id the server gave `key` in a `/set`'s `created`, or its refusal.
pub fn created_id(response: &Value, key: &str) -> Result<String> {
    if let Some(refused) = response.get("notCreated").and_then(|n| n.get(key)) {
        return Err(refusal(refused));
    }
    response
        .pointer(&format!("/created/{key}/id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error::invalid("serverFail"))
}

/// A `/set`'s first refusal in `notUpdated` or `notDestroyed`.
pub fn check_set(response: &Value) -> Result<()> {
    for field in ["notUpdated", "notDestroyed"] {
        if let Some(refused) = response.get(field).and_then(Value::as_object).and_then(|m| m.values().next()) {
            return Err(refusal(refused));
        }
    }
    Ok(())
}

/// The `list` of a `/get` answer.
pub fn list<T: serde::de::DeserializeOwned>(response: Value) -> Result<Vec<T>> {
    let list = response.get("list").cloned().unwrap_or(Value::Array(Vec::new()));
    serde_json::from_value(list).map_err(|err| Error::internal(format!("News answered oddly: {err}")))
}

/// `NewsItem/get` of `ids` (with the HTML when `content`), back-referenced to a query when `ids`
/// is `None`.
pub fn get_items(ids: Option<Vec<String>>, content: bool) -> Value {
    let mut properties: Vec<&str> = LIST_PROPERTIES.to_vec();
    if content {
        properties.extend(["contentHtml", "fullTextHtml"]);
    }
    match ids {
        Some(ids) => json!({ "ids": ids, "properties": properties }),
        None => {
            json!({ "#ids": { "resultOf": "0", "name": "NewsItem/query", "path": "/ids" }, "properties": properties })
        }
    }
}

/// `NewsItem/set` calls that patch `ids`, at most [`MAX_SET`] each.
pub fn set_items(ids: &[String], patch: &Value) -> Vec<(String, Value)> {
    ids.chunks(MAX_SET)
        .map(|chunk| {
            let update: serde_json::Map<String, Value> = chunk.iter().map(|id| (id.clone(), patch.clone())).collect();
            ("NewsItem/set".to_string(), json!({ "update": update }))
        })
        .collect()
}

/// The feed choices of a `multipleFeeds` refusal are in its message's type only; the page asks
/// for one of them.
pub fn multiple_feeds(error: &Error) -> bool {
    error.message == "multipleFeeds"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_refusals() {
        let created = json!({ "created": { "s": { "id": "S1" } } });
        assert_eq!(created_id(&created, "s").unwrap(), "S1");
        let refused = json!({ "notCreated": { "s": { "type": "alreadyExists" } } });
        assert_eq!(created_id(&refused, "s").unwrap_err().message, "alreadyExists");
        assert!(check_set(&json!({ "updated": { "I1": null } })).is_ok());
        assert_eq!(
            check_set(&json!({ "notUpdated": { "I1": { "type": "notFound" } } })).unwrap_err().code,
            crate::ErrorCode::NotFound
        );
        assert!(answer(("error".into(), json!({ "type": "feedNotFound" }))).is_err());

        let sources: Vec<NewsSource> =
            list(json!({ "list": [{ "id": "S1", "kind": "feed", "url": "https://example.com/feed", "feedTitle": "Beispiel", "position": 2 }] }))
                .unwrap();
        assert_eq!(sources[0].name(), "Beispiel");
        assert_eq!(NewsFilter::Source("S1".into()).unread(), json!({ "sourceId": "S1", "isUnread": true }));
        let calls = set_items(&(0..1200).map(|i| i.to_string()).collect::<Vec<_>>(), &json!({ "isRead": true }));
        assert_eq!(calls.len(), 3);
    }
}
