//! "Als Paket erkennen": the person says one mail is about a parcel (UwUMail-Server
//! docs/jmap-shipments.md, `Shipment/fromEmail` and `Shipment/learned`, server PR #161). Kept
//! apart from `jmap_shipments` so the shape follows the server in one place.

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::jmap::Client;
use crate::jmap_shipments::{call, ignored_list, parse, valid_id};
use crate::shipments::{IgnoredSender, Shipment};

/// What the server could tell when it found no number: fills "Sendung hinzufügen".
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Suggestion {
    pub carrier: Option<String>,
    pub merchant: Option<String>,
}

/// What recognizing one mail came to. `shipment` is `None` when no parcel number or order was
/// found; the app then offers to add one by hand, filled in from `suggestion`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recognized {
    pub shipment: Option<Shipment>,
    /// A new parcel (else the mail joined one that was there).
    pub created: bool,
    pub suggestion: Option<Suggestion>,
    /// The sender address now taught as parcel mail; undoing then forgets it too.
    pub learned_sender: Option<String>,
}

fn require(client: &Client) -> Result<()> {
    if client.session.shipments && client.session.shipment_recognize {
        Ok(())
    } else {
        Err(Error::not_supported("This server can't be told which mail is a parcel."))
    }
}

/// Reads one mail again as a parcel mail, whoever sent it. `email_id` is the server's.
pub async fn recognize(client: &Client, email_id: &str, learn_sender: bool) -> Result<Recognized> {
    require(client)?;
    valid_id(email_id)?;
    let arguments = json!({ "accountId": client.session.account_id, "emailId": email_id, "learnSender": learn_sender });
    let answer = call(client, vec![("Shipment/fromEmail", arguments)]).await?.remove(0);
    Ok(read(&answer))
}

fn text(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?.as_str()?.chars().filter(|c| !c.is_control()).take(max).collect();
    (!text.trim().is_empty()).then_some(text)
}

fn read(answer: &Value) -> Recognized {
    let shipment = answer.get("shipment").filter(|value| value.is_object()).and_then(parse);
    let suggestion = answer.get("suggestion").filter(|value| value.is_object()).map(|value| Suggestion {
        carrier: text(value.get("carrier"), 40),
        merchant: text(value.get("merchant"), crate::shipments::TITLE_MAX_CHARS),
    });
    Recognized {
        created: shipment.is_some() && answer.get("created").and_then(Value::as_bool).unwrap_or(false),
        shipment,
        suggestion,
        learned_sender: text(answer.get("learnedSender"), 255),
    }
}

/// Takes back what recognizing the mail did; `forget_sender` also stops teaching its sender.
pub async fn undo(client: &Client, email_id: &str, forget_sender: bool) -> Result<()> {
    require(client)?;
    valid_id(email_id)?;
    let arguments = json!({
        "accountId": client.session.account_id, "emailId": email_id, "undo": true, "forgetSender": forget_sender,
    });
    call(client, vec![("Shipment/fromEmail", arguments)]).await.map(|_| ())
}

/// The senders whose mail always counts as parcel mail, after taking `remove` off the list.
pub async fn learned(client: &Client, remove: &[String]) -> Result<Vec<IgnoredSender>> {
    require(client)?;
    if remove.len() > 500 {
        return Err(Error::invalid("Too many senders at once."));
    }
    for id in remove {
        valid_id(id)?;
    }
    let mut arguments = json!({ "accountId": client.session.account_id });
    if !remove.is_empty() {
        arguments["remove"] = json!(remove);
    }
    let answer = call(client, vec![("Shipment/learned", arguments)]).await?.remove(0);
    Ok(ignored_list(&answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_recognized_parcel() {
        let found = read(&json!({
            "accountId": "a1", "emailId": "e42", "found": true, "created": true,
            "shipment": { "id": "s9", "carrier": "dhl", "number": "00340434", "status": "shipped", "emailIds": ["e42"] },
            "suggestion": null,
            "learnedSender": "paket\u{7}@carrier.example"
        }));
        assert_eq!(found.shipment.as_ref().map(|s| s.id.as_str()), Some("s9"));
        assert!(found.created);
        assert_eq!(found.suggestion, None);
        assert_eq!(found.learned_sender.as_deref(), Some("paket@carrier.example"));
    }

    #[test]
    fn nothing_found_brings_a_suggestion() {
        let found = read(&json!({
            "found": false, "created": false, "shipment": null,
            "suggestion": { "carrier": "dhl", "merchant": "Beispielshop" }, "learnedSender": null
        }));
        assert_eq!((found.shipment, found.created, found.learned_sender), (None, false, None));
        assert_eq!(
            found.suggestion,
            Some(Suggestion { carrier: Some("dhl".into()), merchant: Some("Beispielshop".into()) })
        );
        // A broken answer says nothing, rather than failing.
        let odd = read(&json!({ "shipment": { "carrier": "dhl" }, "created": true, "learnedSender": 3 }));
        assert_eq!((odd.shipment, odd.created, odd.learned_sender), (None, false, None));
    }
}
