//! Space on a UwUMail server (`urn:uwumail:jmap:space`, UwUMail-Server docs/jmap-space.md): notes,
//! journal entries and tasks of the login's own account. The page speaks the JMAP methods itself
//! (`space_call`); this module keeps it to Space's own methods in the login's own account.

use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::jmap::Client;
use crate::jmap_news::is_id;
use crate::notify::{MAX_LINE, notification_text};

/// The data types of Space in a StateChange; none of them is mail.
pub const TYPES: [&str; 3] = ["SpaceNote", "Journal", "SpaceTask"];
/// What a push subscription names to get Space's reminders (only pushed, never a data type).
pub const REMINDER_TYPE: &str = "SpaceReminder";
/// What a push subscription names to get the evening review; `null` doesn't bring it.
pub const REVIEW_TYPE: &str = "SpaceReview";
/// What a push subscription names to get December's offer of a year review; `null` doesn't bring it.
pub const YEAR_REVIEW_TYPE: &str = "SpaceYearReview";
/// What Space only pushes (no data types): a subscription names them all.
pub const PUSHED_TYPES: [&str; 3] = [REMINDER_TYPE, REVIEW_TYPE, YEAR_REVIEW_TYPE];
/// The largest journal photo a server takes (`maxPhotoBytes`).
pub const MAX_PHOTO: usize = 15 * 1024 * 1024;
/// Titles of done tasks a review keeps at most (the server sends 20).
const MAX_REVIEW_TITLES: usize = 20;
/// The method families the page may call through `space_call` (`Space/capture` included).
const FAMILIES: [&str; 4] = ["SpaceNote/", "Journal/", "SpaceTask/", "Space/"];

/// Whether the page may call `method`: only Space's own data types, one plain method name.
pub fn allowed_method(method: &str) -> bool {
    crate::jmap::page_method_allowed(&FAMILIES, method)
}

/// Whether the calls change something (for `space:changed` without waiting for a push).
pub fn writes(calls: &[(String, Value)]) -> bool {
    calls.iter().any(|(method, _)| {
        method.ends_with("/set")
            || matches!(
                method.as_str(),
                "Space/capture" | "Space/review" | "SpaceNote/process" | "SpaceNote/undo" | "SpaceTask/moveToTomorrow"
            )
    })
}

/// A task's reminder rang on the server (`SpaceReminder`, UwUMail-Server docs/jmap-space.md). `account_id`
/// is the app's mailbox id once the engine took it; `task_id` is the server's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceReminder {
    pub account_id: String,
    pub task_id: String,
    /// The task's title, plain and short; only in encrypted pushes and on the EventSource.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Reads a `SpaceReminder`; `account_id` is the server's. `None` when it isn't one.
pub fn parse_reminder(document: &Map<String, Value>) -> Option<SpaceReminder> {
    let id = |key: &str| document.get(key).and_then(Value::as_str).filter(|id| is_id(id)).map(String::from);
    let title = document
        .get("title")
        .and_then(Value::as_str)
        .map(|title| notification_text(title, MAX_LINE))
        .filter(|title| !title.is_empty());
    Some(SpaceReminder { account_id: id("accountId")?, task_id: id("spaceTaskId")?, title })
}

/// The evening review came (`SpaceReview`, UwUMail-Server docs/jmap-space.md): what was done on
/// `date` and how much is left in today. `account_id` is the app's mailbox id once the engine took it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceReview {
    pub account_id: String,
    pub date: String,
    /// Titles of tasks ticked off that day, plain and short; only in encrypted pushes and on the EventSource.
    pub done: Vec<String>,
    pub done_count: u64,
    pub left: u64,
}

/// Reads a `SpaceReview`; `account_id` is the server's. `None` when it isn't one.
pub fn parse_review(document: &Map<String, Value>) -> Option<SpaceReview> {
    let account_id = document.get("accountId").and_then(Value::as_str).filter(|id| is_id(id))?.to_string();
    let date = document.get("date").and_then(Value::as_str).filter(|date| is_day(date))?.to_string();
    let done: Vec<String> = document
        .get("done")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|title| notification_text(title, MAX_LINE))
        .filter(|title| !title.is_empty())
        .take(MAX_REVIEW_TITLES)
        .collect();
    let count = |key: &str| document.get(key).and_then(Value::as_u64);
    // Servers before `doneCount` sent the titles alone.
    let done_count = count("doneCount").unwrap_or(done.len() as u64).max(done.len() as u64);
    Some(SpaceReview { account_id, date, done, done_count, left: count("left").unwrap_or(0) })
}

/// December's offer of a year review (`SpaceYearReview`, UwUMail-Server docs/jmap-space.md): nothing
/// went to the AI yet, the app asks. `account_id` is the app's mailbox id once the engine took it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceYearReview {
    pub account_id: String,
    pub year: i32,
}

/// Reads a `SpaceYearReview`; `account_id` is the server's. `None` when it isn't one.
pub fn parse_year_review(document: &Map<String, Value>) -> Option<SpaceYearReview> {
    let account_id = document.get("accountId").and_then(Value::as_str).filter(|id| is_id(id))?.to_string();
    let year = document.get("year").and_then(Value::as_i64).filter(|year| (1970..=9999).contains(year))?;
    Some(SpaceYearReview { account_id, year: year as i32 })
}

fn is_day(date: &str) -> bool {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok() && date.len() == 10
}

/// A mailbox with Space, for the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceAccount {
    pub account_id: String,
    /// Its server couldn't be asked right now; the page keeps it only if it had Space last time.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub offline: bool,
}

/// Calls Space methods in the login's own account and hands back every answer as it came
/// (`error` answers included: the page reads them).
pub async fn call(client: &Client, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    if !client.session.space {
        return Err(Error::not_supported("This mailbox has no Space."));
    }
    let calls = crate::jmap::checked_page_calls(calls, &client.session.account_id, &FAMILIES)?;
    let responses =
        client.call(calls.iter().map(|(method, arguments)| (method.as_str(), arguments.clone())).collect()).await?;
    Ok(responses.into_list())
}

/// Uploads a journal photo (the server checks it is a picture by its first bytes) and returns its blob id.
pub async fn upload_photo(client: &Client, bytes: Vec<u8>, mime_type: &str) -> Result<String> {
    if !client.session.space {
        return Err(Error::not_supported("This mailbox has no Space."));
    }
    if bytes.len() > MAX_PHOTO {
        return Err(Error::invalid("A photo may be at most 15 MB."));
    }
    let mime_type = if mime_type.starts_with("image/") && mime_type.len() < 64 { mime_type } else { "image/jpeg" };
    client.upload(bytes, mime_type).await
}

/// A journal photo of the login's own account as a `data:` URL for an `<img>`.
pub async fn photo(client: &Client, blob_id: &str) -> Result<String> {
    if !client.session.space {
        return Err(Error::not_supported("This mailbox has no Space."));
    }
    if !is_id(blob_id) {
        return Err(Error::invalid("That isn't a photo."));
    }
    let bytes = client.download_within(&client.session.account_id, blob_id, "photo", "image/*", MAX_PHOTO).await?;
    // HEIC is no picture `image_media_type` knows; the systems that make it show it.
    let media_type = crate::mail_images::image_media_type(&bytes).unwrap_or("image/heic");
    use base64::Engine as _;
    Ok(format!("data:{media_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_space_methods() {
        for good in ["SpaceNote/get", "SpaceNote/set", "Journal/query", "SpaceTask/changes", "Space/capture"] {
            assert!(allowed_method(good), "{good}");
        }
        for bad in ["Email/get", "Spaces/get", "SpaceNote/", "Space/capture/x", "CalendarEvent/set", "spacenote/get"] {
            assert!(!allowed_method(bad), "{bad}");
        }
        assert!(writes(&[("SpaceTask/set".into(), json!({}))]));
        assert!(writes(&[("Space/capture".into(), json!({}))]));
        assert!(writes(&[("SpaceNote/process".into(), json!({}))]));
        assert!(writes(&[("SpaceNote/undo".into(), json!({}))]));
        assert!(writes(&[("SpaceTask/moveToTomorrow".into(), json!({}))]));
        assert!(writes(&[("Space/review".into(), json!({}))]));
        assert!(!writes(&[("Space/prompt".into(), json!({}))]));
        assert!(!writes(&[("SpaceNote/get".into(), json!({}))]));
    }

    #[test]
    fn reads_a_reminder() {
        let document = json!({ "@type": "SpaceReminder", "accountId": "a1", "spaceTaskId": "st4",
            "uid": "x@uwumail", "alertId": "due", "title": "Zahnarzt\u{202E}\nanrufen" });
        let reminder = parse_reminder(document.as_object().unwrap()).unwrap();
        assert_eq!(reminder.title.as_deref(), Some("Zahnarzt anrufen"));
        assert_eq!((reminder.account_id.as_str(), reminder.task_id.as_str()), ("a1", "st4"));
        let bare = json!({ "accountId": "a1", "spaceTaskId": "st4", "title": " " });
        assert_eq!(parse_reminder(bare.as_object().unwrap()).unwrap().title, None);
        for bad in [json!({ "accountId": "a1" }), json!({ "accountId": "a/1", "spaceTaskId": "st4" })] {
            assert_eq!(parse_reminder(bad.as_object().unwrap()), None);
        }
    }

    #[test]
    fn reads_a_review() {
        let document = json!({ "@type": "SpaceReview", "accountId": "a1", "date": "2026-12-21",
            "done": ["Steuer\u{202E}", " ", 7], "doneCount": 5, "left": 2 });
        let review = parse_review(document.as_object().unwrap()).unwrap();
        assert_eq!(review.done, vec!["Steuer".to_string()]);
        assert_eq!((review.done_count, review.left), (5, 2));
        let old = json!({ "accountId": "a1", "date": "2026-12-21", "done": ["A", "B"] });
        assert_eq!(parse_review(old.as_object().unwrap()).unwrap().done_count, 2);
        for bad in [json!({ "accountId": "a1", "date": "21.12.2026" }), json!({ "date": "2026-12-21" })] {
            assert_eq!(parse_review(bad.as_object().unwrap()), None);
        }
    }

    #[test]
    fn reads_a_year_review() {
        let document = json!({ "@type": "SpaceYearReview", "accountId": "a1", "year": 2026 });
        assert_eq!(
            parse_year_review(document.as_object().unwrap()),
            Some(SpaceYearReview { account_id: "a1".into(), year: 2026 })
        );
        for bad in [
            json!({ "accountId": "a1", "year": "2026" }),
            json!({ "accountId": "a1", "year": 12 }),
            json!({ "year": 2026 }),
        ] {
            assert_eq!(parse_year_review(bad.as_object().unwrap()), None);
        }
    }
}
