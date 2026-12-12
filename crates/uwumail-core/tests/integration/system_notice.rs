//! The UwUMail icon for mail a UwUMail server wrote itself (`uwuSystemNotice`, UwUMail-Server
//! docs/webmail.md): only the account's own UwUMail server is asked and believed, never the
//! sender name "UwUMail" or postmaster@. Runs everywhere.

use crate::support;

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use support::{Request, Response, Stub, http_stub};
use uwumail_core::jmap::{CORE, MAIL, WEBMAIL};
use uwumail_core::model::*;
use uwumail_core::secrets::MemorySecrets;
use uwumail_core::{Engine, EngineOptions};

fn session(uwumail: bool) -> Value {
    let mut capabilities = json!({ CORE: { "maxObjectsInGet": 250 }, MAIL: {} });
    if uwumail {
        capabilities[WEBMAIL] = json!({});
    }
    json!({
        "capabilities": capabilities,
        "accounts": { "a1": { "name": "mini@a.test", "isPersonal": true, "accountCapabilities": { MAIL: {} } } },
        "primaryAccounts": { MAIL: "a1" },
        "username": "mini@a.test",
        "apiUrl": "/api",
        "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/upload/{accountId}/",
        "state": "s1",
    })
}

/// e1 is the server's notice, e2 only looks like one.
fn raw_message(id: &str) -> Vec<u8> {
    format!(
        "From: UwUMail <postmaster@{id}.test>\r\nTo: mini@a.test\r\nSubject: Neues App-Passwort\r\n\
         Message-ID: <{id}@a.test>\r\nX-UwUMail-System: 1\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\
         Content-Type: text/plain\r\n\r\nHallo Mini\r\n"
    )
    .into_bytes()
}

fn answer(uwumail: bool, request: &Request) -> Response {
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&session(uwumail));
    }
    if let Some(rest) = request.path.strip_prefix("/download/a1/B") {
        return Response::new(200, raw_message(rest.split('/').next().unwrap_or_default()));
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let mut responses = Vec::new();
    for call in body["methodCalls"].as_array().cloned().unwrap_or_default() {
        let (name, id) = (call[0].as_str().unwrap_or_default(), &call[2]);
        // A server that is not UwUMail may say anything; only UwUMail's word counts.
        let email = |id: &str, notice: bool| {
            json!({ "id": id, "blobId": format!("B{id}"), "mailboxIds": { "m1": true }, "keywords": {},
                "size": 300, "receivedAt": "2026-11-02T10:00:00Z", "uwuSystemNotice": notice })
        };
        let result = match name {
            "Mailbox/get" => json!({ "accountId": "a1", "state": "m1", "notFound": [],
                "list": [{ "id": "m1", "name": "Inbox", "role": "inbox" }] }),
            "Email/query" => json!({ "accountId": "a1", "ids": ["e1", "e2"], "position": 0, "queryState": "q1" }),
            "Email/get" => json!({ "accountId": "a1", "state": "e1", "notFound": [],
                "list": [email("e1", true), email("e2", false)] }),
            "Core/echo" => call[1].clone(),
            "Email/changes" => json!({ "accountId": "a1", "oldState": "e1", "newState": "e1", "hasMoreChanges": false,
                "created": [], "updated": [], "destroyed": [] }),
            "Identity/get" => json!({ "accountId": "a1", "state": "i1", "list": [], "notFound": [] }),
            _ => {
                responses.push(json!(["error", { "type": "unknownMethod" }, id]));
                continue;
            }
        };
        responses.push(json!([name, result, id]));
    }
    Response::json(&json!({ "methodResponses": responses, "sessionState": "s1" }))
}

async fn synced(uwumail: bool) -> (Engine, Stub, tempfile::TempDir) {
    let stub = http_stub(move |request| answer(uwumail, request)).await;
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
    (engine, stub, data)
}

/// Per sender: whether the list and the reader show the UwUMail icon.
async fn icons(engine: &Engine) -> Vec<(String, bool, bool)> {
    let query = ThreadQuery {
        view: MailboxView::Unified { role: UnifiedRole::Inbox },
        filter: ListFilter::All,
        search: None,
        conversations: true,
        account_ids: None,
        cursor: None,
        limit: 50,
        labels: Vec::new(),
        include_folder_ids: Vec::new(),
        show_reports: false,
    };
    let mut icons = Vec::new();
    for thread in engine.list_threads(&query).unwrap().threads {
        let sender = thread.participants[0].email.clone();
        let detail = engine.get_thread(&thread.id, true).await.unwrap();
        icons.push((sender.clone(), thread.system_senders.contains(&sender), detail.messages[0].system_notice));
    }
    icons.sort();
    icons
}

#[tokio::test(flavor = "multi_thread")]
async fn a_uwumail_server_marks_its_own_notices() {
    let (engine, _stub, _data) = synced(true).await;
    assert_eq!(
        icons(&engine).await,
        vec![("postmaster@e1.test".into(), true, true), ("postmaster@e2.test".into(), false, false)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn another_server_is_never_believed() {
    let (engine, _stub, _data) = synced(false).await;
    assert_eq!(
        icons(&engine).await,
        vec![("postmaster@e1.test".into(), false, false), ("postmaster@e2.test".into(), false, false)]
    );
}
