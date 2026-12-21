//! Space on a UwUMail server (`urn:uwumail:jmap:space`, UwUMail-Server docs/jmap-space.md): notes,
//! journal entries and tasks of the login's own account. The page speaks the JMAP methods itself
//! (`space_call`); this module keeps it to Space's own methods in the login's own account.

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::jmap::Client;
use crate::jmap_news::is_id;
use crate::notify::{MAX_LINE, notification_text};

/// The data types of Space in a StateChange; none of them is mail.
pub const TYPES: [&str; 3] = ["SpaceNote", "Journal", "SpaceTask"];
/// What a push subscription names to get Space's reminders (only pushed, never a data type).
pub const REMINDER_TYPE: &str = "SpaceReminder";
/// The method families the page may call through `space_call` (`Space/capture` included).
const FAMILIES: [&str; 4] = ["SpaceNote/", "Journal/", "SpaceTask/", "Space/"];

/// Whether the page may call `method`: only Space's own data types, one plain method name.
pub fn allowed_method(method: &str) -> bool {
    crate::jmap::page_method_allowed(&FAMILIES, method)
}

/// Whether the calls change something (for `space:changed` without waiting for a push).
pub fn writes(calls: &[(String, Value)]) -> bool {
    calls.iter().any(|(method, _)| {
        method.ends_with("/set") || matches!(method.as_str(), "Space/capture" | "SpaceNote/process" | "SpaceNote/undo")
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

impl SpaceReminder {
    /// What a tap opens (the page's launch action `{ kind: "space", … }`).
    pub fn action(&self) -> Value {
        json!({ "kind": "space", "accountId": self.account_id, "taskId": self.task_id })
    }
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
        assert!(!writes(&[("SpaceNote/get".into(), json!({}))]));
    }

    #[test]
    fn reads_a_reminder() {
        let document = json!({ "@type": "SpaceReminder", "accountId": "a1", "spaceTaskId": "st4",
            "uid": "x@uwumail", "alertId": "due", "title": "Zahnarzt\u{202E}\nanrufen" });
        let reminder = parse_reminder(document.as_object().unwrap()).unwrap();
        assert_eq!(reminder.title.as_deref(), Some("Zahnarzt anrufen"));
        assert_eq!(reminder.action(), json!({ "kind": "space", "accountId": "a1", "taskId": "st4" }));
        let bare = json!({ "accountId": "a1", "spaceTaskId": "st4", "title": " " });
        assert_eq!(parse_reminder(bare.as_object().unwrap()).unwrap().title, None);
        for bad in [json!({ "accountId": "a1" }), json!({ "accountId": "a/1", "spaceTaskId": "st4" })] {
            assert_eq!(parse_reminder(bad.as_object().unwrap()), None);
        }
    }
}
