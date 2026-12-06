//! People data on contacts (`urn:uwumail:jmap:prm`) against a fake UwUMail server on this machine:
//! what it sends is read with bounds, what goes out is what the contract allows. Runs everywhere.

use crate::support;

use serde_json::{Value, json};
use support::{Request, Response, http_stub};
use uwumail_core::error::ErrorCode;
use uwumail_core::jmap::{CORE, Client, MAIL, PRM};
use uwumail_core::jmap_prm;

fn session(prm: bool) -> Value {
    let mut session = json!({
        "capabilities": { CORE: { "maxObjectsInGet": 500 }, MAIL: {} },
        "accounts": { "a1": { "name": "mini@a.test", "accountCapabilities": { MAIL: {} } } },
        "primaryAccounts": { MAIL: "a1" },
        "username": "mini@a.test",
        "apiUrl": "/api",
        "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/upload/{accountId}/",
        "state": "s1",
    });
    if prm {
        session["capabilities"][PRM] = json!({});
        session["accounts"]["a1"]["accountCapabilities"][PRM] =
            json!({ "maxEntries": 50000, "maxEntriesPerCard": 2000, "maxContactsPerActivity": 20, "calendars": true });
    }
    session
}

fn entries() -> Value {
    json!([
        { "id": "y1", "kind": "note", "contactIds": ["k42"], "text": "x".repeat(50_000), "pinned": true },
        { "id": "y2", "kind": "journal", "contactIds": ["k42"] },
        { "id": "y3", "kind": "relationship", "contactIds": ["k42"], "relation": "parent",
          "relatedContactId": "k17", "pairId": "y4" },
        { "id": "y5", "kind": "debt", "contactIds": ["k42"], "direction": "owesMe",
          "amount": { "amount": "35.00", "currency": "EUR" } },
        { "id": "y6", "kind": "gift", "contactIds": ["k42"], "direction": "idea", "url": "file:///etc/passwd" },
    ])
}

fn answer(request: &Request, prm: bool) -> Response {
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&session(prm));
    }
    if request.path.starts_with("/download/") {
        return Response::new(200, b"BEGIN:VCARD\r\nEND:VCARD\r\n".to_vec());
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let calls = body["methodCalls"].as_array().cloned().unwrap_or_default();
    let responses: Vec<Value> = calls
        .iter()
        .map(|call| {
            let (name, arguments, id) = (call[0].as_str().unwrap_or_default(), &call[1], &call[2]);
            let result = match name {
                "ContactEntry/query" => json!({ "ids": ["y1", "y2", "y3", "y5", "y6"] }),
                "ContactEntry/get" => json!({ "list": entries() }),
                "ContactEntry/set" if arguments["create"]["new"]["kind"] == "debt" => {
                    json!({ "notCreated": { "new": { "type": "invalidProperties", "description": "amount\u{7}" } } })
                }
                "ContactEntry/set" if arguments.get("create").is_some() => {
                    json!({ "created": { "new": { "id": "y9" } } })
                }
                "ContactEntry/set" if arguments.get("destroy").is_some() => {
                    json!({ "notDestroyed": { "y404": { "type": "notFound" } } })
                }
                "ContactEntry/set" => json!({ "updated": { "y1": null } }),
                "Core/echo" => arguments.clone(),
                "Mailbox/get" => json!({ "list": [
                    { "id": "m1", "role": "inbox" }, { "id": "m6", "role": "junk" }, { "id": "m7", "role": "trash" }
                ] }),
                "Email/query" => json!({ "ids": ["e1", "e2"], "total": 60, "position": 0 }),
                "Email/get" => json!({ "list": [
                    { "id": "e1", "subject": "Hallo\u{0}", "receivedAt": "2026-11-28T10:00:00Z",
                      "from": [{ "name": "Lena", "email": "lena@example.com" }] },
                    { "id": "e2", "subject": "ohne Datum" },
                ] }),
                _ => return json!(["error", { "type": "unknownMethod" }, id]),
            };
            json!([name, result, id])
        })
        .collect();
    Response::json(&json!({ "methodResponses": responses, "sessionState": "s1" }))
}

async fn client(stub: &support::Stub) -> Client {
    let http = reqwest::Client::builder().build().unwrap();
    Client::connect(&http, stub.url("127.0.0.1", "/.well-known/jmap").as_str(), "mini@a.test", "dummy-password")
        .await
        .unwrap()
}

fn calls(stub: &support::Stub) -> Vec<Value> {
    stub.seen()
        .into_iter()
        .filter(|request| request.path == "/api")
        .skip(1)
        .map(|request| serde_json::from_slice(&request.body).unwrap())
        .collect()
}

#[tokio::test]
async fn entries_come_back_bounded_and_the_capability_goes_along() {
    let stub = http_stub(|request| answer(request, true)).await;
    let client = client(&stub).await;
    assert!(client.session.prm && client.session.prm_calendars);
    let list = jmap_prm::entries(&client, "k42").await.unwrap();
    let ids: Vec<&str> = list.iter().map(|entry| entry["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["y1", "y3", "y5", "y6"], "the unknown kind is skipped");
    assert_eq!(list[0]["text"].as_str().unwrap().chars().count(), 10_000);
    assert_eq!(list[1]["relatedContactId"], "k17");
    assert_eq!(list[3]["url"], Value::Null, "only web addresses");
    let sent = calls(&stub);
    assert!(sent[0]["using"].as_array().unwrap().contains(&json!(PRM)));
    assert_eq!(sent[0]["methodCalls"][0][1]["filter"], json!({ "contactId": "k42" }));
}

#[tokio::test]
async fn writes_leave_server_fields_out_and_say_what_was_refused() {
    let stub = http_stub(|request| answer(request, true)).await;
    let client = client(&stub).await;
    let mut note = serde_json::Map::new();
    note.insert("kind".into(), json!("note"));
    note.insert("contactIds".into(), json!(["k42"]));
    note.insert("pairId".into(), json!("y1"));
    note.insert("createdAt".into(), json!("2026-01-01T00:00:00Z"));
    assert_eq!(jmap_prm::create_entry(&client, note).await.unwrap(), "y9");
    let created = &calls(&stub)[0]["methodCalls"][0][1]["create"]["new"];
    assert_eq!(created, &json!({ "kind": "note", "contactIds": ["k42"] }));

    let mut debt = serde_json::Map::new();
    debt.insert("kind".into(), json!("debt"));
    let error = jmap_prm::create_entry(&client, debt).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "amount");
    let error = jmap_prm::destroy_entry(&client, "y404").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn the_history_skips_junk_and_trash() {
    let stub = http_stub(|request| answer(request, true)).await;
    let client = client(&stub).await;
    let (mails, more) = jmap_prm::contact_mails(&client, "k42", 0).await.unwrap();
    assert_eq!(mails.len(), 1, "a mail without a date is left out");
    assert_eq!(mails[0].subject.as_deref(), Some("Hallo"));
    assert!(more);
    let query = &calls(&stub)[1]["methodCalls"][0][1];
    assert_eq!(
        query["filter"],
        json!({ "operator": "AND", "conditions": [{ "uwuContact": "k42" }, { "inMailboxOtherThan": ["m6", "m7"] }] })
    );
    assert_eq!(query["collapseThreads"], false);
}

#[tokio::test]
async fn the_vcard_is_only_fetched_by_its_own_blob() {
    let stub = http_stub(|request| answer(request, true)).await;
    let client = client(&stub).await;
    assert!(jmap_prm::vcard_download(&client, "Gsecret", "Lena.vcf").await.is_err());
    assert!(stub.seen().iter().all(|request| !request.path.starts_with("/download/")));
    let file = jmap_prm::vcard_download(&client, "Vk42", "Lena.vcf").await.unwrap();
    assert!(file.starts_with(b"BEGIN:VCARD"));
}

#[tokio::test]
async fn without_the_capability_nothing_is_asked() {
    let stub = http_stub(|request| answer(request, false)).await;
    let client = client(&stub).await;
    assert!(!client.session.prm);
    let error = jmap_prm::entries(&client, "k42").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotSupported);
    assert!(calls(&stub).is_empty());
}
