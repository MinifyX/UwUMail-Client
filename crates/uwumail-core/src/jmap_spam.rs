//! The spam filter of a UwUMail server: everyone's own allowed and blocked senders
//! (`urn:uwumail:jmap:senders`, UwUMail-Server docs/jmap-senders.md) and, for the server's admins,
//! its rules and settings (`urn:uwumail:jmap:spamadmin`, docs/jmap-spam-admin.md). The page
//! speaks these methods itself (`spam_call`); this module keeps it to them and the own account.

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::jmap::{Client, checked_page_calls};

/// What everyone may call: their own list.
const OWN: [&str; 1] = ["SenderList/"];
/// What an admin may call on top: the server's and the domains' rules and the settings.
const ADMIN: [&str; 3] = ["SenderList/", "SpamRule/", "SpamSettings/"];

/// A mailbox whose server has a spam filter the person can look after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpamAccount {
    pub account_id: String,
    /// The login is an admin there: server rules and settings too.
    pub admin: bool,
    /// The server's portal (for everything the app leaves to it), when the API sits under it.
    pub portal_url: Option<String>,
}

/// The portal of a UwUMail server: where its JMAP API (`{base}/jmap/api`) sits.
pub fn portal_url(api_url: &str) -> Option<String> {
    let base = api_url.strip_suffix("/jmap/api")?;
    (base.starts_with("https://") || base.starts_with("http://")).then(|| base.to_string())
}

/// The families the login may call.
fn families(client: &Client) -> Result<&'static [&'static str]> {
    match (client.session.sender_lists, client.session.spam_admin) {
        (_, true) => Ok(&ADMIN),
        (true, false) => Ok(&OWN),
        (false, false) => Err(Error::not_supported("This mailbox has no spam filter to look after.")),
    }
}

/// Calls the spam filter's methods in the login's own account and hands back every answer as it
/// came (`error` answers included: the page reads them).
pub async fn call(client: &Client, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    let calls = checked_page_calls(calls, &client.session.account_id, families(client)?)?;
    let responses =
        client.call(calls.iter().map(|(method, arguments)| (method.as_str(), arguments.clone())).collect()).await?;
    Ok(responses.into_list())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jmap::page_method_allowed;

    #[test]
    fn people_reach_their_list_admins_the_rules_and_settings() {
        for method in ["SenderList/get", "SenderList/set", "SenderList/findings", "SenderList/check"] {
            assert!(page_method_allowed(&OWN, method), "{method}");
        }
        for method in ["SpamRule/query", "SpamSettings/set", "Email/get", "UserSettings/set"] {
            assert!(!page_method_allowed(&OWN, method), "{method}");
        }
        for method in ["SpamRule/query", "SpamRule/set", "SpamSettings/get", "SpamSettings/set"] {
            assert!(page_method_allowed(&ADMIN, method), "{method}");
        }
        assert!(!page_method_allowed(&ADMIN, "Principal/set"));
        let calls = vec![("SpamRule/get".to_string(), serde_json::json!({ "accountId": "other", "ids": ["l1"] }))];
        assert_eq!(checked_page_calls(calls, "a1", &ADMIN).unwrap()[0].1["accountId"], "a1");
    }

    #[test]
    fn the_portal_is_where_the_api_sits() {
        assert_eq!(portal_url("https://mail.example.com/jmap/api").as_deref(), Some("https://mail.example.com"));
        assert_eq!(portal_url("https://example.com/uwu/jmap/api").as_deref(), Some("https://example.com/uwu"));
        assert_eq!(portal_url("https://mail.example.com/api"), None);
        assert_eq!(portal_url("javascript:x/jmap/api"), None);
    }
}
