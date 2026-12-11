//! News against a JMAP server on this machine that speaks `urn:uwumail:jmap:news` like a UwUMail
//! server (UwUMail-Server docs/news.md): the page's calls stay News calls in the own account,
//! pictures come only from the server's proxy, and a pushed announcement notifies. Runs everywhere.

use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use support::{Request, Response, http_stub};
use uwumail_core::error::ErrorCode;
use uwumail_core::jmap::{CORE, MAIL, NEWS, SETTINGS};
use uwumail_core::model::*;
use uwumail_core::secrets::MemorySecrets;
use uwumail_core::{Engine, EngineOptions};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-not-really-a-picture";

#[derive(Default)]
struct Server {
    /// Every News call as it reached the server.
    news_calls: Vec<Value>,
    /// The name of every method call, News or not.
    methods: Vec<String>,
    paths: Vec<String>,
    uploads: Vec<Vec<u8>>,
}

fn session() -> Value {
    json!({
        "capabilities": { CORE: { "maxObjectsInGet": 250 }, MAIL: {}, SETTINGS: {}, NEWS: {} },
        "accounts": { "a1": { "name": "mini@a.test", "isPersonal": true,
            "accountCapabilities": { MAIL: {}, SETTINGS: {}, NEWS: { "maxSources": 500 } } } },
        "primaryAccounts": { MAIL: "a1", NEWS: "a1" },
        "username": "mini@a.test",
        "apiUrl": "/api",
        "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/upload/{accountId}/",
        "state": "s1",
    })
}

fn answer(server: &Arc<Mutex<Server>>, request: &Request) -> Response {
    let mut server = server.lock().unwrap();
    server.paths.push(request.path.clone());
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&session());
    }
    if request.path.starts_with("/jmap/image/a1") {
        return Response::new(200, PNG.to_vec());
    }
    if request.path.starts_with("/upload/a1/") {
        server.uploads.push(request.body.clone());
        return Response::json(&json!({ "accountId": "a1", "blobId": "B9", "type": "text/x-opml", "size": 1 }));
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let mut responses = Vec::new();
    for call in body["methodCalls"].as_array().cloned().unwrap_or_default() {
        let (name, arguments, id) = (call[0].as_str().unwrap_or_default(), &call[1], &call[2]);
        server.methods.push(name.to_string());
        if name.starts_with("News") {
            server.news_calls.push(call.clone());
        }
        let result = match name {
            "Core/echo" => arguments.clone(),
            "Mailbox/get" => json!({ "accountId": "a1", "state": "m1", "notFound": [],
                "list": [{ "id": "m1", "name": "Inbox", "role": "inbox" }] }),
            "Email/query" => json!({ "accountId": "a1", "ids": [], "position": 0, "queryState": "q1" }),
            "Email/get" => json!({ "accountId": "a1", "state": "e1", "notFound": [], "list": [] }),
            "Identity/get" => json!({ "accountId": "a1", "state": "i1", "list": [], "notFound": [] }),
            "UserSettings/get" => json!({ "accountId": "a1", "state": "u1", "notFound": [],
                "list": [{ "id": "singleton", "values": { "newsRetentionDays": 30 } }] }),
            "NewsItem/query" => json!({ "accountId": arguments["accountId"], "ids": ["ni1"], "queryState": "n1" }),
            "NewsOpml/import" => json!({ "accountId": "a1", "created": ["ns1", "ns2"],
                "notCreated": { "https://cats.example.com/rss.xml": { "type": "alreadyExists" } } }),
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
async fn news_calls_pictures_opml_and_announcements() {
    let server = Arc::new(Mutex::new(Server::default()));
    let handler = Arc::clone(&server);
    let stub = http_stub(move |request| answer(&handler, request)).await;
    let data = tempfile::tempdir().unwrap();
    let engine = Engine::new(EngineOptions {
        data_dir: data.path().to_path_buf(),
        secrets: Arc::new(MemorySecrets::default()),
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

    let accounts = engine.news_accounts().await.unwrap();
    assert_eq!(accounts.iter().map(|a| a.account_id.as_str()).collect::<Vec<_>>(), [id.as_str()]);

    // The page's account id never reaches the server: the own account does.
    let answers = engine
        .news_call(&id, vec![("NewsItem/query".into(), json!({ "accountId": "elsewhere", "filter": {} }))])
        .await
        .unwrap();
    assert_eq!(
        answers,
        [("NewsItem/query".to_string(), json!({ "accountId": "a1", "ids": ["ni1"], "queryState": "n1" }))]
    );
    // Other methods never leave the app. Counted by method, not by request: the new account's
    // first sync runs alongside and reaches the server too.
    let sent = |method: &str| server.lock().unwrap().methods.iter().any(|m| m == method);
    assert_eq!(
        engine.news_call(&id, vec![("Email/set".into(), json!({ "destroy": ["e1"] }))]).await.unwrap_err().code,
        ErrorCode::InvalidInput
    );
    assert!(!sent("Email/set"));
    // suggest needs the server's id of a mail stored here; an unknown one never goes out.
    assert_eq!(
        engine
            .news_call(&id, vec![("NewsSource/suggest".into(), json!({ "emailId": "nope" }))])
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert!(!sent("NewsSource/suggest"));
    // A method the server doesn't know comes back as its error answer.
    let unknown = engine.news_call(&id, vec![("NewsItem/frobnicate".into(), json!({}))]).await.unwrap();
    assert_eq!(unknown[0].0, "error");

    // Pictures only from the proxy, with the login.
    let picture = engine.news_image(&id, "/jmap/image/a1?url=https%3A%2F%2Fcats.example.com%2Fa.png").await.unwrap();
    assert!(picture.starts_with("data:image/png;base64,"));
    for elsewhere in [
        "/download/a1/B1/x",
        "/jmap/image/../download/a1/B1/x",
        "https://cats.example.com/a.png",
        "//cats.example.com/jmap/image/a1",
    ] {
        assert_eq!(engine.news_image(&id, elsewhere).await.unwrap_err().code, ErrorCode::InvalidInput, "{elsewhere}");
    }

    // OPML from the page's file picker; too big never goes out.
    use base64::Engine as _;
    let opml = base64::engine::general_purpose::STANDARD.encode(b"<opml version=\"2.0\"><body/></opml>");
    assert_eq!(engine.news_opml_import(&id, &opml).await.unwrap(), (2, 1));
    let huge = "A".repeat(3 * 1024 * 1024);
    assert!(engine.news_opml_import(&id, &huge).await.is_err());
    assert_eq!(server.lock().unwrap().uploads.len(), 1);

    assert_eq!(engine.news_retention(&id).await.unwrap(), 30);
    assert!(engine.set_news_retention(&id, 12).await.is_err());

    // An announcement of the server rings, under this device's mailbox id.
    let push = br#"{ "@type": "NewsNotification", "accountId": "a1", "sourceId": "ns1", "title": "Katzen",
        "count": 1, "itemIds": ["ni1"] }"#;
    engine.push_received(&id, push).await.unwrap();
    let notices = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(EngineEvent::NewsChanged { notices }) = events.recv().await
                && !notices.is_empty()
            {
                return notices;
            }
        }
    })
    .await
    .expect("news:changed");
    assert_eq!(notices[0].account_id, id);
    assert_eq!(notices[0].action(), json!({ "kind": "news", "accountId": id, "itemId": "ni1", "sourceId": "ns1" }));
    // Another account's announcement is nothing for this one.
    let other = br#"{ "@type": "NewsNotification", "accountId": "a7", "sourceId": "ns1", "count": 1 }"#;
    engine.push_received(&id, other).await.unwrap();
    drop(stub);
}
