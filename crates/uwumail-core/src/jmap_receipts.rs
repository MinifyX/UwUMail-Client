//! Receipts („Belege“) on a UwUMail server: `Receipt/query`, `/get`, `/set` and `/export` of
//! `urn:uwumail:jmap:receipts` (UwUMail-Server docs/jmap-receipts.md). Only the own account has
//! them, and only while its parcels are on. What the server sends is read with bounds.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Error, ErrorCode, Result};
use crate::jmap::Client;

/// Receipts one `Receipt/query` answers at most (the server's cap).
const PAGE: usize = 500;
/// Pages one list loads at most; beyond, the list says it is not complete.
const MAX_PAGES: usize = 10;
const KINDS: [&str; 3] = ["payment", "invoice", "refund"];
const FORMATS: [&str; 2] = ["csv", "zip"];
const MAX_ID: usize = 255;
/// Mails and documents of one receipt, at most.
const MAX_PARTS: usize = 100;

/// How the server keeps the own account's receipts (its `accountCapabilities` entry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptsSession {
    /// Days a deleted business receipt waits in the trash.
    pub grace_days: u32,
    pub retention_years: u32,
    /// `csv`, `zip`.
    pub export_formats: Vec<String>,
}

impl ReceiptsSession {
    pub fn parse(capability: &Value) -> Self {
        let positive = |key: &str, fallback: u32| {
            capability
                .get(key)
                .and_then(Value::as_u64)
                .filter(|&n| (1..=100).contains(&n))
                .map_or(fallback, |n| n as u32)
        };
        let listed = capability.get("exportFormats").and_then(Value::as_array);
        Self {
            grace_days: positive("graceDays", 30),
            retention_years: positive("retentionYears", 10),
            export_formats: FORMATS
                .iter()
                .filter(|format| listed.is_none_or(|list| list.iter().any(|v| v == **format)))
                .map(|format| format.to_string())
                .collect(),
        }
    }
}

/// A PDF of a receipt's mails, kept with it even when the mail is gone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReceiptDocument {
    /// This device's message id while the mail is here.
    pub email_id: Option<String>,
    pub blob_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub mime_type: String,
    pub size: u64,
}

/// One receipt as the page shows it. `id` is unique within its account only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Receipt {
    pub account_id: String,
    pub id: String,
    /// `payment`, `invoice` or `refund`.
    pub kind: String,
    /// Minor units, negative for a refund.
    pub amount: i64,
    pub currency: String,
    pub payee: String,
    pub payee_address: Option<String>,
    pub provider: Option<String>,
    pub method: Option<String>,
    pub transaction_id: Option<String>,
    pub order_ref: Option<String>,
    pub invoice_ref: Option<String>,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub business: bool,
    pub merchant_remembered: bool,
    pub shipment_id: Option<String>,
    /// Its mails that are stored here, oldest first (this device's message ids).
    pub email_ids: Vec<String>,
    pub documents: Vec<ReceiptDocument>,
    pub trashed_at: Option<String>,
    pub purge_after: Option<String>,
    pub created: String,
    pub updated: String,
}

/// A receipt as a parcel lists it (`Shipment.receipts`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShipmentReceipt {
    pub id: String,
    pub kind: String,
    pub amount: i64,
    pub currency: String,
    pub method: Option<String>,
    /// It has a PDF.
    pub invoice: bool,
}

/// `Receipt/query` conditions as the page sends them; `email_id` is the server's here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReceiptFilter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub business: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shipment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trashed: Option<bool>,
}

/// What `Receipt/set` may change here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReceiptPatch {
    pub business: Option<bool>,
    pub merchant_remembered: Option<bool>,
    /// Back from the trash.
    pub restore: bool,
}

/// What `Receipt/export` makes: one calendar span, all or business receipts only.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptExport {
    pub after: String,
    pub before: String,
    pub business: bool,
    pub format: String,
}

const EXPORT_LIMIT: usize = 110 * 1024 * 1024;

fn require(client: &Client) -> Result<()> {
    if client.session.receipts.is_some() { Ok(()) } else { Err(Error::not_supported("This server keeps no receipts.")) }
}

/// A real calendar day `YYYY-MM-DD` (the page's date formatting throws on 2026-02-31).
fn is_day(text: &str) -> bool {
    text.len() == 10 && chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

/// A UTC time as the server sends it, or a day; anything else is dropped (security-audit-2026-12-14 BL-1).
fn time_or_day(value: &mut Option<String>) {
    clip(value, 40);
    if value.as_deref().is_some_and(|text| !is_day(text) && chrono::DateTime::parse_from_rfc3339(text).is_err()) {
        *value = None;
    }
}

pub fn valid_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > MAX_ID || id.chars().any(|c| c.is_control()) {
        return Err(Error::invalid("That receipt id makes no sense."));
    }
    Ok(())
}

fn clip(value: &mut Option<String>, max: usize) {
    if let Some(text) = value {
        *text = text.chars().filter(|&c| !c.is_control() && !crate::notify::is_hidden(c)).take(max).collect();
    }
    if value.as_deref() == Some("") {
        *value = None;
    }
}

fn clip_text(text: &mut String, max: usize) {
    let mut value = Some(std::mem::take(text));
    clip(&mut value, max);
    *text = value.unwrap_or_default();
}

fn kind_of(kind: &str) -> String {
    if KINDS.contains(&kind) { kind } else { "payment" }.to_owned()
}

fn currency_of(currency: &str) -> String {
    if currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase()) { currency } else { "EUR" }.to_owned()
}

/// One receipt as the server sent it, made safe to show; `None` without a usable id or date.
/// Email ids are still the server's.
pub fn parse(value: &Value) -> Option<Receipt> {
    let mut receipt: Receipt = serde_json::from_value(value.clone()).ok()?;
    if valid_id(&receipt.id).is_err() || !is_day(&receipt.date) {
        return None;
    }
    receipt.kind = kind_of(&receipt.kind);
    receipt.currency = currency_of(&receipt.currency);
    clip_text(&mut receipt.payee, 200);
    clip(&mut receipt.payee_address, MAX_ID);
    for field in [&mut receipt.provider, &mut receipt.transaction_id, &mut receipt.order_ref, &mut receipt.invoice_ref]
    {
        clip(field, 80);
    }
    clip(&mut receipt.method, 120);
    receipt.shipment_id = receipt.shipment_id.filter(|id| valid_id(id).is_ok());
    receipt.email_ids.retain(|id| valid_id(id).is_ok());
    receipt.email_ids.truncate(MAX_PARTS);
    receipt.documents.retain(|document| valid_id(&document.blob_id).is_ok());
    receipt.documents.truncate(MAX_PARTS);
    for document in &mut receipt.documents {
        clip_text(&mut document.name, 200);
        if document.name.is_empty() {
            document.name = "beleg.pdf".into();
        }
        document.mime_type = "application/pdf".into();
        document.email_id = document.email_id.take().filter(|id| valid_id(id).is_ok());
    }
    for field in [&mut receipt.trashed_at, &mut receipt.purge_after] {
        time_or_day(field);
    }
    clip_text(&mut receipt.created, 40);
    clip_text(&mut receipt.updated, 40);
    Some(receipt)
}

/// `Shipment.receipts`, read with the same bounds.
pub fn parse_shipment_receipts(list: &mut Vec<ShipmentReceipt>) {
    list.retain(|receipt| valid_id(&receipt.id).is_ok());
    list.truncate(MAX_PARTS);
    for receipt in list {
        receipt.kind = kind_of(&receipt.kind);
        receipt.currency = currency_of(&receipt.currency);
        clip(&mut receipt.method, 120);
    }
}

/// A refused update or destroy.
fn refusal(problem: &Value) -> Error {
    let kind = problem.get("type").and_then(Value::as_str).unwrap_or("serverFail");
    let mut description = problem.get("description").and_then(Value::as_str).map(String::from);
    clip(&mut description, 300);
    let description = description.unwrap_or_else(|| kind.to_owned());
    match kind {
        "forbidden" => Error::new(ErrorCode::Forbidden, description),
        "notFound" => Error::not_found(description),
        "invalidProperties" | "invalidPatch" => Error::invalid(description),
        _ => Error::internal(description),
    }
}

async fn call(client: &Client, calls: Vec<(&str, Value)>) -> Result<Vec<Value>> {
    require(client)?;
    let names: Vec<String> = calls.iter().map(|(name, _)| name.to_string()).collect();
    let responses = client.call(calls).await?;
    names
        .iter()
        .enumerate()
        .map(|(index, name)| match responses.get(index, name) {
            Ok(answer) => Ok(answer.clone()),
            Err(error) if error.kind == "forbidden" => Err(Error::new(ErrorCode::Forbidden, error.description)),
            Err(error) if error.kind == "requestTooLarge" => Err(Error::invalid("Too many receipts for one file.")),
            Err(error) => Err(error.into()),
        })
        .collect()
}

/// The filter as the server takes it: only what is set, the search text trimmed, days checked.
fn filter_arguments(filter: &ReceiptFilter) -> Result<Value> {
    let mut filter = filter.clone();
    filter.text = filter.text.map(|text| text.trim().chars().take(200).collect::<String>()).filter(|t| !t.is_empty());
    for day in [&filter.after, &filter.before].into_iter().flatten() {
        if !is_day(day) {
            return Err(Error::invalid("That is no day."));
        }
    }
    if let Some(kind) = &filter.kind
        && !KINDS.contains(&kind.as_str())
    {
        return Err(Error::invalid("That is no kind of receipt."));
    }
    for id in [&filter.email_id, &filter.shipment_id].into_iter().flatten() {
        valid_id(id)?;
    }
    Ok(serde_json::to_value(filter)?)
}

/// The receipts the filter names, newest first, page by page (the server answers at most
/// `PAGE` a query). The bool is false when `MAX_PAGES` stopped it before the last one.
pub async fn list(client: &Client, filter: &ReceiptFilter) -> Result<(Vec<Receipt>, bool)> {
    let account = client.session.account_id.clone();
    let filter = filter_arguments(filter)?;
    let mut receipts = Vec::new();
    let mut position = 0;
    for _ in 0..MAX_PAGES {
        let answers = call(
            client,
            vec![
                (
                    "Receipt/query",
                    json!({ "accountId": account, "filter": filter, "position": position, "limit": PAGE,
                            "calculateTotal": true, "sort": [{ "property": "date", "isAscending": false }] }),
                ),
                (
                    "Receipt/get",
                    json!({ "accountId": account, "#ids": { "resultOf": "0", "name": "Receipt/query", "path": "/ids" } }),
                ),
            ],
        )
        .await?;
        let asked = answers[0].get("ids").and_then(Value::as_array).map_or(0, Vec::len).min(PAGE);
        let total = answers[0].get("total").and_then(Value::as_u64);
        receipts.extend(
            answers[1].get("list").and_then(Value::as_array).into_iter().flatten().take(PAGE).filter_map(parse),
        );
        position += asked;
        if asked == 0 || total.is_none_or(|total| position as u64 >= total) {
            return Ok((receipts, true));
        }
    }
    Ok((receipts, false))
}

fn update_object(patch: &ReceiptPatch) -> Value {
    let mut object = json!({});
    if let Some(business) = patch.business {
        object["business"] = json!(business);
    }
    if let Some(remembered) = patch.merchant_remembered {
        object["merchantRemembered"] = json!(remembered);
    }
    if patch.restore {
        object["restore"] = json!(true);
    }
    object
}

/// Marks it business, remembers its payee or takes it back from the trash.
pub async fn update(client: &Client, id: &str, patch: &ReceiptPatch) -> Result<()> {
    valid_id(id)?;
    let arguments = json!({ "accountId": client.session.account_id, "update": { id: update_object(patch) } });
    let answer = call(client, vec![("Receipt/set", arguments)]).await?.remove(0);
    match answer.get("notUpdated").and_then(|failed| failed.get(id)) {
        Some(problem) => Err(refusal(problem)),
        None => Ok(()),
    }
}

/// Deletes it: gone at once, or (business) into the trash. Returns until when it waits there.
pub async fn destroy(client: &Client, id: &str) -> Result<Option<String>> {
    valid_id(id)?;
    let account = client.session.account_id.clone();
    let answers = call(
        client,
        vec![
            ("Receipt/set", json!({ "accountId": account, "destroy": [id] })),
            (
                "Receipt/get",
                json!({ "accountId": account, "ids": [id], "properties": ["id", "trashedAt", "purgeAfter"] }),
            ),
        ],
    )
    .await?;
    if let Some(problem) = answers[0].get("notDestroyed").and_then(|failed| failed.get(id)) {
        return Err(refusal(problem));
    }
    Ok(trashed_until(&answers[1], id))
}

fn trashed_until(answer: &Value, id: &str) -> Option<String> {
    let found = answer.get("list").and_then(Value::as_array)?.iter().find(|item| item.get("id") == Some(&json!(id)))?;
    let mut until = found.get("purgeAfter").and_then(Value::as_str).map(String::from);
    time_or_day(&mut until);
    until
}

/// `name` with the extension `ext` (`pdf`, `csv`, `zip`), so a saved file is never one that runs.
pub fn with_extension(name: &str, ext: &str) -> String {
    let name = name.trim();
    let base = if name.is_empty() { "belege" } else { name };
    if base.to_ascii_lowercase().ends_with(&format!(".{ext}")) { base.to_owned() } else { format!("{base}.{ext}") }
}

/// Makes the CSV or ZIP on the server and downloads it: its name and bytes.
pub async fn export(client: &Client, input: &ReceiptExport) -> Result<(String, Vec<u8>)> {
    if !FORMATS.contains(&input.format.as_str()) {
        return Err(Error::invalid("That is no export format."));
    }
    if !is_day(&input.after) || !is_day(&input.before) {
        return Err(Error::invalid("That is no day."));
    }
    let account = client.session.account_id.clone();
    let mut arguments =
        json!({ "accountId": account, "after": input.after, "before": input.before, "format": input.format });
    if input.business {
        arguments["business"] = json!(true);
    }
    let answer = call(client, vec![("Receipt/export", arguments)]).await?.remove(0);
    let blob_id = answer
        .get("blobId")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id).is_ok())
        .ok_or_else(|| Error::internal("The server made no export."))?
        .to_owned();
    let mut name = answer.get("name").and_then(Value::as_str).map(String::from);
    clip(&mut name, 100);
    let name = with_extension(name.as_deref().unwrap_or("belege"), &input.format);
    let mime = if input.format == "zip" { "application/zip" } else { "text/csv" };
    // The server makes no export over 100 MB (BL-6).
    let bytes = client.download_within(&client.session.account_id, &blob_id, &name, mime, EXPORT_LIMIT).await?;
    Ok((name, bytes))
}

/// A receipt's PDF, also after its mail is gone.
pub async fn document(client: &Client, blob_id: &str, name: &str) -> Result<(String, Vec<u8>)> {
    require(client)?;
    valid_id(blob_id)?;
    let mut name = name.to_owned();
    clip_text(&mut name, 100);
    let name = with_extension(&name, "pdf");
    let bytes = client.download(blob_id, &name, "application/pdf").await?;
    Ok((name, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_server_sends_with_bounds() {
        let receipt = parse(&json!({
            "id": "r12", "kind": "bribe", "amount": 2600, "currency": "eur", "payee": "Beispiel\u{0}handel",
            "method": "PayPal", "transactionId": "1AB", "date": "2026-12-12", "business": true,
            "emailIds": ["e42", ""], "shipmentId": "",
            "documents": [
                { "emailId": "e42", "blobId": "B1", "name": "", "type": "text/html", "size": 3 },
                { "emailId": null, "blobId": "" }
            ],
            "unknown": 1
        }))
        .unwrap();
        assert_eq!(receipt.kind, "payment");
        assert_eq!(receipt.currency, "EUR");
        assert_eq!(receipt.payee, "Beispielhandel");
        assert_eq!(receipt.email_ids, ["e42"]);
        assert_eq!(receipt.shipment_id, None);
        assert_eq!(receipt.documents.len(), 1);
        assert_eq!(receipt.documents[0].name, "beleg.pdf");
        assert_eq!(receipt.documents[0].mime_type, "application/pdf");
        assert!(receipt.business);
        assert_eq!(parse(&json!({ "id": "r1", "date": "12.12.2026" })), None);
        assert_eq!(parse(&json!({ "date": "2026-12-12" })), None);
        assert_eq!(parse(&json!({ "id": "r1", "date": "2026-12-12", "amount": 1.5 })), None);
        let refund = parse(&json!({ "id": "r2", "kind": "refund", "amount": -1200, "date": "2026-12-01" })).unwrap();
        assert_eq!((refund.kind.as_str(), refund.amount), ("refund", -1200));
    }

    #[test]
    fn reads_the_capability_and_does_without_it() {
        let session =
            ReceiptsSession::parse(&json!({ "graceDays": 14, "retentionYears": 0, "exportFormats": ["zip", "pdf"] }));
        assert_eq!(
            session,
            ReceiptsSession { grace_days: 14, retention_years: 10, export_formats: vec!["zip".into()] }
        );
        let empty = ReceiptsSession::parse(&Value::Null);
        assert_eq!((empty.grace_days, empty.export_formats.len()), (30, 2));
    }

    #[test]
    fn filters_only_what_is_set_and_checks_it() {
        let filter = ReceiptFilter { text: Some("  paypal ".into()), business: Some(true), ..Default::default() };
        assert_eq!(filter_arguments(&filter).unwrap(), json!({ "text": "paypal", "business": true }));
        let blank = ReceiptFilter { text: Some("   ".into()), ..Default::default() };
        assert_eq!(filter_arguments(&blank).unwrap(), json!({}));
        assert!(filter_arguments(&ReceiptFilter { after: Some("2026-1-1".into()), ..Default::default() }).is_err());
        assert!(filter_arguments(&ReceiptFilter { kind: Some("bribe".into()), ..Default::default() }).is_err());
    }

    #[test]
    fn updates_only_what_the_patch_names() {
        assert_eq!(
            update_object(&ReceiptPatch { business: Some(false), ..Default::default() }),
            json!({ "business": false })
        );
        assert_eq!(update_object(&ReceiptPatch { restore: true, ..Default::default() }), json!({ "restore": true }));
    }

    #[test]
    fn says_until_when_a_deleted_one_waits() {
        let answer = json!({ "list": [{ "id": "r1", "trashedAt": "2026-12-12", "purgeAfter": "2027-01-11" }] });
        assert_eq!(trashed_until(&answer, "r1").as_deref(), Some("2027-01-11"));
        assert_eq!(trashed_until(&json!({ "list": [], "notFound": ["r1"] }), "r1"), None);
        let utc = json!({ "list": [{ "id": "r1", "purgeAfter": "2027-01-13T13:36:27Z" }] });
        assert_eq!(trashed_until(&utc, "r1").as_deref(), Some("2027-01-13T13:36:27Z"));
        for broken in ["2027-02-31", "morgen", "2027-13-01T00:00:00Z"] {
            let answer = json!({ "list": [{ "id": "r1", "purgeAfter": broken }] });
            assert_eq!(trashed_until(&answer, "r1"), None, "{broken}");
        }
        assert_eq!(parse(&json!({ "id": "r1", "date": "2026-02-31" })), None);
    }

    #[test]
    fn saved_files_keep_their_kind() {
        assert_eq!(with_extension("Rechnung.PDF", "pdf"), "Rechnung.PDF");
        assert_eq!(with_extension("tool.exe", "pdf"), "tool.exe.pdf");
        assert_eq!(with_extension("", "zip"), "belege.zip");
        assert_eq!(with_extension("belege-2026.csv", "csv"), "belege-2026.csv");
    }

    #[test]
    fn refusals_say_what_went_wrong() {
        assert_eq!(refusal(&json!({ "type": "forbidden", "description": "bis 11.01." })).code, ErrorCode::Forbidden);
        assert_eq!(refusal(&json!({ "type": "notFound" })).code, ErrorCode::NotFound);
        assert_eq!(refusal(&json!({ "type": "invalidProperties" })).code, ErrorCode::InvalidInput);
    }
}
