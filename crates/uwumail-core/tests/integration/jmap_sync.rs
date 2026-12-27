//! What a JMAP mail sync keeps when it breaks off, meets a mailbox made meanwhile or changes mail
//! that is gone. Runs everywhere.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use uwumail_core::jmap::{CORE, Client, MAIL};
use uwumail_core::jmap_sync::{EmailSync, set_keywords, sync_emails, sync_mailboxes};

use crate::jmap_hostile::draft_store;
use crate::support::{Request, Response, http_stub};

/// Round 0: the download of e2 fails. Round 1: it works. Round 2: e3 arrived in the new mailbox m2.
fn answer(round: usize, mailboxes_read: &AtomicUsize, request: &Request) -> Response {
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&json!({
            "capabilities": { CORE: { "maxObjectsInGet": 250 }, MAIL: {} },
            "accounts": { "a1": { "name": "mini@a.test", "isPersonal": true, "accountCapabilities": { MAIL: {} } } },
            "primaryAccounts": { MAIL: "a1" }, "username": "mini@a.test", "apiUrl": "/api", "state": "s1",
            "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}", "uploadUrl": "/upload/{accountId}/",
        }));
    }
    if let Some(rest) = request.path.strip_prefix("/download/a1/B") {
        let id = rest.split('/').next().unwrap_or_default();
        if round == 0 && id == "e2" {
            return Response::new(503, "later");
        }
        return Response::new(200, format!("From: leni@b.test\r\nMessage-ID: <{id}@b.test>\r\n\r\nHi\r\n"));
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let email = |id: &str, mailbox: &str| {
        json!({ "id": id, "blobId": format!("B{id}"), "mailboxIds": { mailbox: true }, "keywords": {}, "size": 60,
            "receivedAt": "2026-11-02T10:00:00Z" })
    };
    let responses: Vec<Value> = body["methodCalls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|call| {
            let result = match call[0].as_str().unwrap_or_default() {
                "Mailbox/get" => {
                    let mut list = vec![json!({ "id": "m1", "name": "Inbox", "role": "inbox" })];
                    if round == 2 && mailboxes_read.fetch_add(1, Ordering::SeqCst) > 0 {
                        list.push(json!({ "id": "m2", "name": "Neu", "role": null }));
                    }
                    json!({ "state": "m1", "notFound": [], "list": list })
                }
                "Email/query" => json!({ "ids": ["e1", "e2"], "position": 0, "queryState": "q1" }),
                "Email/changes" => json!({ "oldState": "e1", "newState": "e2", "hasMoreChanges": false,
                    "created": ["e3"], "updated": [], "destroyed": [] }),
                "Email/get" if round == 2 => json!({ "state": "e2", "notFound": [], "list": [email("e3", "m2")] }),
                "Email/get" => json!({ "state": "e1", "notFound": [], "list": [email("e1", "m1"), email("e2", "m1")] }),
                "Email/set" => json!({ "updated": { "e1": null }, "notUpdated": { "gone": { "type": "notFound" } } }),
                "Core/echo" => call[1].clone(),
                other => panic!("unexpected call {other}"),
            };
            json!([call[0], result, call[2]])
        })
        .collect();
    Response::json(&json!({ "methodResponses": responses, "sessionState": "s1" }))
}

#[tokio::test]
async fn a_sync_loses_no_mail_on_errors_and_new_mailboxes() {
    let round = Arc::new(AtomicUsize::new(0));
    let (at, mailboxes_read) = (Arc::clone(&round), AtomicUsize::new(0));
    let stub = http_stub(move |request| answer(at.load(Ordering::SeqCst), &mailboxes_read, request)).await;
    let http = reqwest::Client::builder().build().unwrap();
    let url = stub.url("127.0.0.1", "/.well-known/jmap");
    let client = Client::connect(&http, url.as_str(), "mini@a.test", "dummy-password").await.unwrap();
    let store = draft_store();
    let keep = HashSet::new();
    let sync = async || {
        sync_mailboxes(&client, &store, "acc", &keep).await.unwrap();
        let mut result = EmailSync::default();
        let ended = sync_emails(&client, &store, "acc", None, &keep, &mut result).await;
        (ended.is_ok(), result.new_message_ids.len(), result.had_messages)
    };

    assert_eq!(sync().await, (false, 1, false), "the mail stored before the error is reported");
    round.store(1, Ordering::SeqCst);
    assert_eq!(sync().await, (true, 1, false), "the rest of the first import isn't new mail");
    round.store(2, Ordering::SeqCst);
    assert_eq!(sync().await, (true, 1, true), "mail in a mailbox made meanwhile isn't passed over");

    let ids = ["e1".to_string(), "gone".to_string()];
    set_keywords(&client, &ids, &[("$seen", true)]).await.expect("one mail that is gone doesn't fail the others");
}
