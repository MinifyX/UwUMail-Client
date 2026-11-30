//! Out-of-office replies through JMAP VacationResponse (RFC 8621 §5, `urn:ietf:params:jmap:vacationresponse`).
//!
//! There is exactly one object, `singleton`, per account. The engine carries its fields; the
//! page decides what to show and how to validate dates.

use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::jmap::{Client, MethodError};
use crate::model::VacationResponse;

const SINGLETON: &str = "singleton";

/// `VacationResponse/get` arguments for the singleton.
pub fn get_arguments(account_id: &str) -> Value {
    json!({ "accountId": account_id, "ids": [SINGLETON] })
}

/// `VacationResponse/set` arguments that update the singleton.
pub fn set_arguments(account_id: &str, vacation: &VacationResponse) -> Value {
    json!({
        "accountId": account_id,
        "update": {
            SINGLETON: {
                "isEnabled": vacation.enabled,
                "fromDate": vacation.from_date,
                "toDate": vacation.to_date,
                "subject": vacation.subject,
                "textBody": vacation.text_body,
            }
        }
    })
}

fn clean_string(value: Option<&str>, max: usize) -> String {
    value.unwrap_or_default().chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\r').take(max).collect()
}

/// Reads the singleton from a `VacationResponse/get` answer. A server without one means "off".
pub fn parse_get(arguments: &Value) -> Result<VacationResponse> {
    let Some(item) = arguments
        .get("list")
        .and_then(Value::as_array)
        .and_then(|list| list.iter().find(|item| item.get("id").and_then(Value::as_str) == Some(SINGLETON)))
    else {
        return Ok(VacationResponse::default());
    };
    let date = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(|value| clean_string(Some(value), 40))
    };
    Ok(VacationResponse {
        enabled: item.get("isEnabled").and_then(Value::as_bool).unwrap_or(false),
        from_date: date("fromDate"),
        to_date: date("toDate"),
        subject: clean_string(item.get("subject").and_then(Value::as_str), 200),
        text_body: clean_string(item.get("textBody").and_then(Value::as_str), 20_000),
    })
}

/// The problem a `set` answer reports, as a person can read it.
fn set_problem(error: &MethodError) -> String {
    match error.kind.as_str() {
        "invalidProperties" => "The mail server didn't accept these out-of-office settings.".into(),
        _ if !error.description.is_empty() => error.description.clone(),
        _ => format!("The mail server refused the out-of-office reply ({}).", error.kind),
    }
}

async fn account(client: &Client) -> Result<&str> {
    if client.session.vacation {
        Ok(&client.session.account_id)
    } else {
        Err(Error::not_supported("This mail server doesn't support out-of-office replies."))
    }
}

/// Reads the away reply of the login's own account.
pub async fn load(client: &Client) -> Result<VacationResponse> {
    let responses = client.call(vec![("VacationResponse/get", get_arguments(account(client).await?))]).await?;
    parse_get(responses.get(0, "VacationResponse/get")?)
}

/// Saves the away reply of the login's own account.
pub async fn save(client: &Client, vacation: &VacationResponse) -> Result<()> {
    let args = set_arguments(account(client).await?, vacation);
    let responses = client.call(vec![("VacationResponse/set", args)]).await?;
    let answer = responses.get(0, "VacationResponse/set")?;
    if let Some(errors) = answer.get("notUpdated").and_then(Value::as_object)
        && let Some(error) = errors.get(SINGLETON)
    {
        return Err(Error::invalid(set_problem(&MethodError {
            kind: error.get("type").and_then(Value::as_str).unwrap_or("serverFail").to_string(),
            description: error.get("description").and_then(Value::as_str).unwrap_or_default().to_string(),
        })));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_vacation_response_and_survives_control_characters() {
        let answer = json!({ "list": [{
            "id": "singleton", "isEnabled": true,
            "fromDate": "2026-12-01T00:00:00Z", "toDate": "2026-12-10T00:00:00Z",
            "subject": "Away\u{0007}", "textBody": "Back soon\u{0007}"
        }]});
        let got = parse_get(&answer).unwrap();
        assert!(got.enabled);
        assert_eq!(got.from_date.as_deref(), Some("2026-12-01T00:00:00Z"));
        assert_eq!(got.subject, "Away");
        assert_eq!(got.text_body, "Back soon");
    }

    #[test]
    fn a_missing_object_means_off() {
        assert_eq!(parse_get(&json!({ "list": [] })).unwrap(), VacationResponse::default());
    }

    #[test]
    fn set_arguments_update_the_singleton() {
        let args = set_arguments(
            "a",
            &VacationResponse {
                enabled: true,
                from_date: Some("2026-12-01T00:00:00Z".into()),
                to_date: None,
                subject: "Away".into(),
                text_body: "Back soon".into(),
            },
        );
        assert_eq!(args["accountId"], "a");
        assert_eq!(args["update"]["singleton"]["isEnabled"], true);
        assert_eq!(args["update"]["singleton"]["fromDate"], "2026-12-01T00:00:00Z");
    }
}
