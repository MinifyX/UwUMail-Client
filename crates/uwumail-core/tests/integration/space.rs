//! Space against a JMAP server on this machine that speaks `urn:uwumail:jmap:space` like a UwUMail
//! server (UwUMail-Server docs/jmap-space.md): the page's calls stay Space calls in the own account,
//! and a write says `space:changed`. Runs everywhere.

use crate::support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use support::{Request, Response, http_stub};
use uwumail_core::error::ErrorCode;
use uwumail_core::jmap::{CORE, MAIL, SPACE};
use uwumail_core::jmap_space::SpaceAccount;
use uwumail_core::model::*;
use uwumail_core::secrets::MemorySecrets;
use uwumail_core::{Engine, EngineOptions};

fn session() -> Value {
    json!({
        "capabilities": { CORE: {}, MAIL: {}, SPACE: {} },
        "accounts": { "a1": { "name": "mini@a.test", "isPersonal": true,
            "accountCapabilities": { MAIL: {}, SPACE: { "maxTextChars": 100000 } } } },
        "primaryAccounts": { MAIL: "a1", SPACE: "a1" },
        "username": "mini@a.test",
        "apiUrl": "/api",
        "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/upload/{accountId}/",
        "state": "s1",
    })
}

fn answer(methods: &Mutex<Vec<String>>, request: &Request) -> Response {
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&session());
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let mut responses = Vec::new();
    for call in body["methodCalls"].as_array().cloned().unwrap_or_default() {
        let (name, arguments, id) = (call[0].as_str().unwrap_or_default(), &call[1], &call[2]);
        methods.lock().unwrap().push(name.to_string());
        let result = match name {
            "Core/echo" => arguments.clone(),
            "Mailbox/get" => json!({ "accountId": "a1", "state": "m1", "notFound": [],
                "list": [{ "id": "m1", "name": "Inbox", "role": "inbox" }] }),
            "Email/query" => json!({ "accountId": "a1", "ids": [], "position": 0, "queryState": "q1" }),
            "Email/get" | "Identity/get" => json!({ "accountId": "a1", "state": "e1", "notFound": [], "list": [] }),
            "Space/capture" => json!({ "accountId": arguments["accountId"], "id": "sn1" }),
            _ => {
                responses.push(json!(["error", { "type": "unknownMethod" }, id]));
                continue;
            }
        };
        responses.push(json!([name, result, id]));
    }
    Response::json(&json!({ "methodResponses": responses, "sessionState": "s1" }))
}

#[tokio::test(flavor = "multi_thread")]
async fn space_calls_stay_in_the_own_account() {
    let methods = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::clone(&methods);
    let down = Arc::new(AtomicBool::new(false));
    let is_down = Arc::clone(&down);
    let stub = http_stub(move |request| {
        if is_down.load(Ordering::SeqCst) {
            return Response::new(503, "down");
        }
        answer(&handler, request)
    })
    .await;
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
    let id = account.id.clone();

    let accounts = engine.space_accounts().await.unwrap();
    assert_eq!(accounts, [SpaceAccount { account_id: id.clone(), offline: false }]);

    // The page's account id never reaches the server, and a capture says space:changed.
    let answers = engine
        .space_call(&id, vec![("Space/capture".into(), json!({ "accountId": "elsewhere", "text": "Milch" }))])
        .await
        .unwrap();
    assert_eq!(answers, [("Space/capture".to_string(), json!({ "accountId": "a1", "id": "sn1" }))]);
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(events.recv().await, Ok(EngineEvent::SpaceChanged { .. })) {}
    })
    .await
    .expect("space:changed");

    // A reminder pushed by the server rings under this device's mailbox id; another account's doesn't.
    let other = br#"{ "@type": "SpaceReminder", "accountId": "a7", "spaceTaskId": "st9" }"#;
    engine.push_received(&id, other).await.unwrap();
    let push = br#"{ "@type": "SpaceReminder", "accountId": "a1", "spaceTaskId": "st4", "title": "Tee" }"#;
    engine.push_received(&id, push).await.unwrap();
    let reminders = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(EngineEvent::SpaceChanged { reminders, .. }) = events.recv().await
                && !reminders.is_empty()
            {
                return reminders;
            }
        }
    })
    .await
    .expect("a reminder");
    assert_eq!(reminders.len(), 1);
    assert_eq!((reminders[0].account_id.as_str(), reminders[0].task_id.as_str()), (id.as_str(), "st4"));

    // So does the evening review.
    let push = br#"{ "@type": "SpaceReview", "accountId": "a1", "date": "2026-12-21", "done": ["Tee"], "doneCount": 1, "left": 2 }"#;
    engine.push_received(&id, push).await.unwrap();
    let review = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(EngineEvent::SpaceChanged { review: Some(review), .. }) = events.recv().await {
                return review;
            }
        }
    })
    .await
    .expect("a review");
    assert_eq!((review.account_id.as_str(), review.left), (id.as_str(), 2));

    // And December's year review offer; another account's (sent first) emits nothing.
    let other = br#"{ "@type": "SpaceYearReview", "accountId": "a7", "year": 2025 }"#;
    engine.push_received(&id, other).await.unwrap();
    let push = br#"{ "@type": "SpaceYearReview", "accountId": "a1", "year": 2026 }"#;
    engine.push_received(&id, push).await.unwrap();
    let offer = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(EngineEvent::SpaceChanged { year_review: Some(offer), .. }) = events.recv().await {
                return offer;
            }
        }
    })
    .await
    .expect("a year review offer");
    assert_eq!((offer.account_id.as_str(), offer.year), (id.as_str(), 2026));

    // Other methods never leave the app.
    assert_eq!(
        engine.space_call(&id, vec![("Email/set".into(), json!({ "destroy": ["e1"] }))]).await.unwrap_err().code,
        ErrorCode::InvalidInput
    );
    assert!(!methods.lock().unwrap().iter().any(|m| m == "Email/set"));

    // Started while the server is down: the mailbox comes back offline (the page knows it had Space).
    down.store(true, Ordering::SeqCst);
    drop(engine);
    let engine = Engine::new(EngineOptions {
        data_dir: data.path().to_path_buf(),
        secrets,
        open_url: Arc::new(|_| {}),
        recognizer: None,
    })
    .unwrap();
    assert_eq!(engine.space_accounts().await.unwrap(), [SpaceAccount { account_id: id, offline: true }]);
    drop(stub);
}
