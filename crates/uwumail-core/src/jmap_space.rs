//! Space on a UwUMail server (`urn:uwumail:jmap:space`, UwUMail-Server docs/jmap-space.md): notes,
//! journal entries and tasks of the login's own account. The page speaks the JMAP methods itself
//! (`space_call`); this module keeps it to Space's own methods in the login's own account.

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::jmap::Client;

/// The data types of Space in a StateChange; none of them is mail.
pub const TYPES: [&str; 3] = ["SpaceNote", "Journal", "SpaceTask"];
/// The method families the page may call through `space_call` (`Space/capture` included).
const FAMILIES: [&str; 4] = ["SpaceNote/", "Journal/", "SpaceTask/", "Space/"];

/// Whether the page may call `method`: only Space's own data types, one plain method name.
pub fn allowed_method(method: &str) -> bool {
    crate::jmap::page_method_allowed(&FAMILIES, method)
}

/// Whether the calls change something (for `space:changed` without waiting for a push).
pub fn writes(calls: &[(String, Value)]) -> bool {
    calls.iter().any(|(method, _)| method.ends_with("/set") || method == "Space/capture")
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
        assert!(!writes(&[("SpaceNote/get".into(), json!({}))]));
    }
}
