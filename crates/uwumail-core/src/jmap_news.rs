//! News on a UwUMail server (`urn:uwumail:jmap:news`, UwUMail-Server docs/news.md): the server
//! reads the feeds, the app only shows them. The page speaks the JMAP methods itself
//! (`news_call`); this module keeps it to News's own methods and the login's own account, and
//! reads the server's `NewsNotification` push with bounds.

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::jmap::Client;
use crate::notify::{MAX_NAME, notification_text};

/// The data types of News in a StateChange: none of them is mail.
pub const TYPES: [&str; 3] = ["NewsSource", "NewsCollection", "NewsItem"];
/// What a push subscription names to get News, the announcements of new items included.
pub const PUSH_TYPES: [&str; 4] = ["NewsSource", "NewsCollection", "NewsItem", "NewsNotification"];
/// The method families the page may call through `news_call`.
const FAMILIES: [&str; 3] = ["NewsSource/", "NewsCollection/", "NewsItem/"];
/// The retention a person may choose (`retentionDays` of the capability), and the default.
pub const RETENTION_DAYS: [u64; 7] = [7, 14, 30, 60, 90, 180, 365];
pub const DEFAULT_RETENTION_DAYS: u64 = 90;
/// The UserSettings key of the retention.
pub const RETENTION_KEY: &str = "newsRetentionDays";
/// An OPML file the server takes (UwUMail-Server docs/news.md, `NewsOpml/import`).
pub const MAX_OPML: u64 = 2 * 1024 * 1024;
/// More method calls in one request than the page ever needs.
const MAX_CALLS: usize = 16;
/// Ids are short; anything longer isn't one.
const MAX_ID: usize = 255;
/// Item ids a push names (the server sends at most a few, newest first).
const MAX_PUSHED_ITEMS: usize = 50;

/// A JMAP id as the server makes them: short, letters, digits, `-` and `_`.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether the page may call `method`: only News's own data types, one plain method name.
pub fn allowed_method(method: &str) -> bool {
    FAMILIES.iter().any(|family| {
        method
            .strip_prefix(family)
            .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphabetic()))
    })
}

/// The calls of the page, checked, with every `accountId` set to the login's own account.
pub fn checked_calls(calls: Vec<(String, Value)>, account_id: &str) -> Result<Vec<(String, Value)>> {
    if calls.is_empty() || calls.len() > MAX_CALLS {
        return Err(Error::invalid("Between one and 16 News calls at a time."));
    }
    calls
        .into_iter()
        .map(|(method, arguments)| {
            if !allowed_method(&method) {
                return Err(Error::invalid(format!("{method} isn't a News method.")));
            }
            let Value::Object(mut arguments) = arguments else {
                return Err(Error::invalid("The arguments of a News call have to be an object."));
            };
            arguments.insert("accountId".into(), Value::String(account_id.to_string()));
            Ok((method, Value::Object(arguments)))
        })
        .collect()
}

/// New items the server announced (`NewsNotification`), for a notification. `account_id` is the
/// app's mailbox id; the others are the server's ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsNotice {
    pub account_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
    /// The source's or collection's name, plain and short; only in encrypted pushes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub count: u32,
    /// Newest first.
    pub item_ids: Vec<String>,
}

impl NewsNotice {
    /// One item opens that item; more open the list of the source or collection.
    pub fn item_to_open(&self) -> Option<&str> {
        match self.item_ids.as_slice() {
            [only] if self.count <= 1 => Some(only),
            _ => None,
        }
    }

    /// What a tap opens (the page's launch action `{ kind: "news", … }`).
    pub fn action(&self) -> Value {
        let mut action = json!({ "kind": "news", "accountId": self.account_id });
        if let Some(item) = self.item_to_open() {
            action["itemId"] = json!(item);
        }
        if let Some(source) = &self.source_id {
            action["sourceId"] = json!(source);
        }
        if let Some(collection) = &self.collection_id {
            action["collectionId"] = json!(collection);
        }
        action
    }
}

/// Reads a `NewsNotification` push; `account_id` is the server's. `None` when it isn't one.
pub fn parse_notification(document: &Map<String, Value>) -> Option<NewsNotice> {
    let id = |key: &str| document.get(key).and_then(Value::as_str).filter(|id| is_id(id)).map(String::from);
    let account_id = id("accountId")?;
    let (source_id, collection_id) = (id("sourceId"), id("collectionId"));
    if source_id.is_none() && collection_id.is_none() {
        return None;
    }
    let item_ids: Vec<String> = document
        .get("itemIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| is_id(id))
        .take(MAX_PUSHED_ITEMS)
        .map(String::from)
        .collect();
    let count = document
        .get("count")
        .and_then(Value::as_u64)
        .map_or(item_ids.len() as u64, |count| count.max(item_ids.len() as u64))
        .min(u64::from(u32::MAX)) as u32;
    if count == 0 {
        return None;
    }
    let title = document
        .get("title")
        .and_then(Value::as_str)
        .map(|title| notification_text(title, MAX_NAME))
        .filter(|title| !title.is_empty());
    Some(NewsNotice { account_id, source_id, collection_id, title, count, item_ids })
}

/// A mailbox with News, for the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsAccount {
    pub account_id: String,
}

/// A newsletter's mail as this device knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsEmail {
    pub thread_id: String,
    pub message_id: String,
}

fn require(client: &Client) -> Result<()> {
    if client.session.news { Ok(()) } else { Err(Error::not_supported("This mailbox has no News.")) }
}

/// Calls News methods in the login's own account and hands back every answer as it came
/// (`error` answers included: the page reads them).
pub async fn call(client: &Client, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    require(client)?;
    let calls = checked_calls(calls, &client.session.account_id)?;
    let responses =
        client.call(calls.iter().map(|(method, arguments)| (method.as_str(), arguments.clone())).collect()).await?;
    Ok(responses.into_list())
}

/// Imports an OPML file: how many feeds became sources and how many didn't.
pub async fn opml_import(client: &Client, bytes: Vec<u8>) -> Result<(usize, usize)> {
    require(client)?;
    if bytes.len() as u64 > MAX_OPML {
        return Err(Error::invalid("The OPML file is bigger than 2 MB."));
    }
    let blob_id = client.upload(bytes, "text/x-opml").await?;
    let arguments = json!({ "accountId": client.session.account_id, "blobId": blob_id });
    let responses = client.call(vec![("NewsOpml/import", arguments)]).await?;
    let answer = responses.get(0, "NewsOpml/import")?;
    let count = |key: &str| {
        answer.get(key).map_or(0, |value| match value {
            Value::Array(list) => list.len(),
            Value::Object(map) => map.len(),
            _ => 0,
        })
    };
    Ok((count("created"), count("notCreated")))
}

/// The sources as an OPML file.
pub async fn opml_export(client: &Client) -> Result<Vec<u8>> {
    require(client)?;
    let account_id = client.session.account_id.clone();
    let responses = client.call(vec![("NewsOpml/export", json!({ "accountId": account_id }))]).await?;
    let blob_id = responses
        .get(0, "NewsOpml/export")?
        .get("blobId")
        .and_then(Value::as_str)
        .filter(|id| is_id(id))
        .ok_or_else(|| Error::internal("The server made no OPML file."))?
        .to_string();
    // As big as a file the server would take back, with room for the export's own markup.
    client.download_within(&account_id, &blob_id, "news.opml", "text/x-opml", 4 * MAX_OPML as usize).await
}

/// How many days the person keeps items.
pub async fn retention(client: &Client) -> Result<u64> {
    require(client)?;
    let settings = crate::jmap_settings::load(client).await?;
    Ok(settings
        .values
        .get(RETENTION_KEY)
        .and_then(Value::as_u64)
        .filter(|days| RETENTION_DAYS.contains(days))
        .unwrap_or(DEFAULT_RETENTION_DAYS))
}

pub async fn set_retention(client: &Client, days: u64) -> Result<()> {
    require(client)?;
    if !RETENTION_DAYS.contains(&days) {
        return Err(Error::invalid("Items are kept 7, 14, 30, 60, 90, 180 or 365 days."));
    }
    let mut changes = Map::new();
    changes.insert(RETENTION_KEY.into(), json!(days));
    let saved = crate::jmap_settings::save(client, &changes, None).await?;
    if !saved.ok {
        return Err(Error::invalid("The server didn't take this retention."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_news_methods_in_the_own_account() {
        for good in
            ["NewsSource/get", "NewsCollection/set", "NewsItem/query", "NewsItem/markAllRead", "NewsSource/discover"]
        {
            assert!(allowed_method(good), "{good}");
        }
        for bad in [
            "Email/get",
            "NewsOpml/import",
            "NewsItem/",
            "NewsItem",
            "NewsItem/get/x",
            "newsitem/get",
            "NewsItem/g et",
            "UserSettings/set",
            "",
        ] {
            assert!(!allowed_method(bad), "{bad}");
        }
        let calls = vec![
            ("NewsItem/query".to_string(), json!({ "accountId": "someone-else", "filter": { "isUnread": true } })),
            (
                "NewsItem/get".to_string(),
                json!({ "#ids": { "resultOf": "0", "name": "NewsItem/query", "path": "/ids" } }),
            ),
        ];
        let checked = checked_calls(calls, "a1").unwrap();
        assert!(checked.iter().all(|(_, arguments)| arguments["accountId"] == "a1"));
        assert_eq!(checked[0].1["filter"]["isUnread"], true);
        assert!(checked_calls(vec![("Email/set".into(), json!({}))], "a1").is_err());
        assert!(checked_calls(vec![("NewsItem/get".into(), json!([1]))], "a1").is_err());
        assert!(checked_calls(Vec::new(), "a1").is_err());
        assert!(checked_calls(vec![("NewsItem/get".into(), json!({})); 17], "a1").is_err());
    }

    fn parse(body: Value) -> Option<NewsNotice> {
        parse_notification(body.as_object().unwrap())
    }

    #[test]
    fn reads_an_announcement_with_bounds() {
        let notice = parse(json!({ "@type": "NewsNotification", "accountId": "a1", "sourceId": "ns4",
            "title": "Katzen\u{202e}\n Blog", "count": 3, "itemIds": ["ni9", "ni8", "ni7"] }))
        .unwrap();
        assert_eq!(notice.source_id.as_deref(), Some("ns4"));
        assert_eq!(notice.title.as_deref(), Some("Katzen Blog"));
        assert_eq!((notice.count, notice.item_ids.len()), (3, 3));
        assert_eq!(notice.item_to_open(), None);
        assert_eq!(notice.action(), json!({ "kind": "news", "accountId": "a1", "sourceId": "ns4" }));

        // Unencrypted pushes carry no title; one item opens it.
        let one = parse(json!({ "accountId": "a1", "collectionId": "nc2", "count": 1, "itemIds": ["ni5"] })).unwrap();
        assert_eq!(one.title, None);
        assert_eq!(one.action(), json!({ "kind": "news", "accountId": "a1", "itemId": "ni5", "collectionId": "nc2" }));

        // Bad ids are dropped, too many are cut, a count below the ids is raised.
        let many: Vec<String> = (0..80).map(|i| format!("ni{i}")).collect();
        let cut = parse(json!({ "accountId": "a1", "sourceId": "ns1", "count": 0, "itemIds": many })).unwrap();
        assert_eq!((cut.item_ids.len(), cut.count), (MAX_PUSHED_ITEMS, MAX_PUSHED_ITEMS as u32));
        let odd = parse(json!({ "accountId": "a1", "sourceId": "ns1", "itemIds": ["../x", 5, "ni1"] })).unwrap();
        assert_eq!(odd.item_ids, ["ni1"]);
    }

    #[test]
    fn refuses_broken_announcements() {
        assert!(parse(json!({ "sourceId": "ns1", "count": 1 })).is_none(), "no account");
        assert!(parse(json!({ "accountId": "a1", "count": 2 })).is_none(), "neither source nor collection");
        assert!(parse(json!({ "accountId": "a/1", "sourceId": "ns1", "count": 2 })).is_none());
        assert!(parse(json!({ "accountId": "a1", "sourceId": "ns1", "count": 0 })).is_none(), "nothing new");
        assert!(parse(json!({ "accountId": "a1", "sourceId": "x".repeat(300), "count": 1 })).is_none());
    }
}
