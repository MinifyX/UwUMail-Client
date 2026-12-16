//! The Dokumente view's own UwUDocs login (`uwudocs_ops`): against a fake UwUMail server that
//! names a fake UwUDocs (sealed API, `uwudocs_crypto::transport`). The session is kept for that
//! address and key only, an ended session is forgotten, and sources point at local mail. Runs
//! everywhere.

use crate::support;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use support::{Request, Response, Stub, http_stub};
use uwudocs_core::wire::{RequestHead, ResponseHead, frame, unframe};
use uwudocs_crypto::transport::ServerKey;
use uwumail_core::jmap::{CORE, MAIL, UWUDOCS};
use uwumail_core::model::*;
use uwumail_core::secrets::{MemorySecrets, SecretStore};
use uwumail_core::{Engine, EngineOptions};

const TOKEN: &str = "session-1";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// UwUDocs with one document from mail e1, whose title is no string. `ended` ends every session.
fn docs_answer(key: &ServerKey, ended: &AtomicBool, request: &Request) -> Response {
    if request.path == "/api/server-key" {
        return Response::json(&json!({ "public_key": hex(&key.public_bytes()) }));
    }
    let (plain, reply_key, _) = key.open_request(&request.body).expect("sealed to this key");
    let (head, _) = unframe(&plain).expect("framed");
    let head: RequestHead = serde_json::from_slice(head).unwrap();
    let bearer = head.headers.get("authorization").map(String::as_str) == Some(&format!("Bearer {TOKEN}"));
    let (status, body) = match (head.method.as_str(), head.path.as_str()) {
        ("POST", "/api/login") => {
            ended.store(false, Ordering::SeqCst);
            (200, json!({ "token": TOKEN }).to_string().into_bytes())
        }
        _ if !bearer || ended.load(Ordering::SeqCst) => (401, b"{}".to_vec()),
        ("GET", "/api/documents") => (
            200,
            json!({ "documents": [{ "id": "d1", "filename": "Rechnung.pdf", "content_type": "application/pdf",
                "created_at": 1_765_000_000, "status": "done", "source": "uwumail:e1/pab_1",
                "fields": { "title": 5, "sender": "Pixel Parts Shop", "total_cents": 1249 } }] })
            .to_string()
            .into_bytes(),
        ),
        ("GET", "/api/areas") => (200, br#"{"areas":[]}"#.to_vec()),
        ("GET", "/api/documents/d1") => (200, b"%PDF-1.4".to_vec()),
        _ => (404, b"{}".to_vec()),
    };
    let head = serde_json::to_vec(&ResponseHead { status, headers: HashMap::new() }).unwrap();
    Response::new(200, reply_key.seal(&frame(&head, &body)))
}

fn session() -> Value {
    json!({
        "capabilities": { CORE: { "maxObjectsInGet": 250 }, MAIL: {}, UWUDOCS: {} },
        "accounts": { "a1": { "name": "mini@a.test", "isPersonal": true,
            "accountCapabilities": { MAIL: {}, UWUDOCS: {} } } },
        "primaryAccounts": { MAIL: "a1" },
        "username": "mini@a.test",
        "apiUrl": "/api",
        "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/upload/{accountId}/",
        "state": "s1",
    })
}

/// A UwUMail server with mail e1, linked with the UwUDocs at the address it names under its key.
fn mail_answer(linked: &Mutex<(String, String)>, request: &Request) -> Response {
    let (docs, key) = linked.lock().unwrap().clone();
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&session());
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let mut responses = Vec::new();
    for call in body["methodCalls"].as_array().cloned().unwrap_or_default() {
        let (name, id) = (call[0].as_str().unwrap_or_default(), &call[2]);
        let result = match name {
            "Mailbox/get" => json!({ "accountId": "a1", "state": "m1", "notFound": [],
                "list": [{ "id": "m1", "name": "Inbox", "role": "inbox" }] }),
            "Email/query" => json!({ "accountId": "a1", "ids": ["e1"], "position": 0, "queryState": "q1" }),
            "Email/get" => json!({ "accountId": "a1", "state": "e1", "notFound": [],
                "list": [{ "id": "e1", "blobId": "Be1", "mailboxIds": { "m1": true }, "keywords": {},
                    "size": 300, "receivedAt": "2026-12-01T10:00:00Z", "subject": "Rechnung",
                    "from": [{ "name": "Shop", "email": "shop@b.test" }] }] }),
            "Email/changes" => json!({ "accountId": "a1", "oldState": "e1", "newState": "e1",
                "hasMoreChanges": false, "created": [], "updated": [], "destroyed": [] }),
            "Core/echo" => call[1].clone(),
            "Identity/get" => json!({ "accountId": "a1", "state": "i1", "list": [], "notFound": [] }),
            "UwUDocs/get" => json!({ "connected": true, "url": docs, "serverKey": key, "autoReceipts": false }),
            "UwUDocs/filed" => json!({ "list": [{ "emailId": "e1", "blobId": "pab_1" }] }),
            _ => {
                responses.push(json!(["error", { "type": "unknownMethod" }, id]));
                continue;
            }
        };
        responses.push(json!([name, result, id]));
    }
    Response::json(&json!({ "methodResponses": responses, "sessionState": "s1" }))
}

type Linked = Arc<Mutex<(String, String)>>;

async fn engine(linked: Linked) -> (Engine, Arc<MemorySecrets>, String, Stub, tempfile::TempDir) {
    let stub = http_stub(move |request| mail_answer(&linked, request)).await;
    let data = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    let engine = Engine::new(EngineOptions {
        data_dir: data.path().to_path_buf(),
        secrets: secrets.clone(),
        open_url: Arc::new(|_| {}),
        recognizer: None,
    })
    .unwrap();
    let mut events = engine.subscribe();
    let no_server = ServerSettings { host: String::new(), port: 0, security: Security::Tls };
    let account = engine
        .add_account(NewAccount {
            display_name: "Mini".into(),
            email: "mini@a.test".into(),
            auth: AuthKind::Password,
            password: Some("dummy-password".into()),
            imap: no_server.clone(),
            smtp: no_server,
            username: "mini@a.test".into(),
            color: AccountColor::Pink,
            protocol: Protocol::Jmap,
            jmap_url: Some(stub.url("127.0.0.1", "/.well-known/jmap").to_string()),
            sign_in_as: None,
            account_name: None,
            app_password_name: None,
        })
        .await
        .expect("add the account");
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match events.recv().await {
                Ok(EngineEvent::SyncFinished { account_id }) if account_id == account.id => return,
                Ok(_) => {}
                Err(error) => panic!("events ended: {error}"),
            }
        }
    })
    .await
    .expect("the first sync");
    (engine, secrets, account.id, stub, data)
}

async fn fake_docs() -> (Stub, String, Arc<AtomicBool>) {
    let key = Arc::new(ServerKey::generate());
    let key_hex = hex(&key.public_bytes());
    let ended = Arc::new(AtomicBool::new(false));
    let flag = ended.clone();
    let stub = http_stub(move |request| docs_answer(&key, &flag, request)).await;
    (stub, key_hex, ended)
}

fn sealed_calls(docs: &Stub) -> usize {
    docs.seen().iter().filter(|request| request.path == "/api/sealed").count()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_session_is_kept_for_its_uwudocs_only() {
    let (docs, key, ended) = fake_docs().await;
    let url = docs.url("127.0.0.1", "").to_string().trim_end_matches('/').to_owned();
    let linked: Linked = Arc::new(Mutex::new((url, key)));
    let (engine, secrets, account, _mail, _data) = engine(linked.clone()).await;
    let entry = format!("uwudocs:{account}");

    let library = engine.uwudocs_libraries().await.unwrap().remove(0);
    assert_eq!(library.state, "loggedOut");
    assert!(library.filed[0].email_id.is_some(), "filed mail maps to the local message");

    engine.uwudocs_login(&account, "mini", "pw").await.expect("login");
    assert!(secrets.get(&entry).is_ok(), "the session is kept");
    let library = engine.uwudocs_libraries().await.unwrap().remove(0);
    assert_eq!(library.state, "ok", "{:?}", library.error);
    let document = &library.documents[0];
    let source = document.source.as_ref().expect("from mail e1");
    assert_eq!(source.blob_id.as_deref(), Some("pab_1"));
    assert_eq!(source.email_id, library.filed[0].email_id, "the local id of e1");
    assert_ne!(source.email_id.as_deref(), Some("e1"), "a local id, not the server's");
    let fields = document.fields.as_ref().unwrap();
    assert_eq!((fields.title.as_deref(), fields.sender.as_deref()), (None, Some("Pixel Parts Shop")));
    let file = engine.uwudocs_document(&account, "d1", "Rechnung.pdf").await.expect("the file");
    assert!(file.path.exists());

    // The session ended at UwUDocs: forgotten here, with the file opened in it.
    ended.store(true, Ordering::SeqCst);
    assert_eq!(engine.uwudocs_libraries().await.unwrap()[0].state, "expired");
    assert!(secrets.get(&entry).is_err(), "an ended session is forgotten");
    assert!(!file.path.exists(), "and the decrypted file with it");
    assert_eq!(engine.uwudocs_libraries().await.unwrap()[0].state, "loggedOut");

    // The mail server names another key now: the kept session is dropped, never sent.
    engine.uwudocs_login(&account, "mini", "pw").await.expect("login again");
    linked.lock().unwrap().1 = hex(&ServerKey::generate().public_bytes());
    let before = sealed_calls(&docs);
    assert_eq!(engine.uwudocs_libraries().await.unwrap()[0].state, "loggedOut");
    assert!(engine.uwudocs_document(&account, "d1", "Rechnung.pdf").await.is_err());
    assert_eq!(sealed_calls(&docs), before, "nothing went to UwUDocs under the other key");
    assert!(secrets.get(&entry).is_err());
}
