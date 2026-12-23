//! "Als Paket erkennen": the person says one mail is about a parcel (UwUMail-Server
//! docs/jmap-shipments.md, `Shipment/recognize` and `Shipment/learned`). Kept apart from
//! `jmap_shipments` so the shape can follow the server in one place.
//!
//! Wire shape (server branch fix/parcel-dhl-manual):
//! - capability: `recognize: true` in the own account's `urn:uwumail:jmap:shipments`
//! - `Shipment/recognize { accountId, emailId, learnSender }` →
//!   `{ shipment: Shipment | null, created, learnedSender: { id, sender } | null }`;
//!   `{ accountId, emailId, undo: true }` takes back what that call did
//! - `Shipment/learned { accountId, remove? }` → `{ list: [{ id, sender }] }`, like `Shipment/ignored`
//! - `Shipment/set` create takes `emailIds` to link the mail to a parcel added by hand

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::jmap::Client;
use crate::jmap_shipments::{call, ignored_list, parse, valid_id};
use crate::shipments::{IgnoredSender, Shipment};

/// What recognizing one mail came to. `shipment` is `None` when no parcel number was found; the
/// app then offers to add one by hand.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recognized {
    pub shipment: Option<Shipment>,
    /// A new parcel (else the mail joined one that was there).
    pub created: bool,
    /// The sender now on the account's list of learned parcel senders.
    pub learned_sender: Option<IgnoredSender>,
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
    let answer = call(client, vec![("Shipment/recognize", arguments)]).await?.remove(0);
    Ok(read(&answer))
}

fn read(answer: &Value) -> Recognized {
    let shipment = answer.get("shipment").filter(|value| value.is_object()).and_then(parse);
    let learned_sender = answer
        .get("learnedSender")
        .map(|sender| ignored_list(&json!({ "list": [sender] })))
        .and_then(|mut list| list.pop());
    Recognized {
        created: shipment.is_some() && answer.get("created").and_then(Value::as_bool).unwrap_or(false),
        shipment,
        learned_sender,
    }
}

/// Takes back what recognizing the mail did: the parcel it made or the link to the one it joined,
/// and the learned sender.
pub async fn undo(client: &Client, email_id: &str) -> Result<()> {
    require(client)?;
    valid_id(email_id)?;
    let arguments = json!({ "accountId": client.session.account_id, "emailId": email_id, "undo": true });
    call(client, vec![("Shipment/recognize", arguments)]).await.map(|_| ())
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
            "shipment": { "id": "s9", "carrier": "dhl", "number": "00340434", "status": "shipped", "emailIds": ["M7"] },
            "created": true,
            "learnedSender": { "id": "l1", "sender": "paket\u{7}@carrier.example" }
        }));
        assert_eq!(found.shipment.as_ref().map(|s| s.id.as_str()), Some("s9"));
        assert!(found.created);
        assert_eq!(
            found.learned_sender,
            Some(IgnoredSender { id: "l1".into(), sender: "paket@carrier.example".into() })
        );
    }

    #[test]
    fn nothing_found_is_no_parcel() {
        let found = read(&json!({ "shipment": null, "created": true, "learnedSender": null }));
        assert_eq!(found, Recognized { shipment: None, created: false, learned_sender: None });
        // A broken answer says the same, rather than failing.
        let odd = read(&json!({ "shipment": { "carrier": "dhl" }, "learnedSender": { "id": 3 } }));
        assert_eq!((odd.shipment, odd.learned_sender), (None, None));
    }
}
