//! Shipments on a UwUMail server: `Shipment/query`, `/get` and `/set` of
//! `urn:uwumail:jmap:shipments` (UwUMail-Server docs/jmap-shipments.md). Only the own account
//! has them. What the server sends is read with bounds: the server is trusted, its data isn't.

use serde_json::{Value, json};

use crate::error::{Error, ErrorCode, Result};
use crate::jmap::Client;
use crate::shipments::{self, IgnoredSender, MAX_EVENTS, MAX_PER_ACCOUNT, Shipment};
use uwumail_labels::ShipmentStatus;

const CARRIERS: [&str; 9] = ["dhl", "deutschePost", "dpd", "hermes", "gls", "ups", "amazonLogistics", "fedex", "other"];
const LOOKUP_ERRORS: [&str; 3] = ["notFound", "unavailable", "rateLimited"];
/// Why `Shipment/refresh` asked no carrier.
const NOT_REFRESHED: [&str; 4] = ["tooSoon", "notSupported", "unavailable", "notFound"];
/// Ids and short fields are never longer.
const MAX_ID: usize = 255;

fn require(client: &Client) -> Result<()> {
    if client.session.shipments { Ok(()) } else { Err(Error::not_supported("This server keeps no shipments.")) }
}

/// A refused create, update or destroy.
fn refusal(problem: &Value) -> Error {
    let kind = problem.get("type").and_then(Value::as_str).unwrap_or("serverFail");
    let description: String = problem
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or(kind)
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    match kind {
        "forbidden" | "overQuota" => Error::new(ErrorCode::Forbidden, description),
        "notFound" => Error::not_found(description),
        "alreadyExists" => Error::invalid("This shipment is already being followed."),
        "invalidProperties" | "invalidPatch" => Error::invalid(description),
        _ => Error::internal(description),
    }
}

fn clip(value: &mut Option<String>, max: usize) {
    if let Some(text) = value {
        *text = text.chars().filter(|&c| !c.is_control() && !crate::notify::is_hidden(c)).take(max).collect();
    }
}

/// One shipment as the server sent it, made safe to show; `None` without a usable id.
pub fn parse(value: &Value) -> Option<Shipment> {
    let mut shipment: Shipment = serde_json::from_value(value.clone()).ok()?;
    if shipment.id.is_empty() || shipment.id.len() > MAX_ID {
        return None;
    }
    if !CARRIERS.contains(&shipment.carrier.as_str()) {
        shipment.carrier = "other".into();
    }
    // A status this app doesn't know yet still means the parcel is on its way.
    if uwumail_labels::ShipmentStatus::from_id(&shipment.status).is_none() {
        shipment.status = "inTransit".into();
    }
    shipment.tracking_url = shipment.tracking_url.and_then(|url| crate::links::external_url(&url).ok());
    shipment.shop_tracking_url = shipment.shop_tracking_url.and_then(|url| crate::links::external_url(&url).ok());
    shipment.looked_up_at = shipment.looked_up_at.filter(|at| shipments::seconds(at) > 0);
    // An error this app doesn't know yet still means the carrier gave no answer.
    shipment.lookup_error = shipment
        .lookup_error
        .map(|error| if LOOKUP_ERRORS.contains(&error.as_str()) { error } else { "unavailable".into() });
    // Only `list` knows the account's lookup carriers.
    shipment.refreshable = false;
    for field in [&mut shipment.number, &mut shipment.order_ref] {
        clip(field, 40);
    }
    for field in [&mut shipment.title, &mut shipment.merchant] {
        clip(field, shipments::TITLE_MAX_CHARS);
    }
    crate::jmap_receipts::parse_shipment_receipts(&mut shipment.receipts);
    shipment.events.truncate(MAX_EVENTS);
    shipment.email_ids.truncate(MAX_EVENTS);
    shipment.events.sort_by_key(|event| shipments::seconds(&event.at));
    if let Some(merged) = &mut shipment.merged {
        merged.retain(|each| valid_id(&each.id).is_ok());
        merged.truncate(MAX_EVENTS);
        for each in merged {
            if !CARRIERS.contains(&each.carrier.as_str()) {
                each.carrier = "other".into();
            }
            each.tracking_url = each.tracking_url.take().and_then(|url| crate::links::external_url(&url).ok());
            clip(&mut each.number, 40);
            clip(&mut each.order_ref, 40);
            clip(&mut each.merchant, shipments::TITLE_MAX_CHARS);
        }
    }
    Some(shipment)
}

pub(crate) async fn call(client: &Client, calls: Vec<(&str, Value)>) -> Result<Vec<Value>> {
    let names: Vec<String> = calls.iter().map(|(name, _)| name.to_string()).collect();
    let responses = client.call(calls).await?;
    names
        .iter()
        .enumerate()
        .map(|(index, name)| match responses.get(index, name) {
            Ok(answer) => Ok(answer.clone()),
            Err(error) if error.kind == "forbidden" => Err(Error::new(ErrorCode::Forbidden, error.description)),
            Err(error) => Err(error.into()),
        })
        .collect()
}

/// The shipments that are hidden, or those that aren't, last changed first. Email ids are the
/// server's.
pub async fn list(client: &Client, hidden: bool) -> Result<Vec<Shipment>> {
    require(client)?;
    let account = client.session.account_id.clone();
    let answers = call(
        client,
        vec![
            (
                "Shipment/query",
                json!({ "accountId": account, "filter": { "hidden": hidden },
                        "sort": [{ "property": "updated", "isAscending": false }], "limit": MAX_PER_ACCOUNT }),
            ),
            (
                "Shipment/get",
                json!({ "accountId": account, "#ids": { "resultOf": "0", "name": "Shipment/query", "path": "/ids" } }),
            ),
        ],
    )
    .await?;
    Ok(answers[1]
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_PER_ACCOUNT)
        .filter_map(parse)
        .map(|mut shipment| {
            shipment.refreshable = refreshable(&client.session.lookup_carriers, &shipment);
            shipment
        })
        .collect())
}

/// Whether the server would ask the carrier about it now (docs/jmap-shipments.md, `notSupported`).
fn refreshable(lookup_carriers: &[String], shipment: &Shipment) -> bool {
    lookup_carriers.contains(&shipment.carrier)
        && shipment.number.is_some()
        && !matches!(shipment.status.as_str(), "delivered" | "returned" | "cancelled")
}

/// Asks the server to ask the carrier now (`Shipment/refresh`). `None` when it did, else why not:
/// `tooSoon`, `notSupported`, `unavailable` or `notFound`.
pub async fn refresh(client: &Client, id: &str) -> Result<Option<String>> {
    require(client)?;
    valid_id(id)?;
    let arguments = json!({ "accountId": client.session.account_id, "ids": [id] });
    let answer = call(client, vec![("Shipment/refresh", arguments)]).await?.remove(0);
    Ok(not_refreshed(&answer, id))
}

fn not_refreshed(answer: &Value, id: &str) -> Option<String> {
    let refreshed = answer.get("refreshed").and_then(Value::as_array).is_some_and(|ids| ids.iter().any(|v| v == id));
    if refreshed {
        return None;
    }
    let kind = answer.pointer(&format!("/notRefreshed/{}", id.replace('~', "~0").replace('/', "~1")));
    let kind = kind.and_then(|problem| problem.get("type")).and_then(Value::as_str).unwrap_or("unavailable");
    Some(if NOT_REFRESHED.contains(&kind) { kind } else { "unavailable" }.to_owned())
}

async fn set(client: &Client, arguments: Value, key: &str, id: &str) -> Result<Value> {
    require(client)?;
    let mut arguments = arguments;
    arguments["accountId"] = json!(client.session.account_id);
    let answer = call(client, vec![("Shipment/set", arguments)]).await?.remove(0);
    if let Some(problem) = answer.get(key).and_then(|failed| failed.get(id)) {
        return Err(refusal(problem));
    }
    Ok(answer)
}

/// Follows a shipment by hand; the server starts it as shipped. Returns its id. `email_id` (the
/// server's) links the mail it came from (servers with `recognize`, see `jmap_shipments_manual`).
pub async fn create(
    client: &Client,
    carrier: &str,
    number: &str,
    title: Option<&str>,
    email_id: Option<&str>,
) -> Result<String> {
    let number = shipments::normalize_number(number)?;
    let title = shipments::normalize_title(title)?;
    let carrier = if CARRIERS.contains(&carrier) { carrier } else { "other" };
    let mut object = json!({ "carrier": carrier, "number": number });
    if let Some(title) = title {
        object["title"] = json!(title);
    }
    if let Some(email_id) = email_id {
        valid_id(email_id)?;
        object["emailIds"] = json!([email_id]);
    }
    let answer = set(client, json!({ "create": { "new": object } }), "notCreated", "new").await?;
    answer
        .pointer("/created/new/id")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| Error::internal("The server didn't add the shipment."))
}

pub(crate) fn valid_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > MAX_ID || id.chars().any(|c| c.is_control()) {
        return Err(Error::invalid("That shipment id makes no sense."));
    }
    Ok(())
}

/// Renames (`Some(None)` goes back to the shop's name) or hides one.
pub async fn update(client: &Client, id: &str, title: Option<Option<&str>>, hidden: Option<bool>) -> Result<()> {
    valid_id(id)?;
    let mut object = json!({});
    if let Some(title) = title {
        object["title"] = json!(shipments::normalize_title(title)?);
    }
    if let Some(hidden) = hidden {
        object["hidden"] = json!(hidden);
    }
    set(client, json!({ "update": { id: object } }), "notUpdated", id).await.map(|_| ())
}

/// Marks one `status` at `at` by hand (`addEvents`), or takes that mark back (`removeEvents`,
/// UwUMail-Server 0.37.2 and later).
pub async fn mark(client: &Client, id: &str, at: &str, status: ShipmentStatus, undo: bool) -> Result<()> {
    valid_id(id)?;
    let key = if undo { "removeEvents" } else { "addEvents" };
    let object = json!({ key: [{ "at": at, "status": status.id() }] });
    set(client, json!({ "update": { id: object } }), "notUpdated", id).await.map(|_| ())
}

/// Puts `other` into `id` (`mergeIds`), or takes it back out (`unmergeIds`, UwUMail-Server 0.40.0
/// and later; an older one refuses with invalidProperties).
pub async fn merge(client: &Client, id: &str, other: &str, undo: bool) -> Result<()> {
    valid_id(id)?;
    valid_id(other)?;
    let key = if undo { "unmergeIds" } else { "mergeIds" };
    set(client, json!({ "update": { id: { key: [other] } } }), "notUpdated", id).await.map(|_| ())
}

/// Deletes one; with `ignore_senders` the server also stops making parcels from its senders' mail.
pub async fn destroy(client: &Client, id: &str, ignore_senders: bool) -> Result<()> {
    valid_id(id)?;
    set(client, destroy_arguments(id, ignore_senders), "notDestroyed", id).await.map(|_| ())
}

fn destroy_arguments(id: &str, ignore_senders: bool) -> Value {
    let mut arguments = json!({ "destroy": [id] });
    if ignore_senders {
        arguments["onDestroyIgnoreSenders"] = json!(true);
    }
    arguments
}

/// The senders whose mail makes no parcel (`Shipment/ignored`), after taking `remove` off the list.
pub async fn ignored(client: &Client, remove: &[String]) -> Result<Vec<IgnoredSender>> {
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
    let answer = call(client, vec![("Shipment/ignored", arguments)]).await?.remove(0);
    Ok(ignored_list(&answer))
}

pub(crate) fn ignored_list(answer: &Value) -> Vec<IgnoredSender> {
    answer
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_PER_ACCOUNT)
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Value::as_str).filter(|id| valid_id(id).is_ok())?;
            let mut sender = entry.get("sender").and_then(Value::as_str).map(String::from);
            clip(&mut sender, MAX_ID);
            Some(IgnoredSender { id: id.into(), sender: sender.filter(|s| !s.is_empty())? })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_server_sends_with_bounds() {
        let shipment = parse(&json!({
            "id": "s7", "carrier": "rocket", "number": "123", "status": "teleported",
            "trackingUrl": "javascript:alert(1)", "title": "a\u{0}b", "hidden": true,
            "expected": { "from": "2026-11-15T10:00:00+01:00", "to": null, "allDay": false },
            "emailIds": ["M1"], "events": [
                { "at": "2026-11-12T10:00:00Z", "status": "delivered", "source": "client", "clientName": "HA" },
                { "at": "2026-11-11T10:00:00Z", "status": "shipped", "source": "mail", "emailId": "M1" }
            ],
            "unknown": 1
        }))
        .unwrap();
        assert_eq!(shipment.carrier, "other");
        assert_eq!(shipment.status, "inTransit");
        assert_eq!(shipment.tracking_url, None);
        assert_eq!(shipment.title.as_deref(), Some("ab"));
        assert_eq!(shipment.events[0].status, "shipped");
        assert_eq!(shipment.events[1].client_name.as_deref(), Some("HA"));
        assert!(shipment.expected.is_some_and(|expected| !expected.all_day));
        assert_eq!(parse(&json!({ "carrier": "dhl" })), None);
        assert_eq!(parse(&json!({ "id": 5 })), None);
        let tracked = parse(&json!({ "id": "s1", "trackingUrl": "https://tracking.example/?n=1" })).unwrap();
        assert_eq!(tracked.tracking_url.as_deref(), Some("https://tracking.example/?n=1"));
    }

    #[test]
    fn reads_the_lookup_fields_and_does_without_them() {
        let shipment = parse(&json!({
            "id": "s7", "carrier": "dhl", "number": "00340434", "status": "inTransit",
            "shopTrackingUrl": "https://www.shop.example/sendungsverfolgung/?orderNo=12345",
            "lookedUpAt": "2026-11-15T08:12:00Z", "lookupError": "rateLimited",
            "events": [{ "at": "2026-11-15T08:12:00Z", "status": "inTransit", "source": "carrier" }]
        }))
        .unwrap();
        assert_eq!(
            shipment.shop_tracking_url.as_deref(),
            Some("https://www.shop.example/sendungsverfolgung/?orderNo=12345")
        );
        assert_eq!(shipment.looked_up_at.as_deref(), Some("2026-11-15T08:12:00Z"));
        assert_eq!(shipment.lookup_error.as_deref(), Some("rateLimited"));
        assert_eq!(shipment.events[0].source, "carrier");
        assert!(refreshable(&["dhl".into()], &shipment));
        assert!(!refreshable(&["ups".into()], &shipment));
        assert!(!refreshable(&["dhl".into()], &Shipment { status: "delivered".into(), ..shipment.clone() }));
        assert!(!refreshable(&["dhl".into()], &Shipment { number: None, ..shipment }));

        let odd = parse(&json!({
            "id": "s8", "shopTrackingUrl": "javascript:alert(1)", "lookedUpAt": "gestern",
            "lookupError": "exploded", "refreshable": true
        }))
        .unwrap();
        assert_eq!((odd.shop_tracking_url, odd.looked_up_at), (None, None));
        assert_eq!(odd.lookup_error.as_deref(), Some("unavailable"));
        assert!(!odd.refreshable);

        // An older server sends none of them.
        let old = parse(&json!({ "id": "s1", "carrier": "dhl", "status": "shipped" })).unwrap();
        assert_eq!((old.shop_tracking_url, old.looked_up_at, old.lookup_error), (None, None, None));
    }

    #[test]
    fn refresh_answers_say_why_not() {
        assert_eq!(not_refreshed(&json!({ "refreshed": ["s7"], "notRefreshed": {} }), "s7"), None);
        let answer =
            json!({ "refreshed": [], "notRefreshed": { "s7": { "type": "tooSoon" }, "a/b": { "type": "weird" } } });
        assert_eq!(not_refreshed(&answer, "s7").as_deref(), Some("tooSoon"));
        assert_eq!(not_refreshed(&answer, "a/b").as_deref(), Some("unavailable"));
        assert_eq!(not_refreshed(&json!({}), "s9").as_deref(), Some("unavailable"));
    }

    #[test]
    fn reads_merged_parcels_and_does_without_them() {
        let shipment = parse(&json!({
            "id": "s7", "carrier": "dhl", "merged": [
                { "id": "s3", "carrier": "rocket", "number": "1\u{0}2", "trackingUrl": "javascript:alert(1)",
                  "merchant": "Shop", "orderRef": "A-1" },
                { "id": "", "carrier": "dhl" },
                { "id": "s4", "carrier": "ups", "trackingUrl": "https://tracking.example/?n=4" }
            ]
        }))
        .unwrap();
        let merged = shipment.merged.unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!((merged[0].carrier.as_str(), merged[0].number.as_deref()), ("other", Some("12")));
        assert_eq!(merged[0].tracking_url, None);
        assert_eq!(merged[0].order_ref.as_deref(), Some("A-1"));
        assert_eq!(merged[1].tracking_url.as_deref(), Some("https://tracking.example/?n=4"));
        // An older server sends no `merged`: it can't merge.
        assert_eq!(parse(&json!({ "id": "s1" })).unwrap().merged, None);
        assert_eq!(parse(&json!({ "id": "s1", "merged": [] })).unwrap().merged, Some(vec![]));
    }

    #[test]
    fn deleting_ignores_senders_only_when_asked() {
        assert_eq!(destroy_arguments("s7", false), json!({ "destroy": ["s7"] }));
        assert_eq!(destroy_arguments("s7", true), json!({ "destroy": ["s7"], "onDestroyIgnoreSenders": true }));
    }

    #[test]
    fn reads_the_ignored_senders_with_bounds() {
        let list = ignored_list(&json!({ "list": [
            { "id": "i1", "sender": "shop@example.com" },
            { "id": "i2" },
            { "id": 3, "sender": "x@example.com" },
            { "id": "i4", "sender": "a\u{7}b@example.org" }
        ] }));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], IgnoredSender { id: "i1".into(), sender: "shop@example.com".into() });
        assert_eq!(list[1].sender, "ab@example.org");
        assert!(ignored_list(&json!({})).is_empty());
    }

    #[test]
    fn refusals_say_what_went_wrong() {
        assert_eq!(refusal(&json!({ "type": "overQuota" })).code, ErrorCode::Forbidden);
        assert_eq!(refusal(&json!({ "type": "alreadyExists" })).code, ErrorCode::InvalidInput);
        assert_eq!(refusal(&json!({ "type": "notFound" })).code, ErrorCode::NotFound);
    }
}
