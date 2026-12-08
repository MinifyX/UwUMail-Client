//! Approvals of AI assistants, AI drafts and "Not for AI" against a JMAP server on this machine
//! that speaks `urn:uwumail:jmap:mcp` like a UwUMail server (UwUMail-Server docs/jmap-mcp.md), and
//! one that doesn't. Runs everywhere.

use crate::support;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use support::{Request, Response, Stub, http_stub};
use tokio::sync::broadcast;
use uwumail_core::jmap::{CORE, MAIL, MCP};
use uwumail_core::model::*;
use uwumail_core::secrets::MemorySecrets;
use uwumail_core::{Engine, EngineOptions};

#[derive(Default)]
struct Server {
    mcp: bool,
    /// Per approval id, its status.
    approvals: HashMap<String, String>,
    usings: Vec<Value>,
    methods: Vec<String>,
    /// Every `Email/set` update patch.
    patches: Vec<Value>,
}

type Shared = Arc<Mutex<Server>>;

fn session(mcp: bool) -> Value {
    let mut capabilities = json!({ CORE: { "maxObjectsInGet": 250 }, MAIL: {} });
    let mut account_capabilities = json!({ MAIL: {} });
    if mcp {
        capabilities[MCP] = json!({});
        account_capabilities[MCP] = json!({ "enabled": true, "approvalTtlSecs": 86400 });
    }
    json!({
        "capabilities": capabilities,
        "accounts": { "a1": { "name": "mini@a.test", "isPersonal": true, "accountCapabilities": account_capabilities } },
        "primaryAccounts": { MAIL: "a1" },
        "username": "mini@a.test",
        "apiUrl": "/api",
        "downloadUrl": "/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/upload/{accountId}/",
        "state": "s1",
    })
}

fn approval(id: &str, status: &str) -> Value {
    if id == "q4" {
        return json!({
            "id": id, "connectionId": "p12", "connectionName": "Claude", "kind": "vacationOff", "status": status,
            "summary": "Claude wants to switch the vacation reply off",
            "details": { "isEnabled": false, "fromDate": null, "toDate": null, "subject": "Away", "textBody": "Back soon" },
            "createdAt": "2026-12-07T10:00:04Z", "expiresAt": "2026-12-08T10:00:00Z", "decidedAt": null, "outcome": null,
        });
    }
    json!({
        "id": id, "connectionId": "p12", "connectionName": "Claude", "kind": "send", "status": status,
        "summary": format!("Claude wants to send a mail to sam@example.net: {id}"),
        "details": { "emailId": "e9", "from": { "name": "Mini", "email": "mini@a.test" }, "sendAs": "self",
            "to": [{ "name": "Sam", "email": "sam@example.net", "known": false }], "cc": [], "bcc": [],
            "subject": "Re: Invoice", "text": "Hi Sam,\nthe invoice is attached.", "attachments": [] },
        "createdAt": format!("2026-12-07T10:00:0{}Z", id.trim_start_matches('q')),
        "expiresAt": "2026-12-08T10:00:00Z", "decidedAt": null, "outcome": null,
    })
}

fn email(id: &str) -> Value {
    json!({ "id": id, "blobId": format!("B{id}"), "mailboxIds": { "m1": true },
        "keywords": { "$aiDraft": true, "$draft": true }, "size": 512,
        "receivedAt": "2026-12-07T09:00:00Z", "preview": "Hi Sam",
        "headers": [
            { "name": "From", "value": " Mini <mini@a.test>" },
            { "name": "Subject", "value": " Re: Invoice" },
            { "name": "Message-ID", "value": format!(" <{id}@a.test>") },
        ] })
}

fn answer(server: &Shared, request: &Request) -> Response {
    let mut server = server.lock().unwrap();
    if request.path.starts_with("/.well-known/jmap") {
        return Response::json(&session(server.mcp));
    }
    if request.path.starts_with("/download/a1/B") {
        let raw = "From: Mini <mini@a.test>\r\nTo: sam@example.net\r\nSubject: Re: Invoice\r\n\
                   Message-ID: <e1@a.test>\r\nDate: Mon, 7 Dec 2026 09:00:00 +0000\r\n\
                   Content-Type: text/plain\r\n\r\nHi Sam\r\n";
        return Response::new(200, raw.as_bytes().to_vec());
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    server.usings.push(body["using"].clone());
    let mcp_used = body["using"].as_array().is_some_and(|using| using.contains(&json!(MCP)));
    let calls = body["methodCalls"].as_array().cloned().unwrap_or_default();
    let mut responses = Vec::new();
    for call in &calls {
        let (name, arguments, id) = (call[0].as_str().unwrap_or_default(), &call[1], &call[2]);
        server.methods.push(name.to_string());
        let wants_author = arguments["properties"].as_array().is_some_and(|p| p.contains(&json!("uwuAiDraft")));
        let result = match name {
            "Core/echo" => arguments.clone(),
            "Mailbox/get" => json!({ "accountId": "a1", "state": "m1", "notFound": [],
                "list": [{ "id": "m1", "name": "Inbox", "role": "inbox" }] }),
            "Email/query" => json!({ "accountId": "a1", "ids": ["e1"], "position": 0, "queryState": "q1" }),
            "Email/get" if wants_author && mcp_used => json!({ "accountId": "a1", "state": "e1", "notFound": [],
                "list": [{ "id": "e1", "uwuAiDraft": { "connectionName": "Claude" } }] }),
            "Email/get" => json!({ "accountId": "a1", "state": "e1", "notFound": [], "list": [email("e1")] }),
            "Email/changes" => json!({ "accountId": "a1", "oldState": "e1", "newState": "e1", "hasMoreChanges": false,
                "created": [], "updated": [], "destroyed": [] }),
            "Email/set" => {
                let updates = arguments["update"].as_object().cloned().unwrap_or_default();
                server.patches.extend(updates.values().cloned());
                json!({ "accountId": "a1", "newState": "e2",
                    "updated": updates.keys().map(|key| (key.clone(), Value::Null)).collect::<serde_json::Map<_, _>>() })
            }
            "Identity/get" => json!({ "accountId": "a1", "state": "i1", "list": [], "notFound": [] }),
            "McpApproval/get" if mcp_used => {
                let wanted: Option<Vec<String>> = serde_json::from_value(arguments["ids"].clone()).unwrap_or(None);
                let mut ids: Vec<String> = server.approvals.keys().cloned().collect();
                ids.sort();
                let list: Vec<Value> = ids
                    .iter()
                    .filter(|id| wanted.as_ref().is_none_or(|wanted| wanted.contains(id)))
                    .map(|id| approval(id, &server.approvals[id]))
                    .collect();
                json!({ "accountId": "a1", "state": "a1", "list": list, "notFound": [] })
            }
            "McpApproval/set" if mcp_used => {
                let mut updated = serde_json::Map::new();
                let mut not_updated = serde_json::Map::new();
                for (approval_id, patch) in arguments["update"].as_object().cloned().unwrap_or_default() {
                    match server.approvals.get(&approval_id).map(String::as_str) {
                        Some("pending") => {
                            // q2's draft changed since it was asked for: nothing happens.
                            let status = if approval_id == "q2" && patch["status"] == "approved" {
                                "changed".to_string()
                            } else {
                                patch["status"].as_str().unwrap_or_default().to_string()
                            };
                            server.approvals.insert(approval_id.clone(), status.clone());
                            updated.insert(approval_id, json!({ "status": status }));
                        }
                        _ => {
                            not_updated
                                .insert(approval_id, json!({ "type": "invalidPatch", "description": "not pending" }));
                        }
                    }
                }
                json!({ "accountId": "a1", "newState": "a2", "updated": updated, "notUpdated": not_updated })
            }
            _ => {
                responses.push(json!(["error", { "type": "unknownMethod" }, id]));
                continue;
            }
        };
        responses.push(json!([name, result, id]));
    }
    Response::json(&json!({ "methodResponses": responses, "sessionState": "s1" }))
}

struct Setup {
    engine: Engine,
    account_id: String,
    server: Shared,
    events: broadcast::Receiver<EngineEvent>,
    _stub: Stub,
    _data: tempfile::TempDir,
}

impl Setup {
    fn count(&self, method: &str) -> usize {
        self.server.lock().unwrap().methods.iter().filter(|m| *m == method).count()
    }

    /// The next `approvals:changed`, with its notices.
    async fn approvals_changed(&mut self) -> Vec<uwumail_core::jmap_mcp::ApprovalNotice> {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match self.events.recv().await {
                    Ok(EngineEvent::ApprovalsChanged { notices, .. }) => return notices,
                    Ok(_) => {}
                    Err(error) => panic!("events ended: {error}"),
                }
            }
        })
        .await
        .expect("approvals:changed")
    }
}

async fn setup(mcp: bool, approvals: &[(&str, &str)]) -> Setup {
    let server: Shared = Arc::new(Mutex::new(Server {
        mcp,
        approvals: approvals.iter().map(|(id, status)| (id.to_string(), status.to_string())).collect(),
        ..Server::default()
    }));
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
    Setup { engine, account_id: account.id, server, events, _stub: stub, _data: data }
}

#[tokio::test(flavor = "multi_thread")]
async fn approvals_are_listed_rung_for_once_and_decided() {
    let mut setup = setup(true, &[("q1", "pending"), ("q2", "pending")]).await;
    // The first sync looked at them once, without ringing: the list shows them.
    assert_eq!(setup.count("McpApproval/get"), 1);
    assert!(
        setup.server.lock().unwrap().usings.iter().filter_map(Value::as_array).all(|using| using.contains(&json!(MCP)))
    );
    let listed = setup.engine.mcp_approvals().await.unwrap();
    assert_eq!(listed.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["q2", "q1"]);
    assert_eq!(listed[0].account_id, setup.account_id);
    assert_eq!(listed[0].details.to[0].known, Some(false));
    assert_eq!(listed[0].details.text.as_deref(), Some("Hi Sam,\nthe invoice is attached."));

    // An assistant asks for another one: it rings once, with the server's sentence.
    setup.server.lock().unwrap().approvals.insert("q3".into(), "pending".into());
    let push = br#"{ "@type": "McpApprovalRequest", "accountId": "a1", "approvalId": "q3", "kind": "send",
        "summary": "pushed sentence" }"#;
    setup.engine.push_received(&setup.account_id, push).await.unwrap();
    let notices = setup.approvals_changed().await;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].approval_id, "q3");
    assert_eq!(notices[0].summary, "Claude wants to send a mail to sam@example.net: q3");
    setup.engine.push_received(&setup.account_id, push).await.unwrap();
    assert!(setup.approvals_changed().await.is_empty(), "never twice");
    // Switching the vacation reply off rings too, and is listed.
    setup.server.lock().unwrap().approvals.insert("q4".into(), "pending".into());
    let off = br#"{ "@type": "McpApprovalRequest", "accountId": "a1", "approvalId": "q4", "kind": "vacationOff",
        "summary": "pushed" }"#;
    setup.engine.push_received(&setup.account_id, off).await.unwrap();
    let notices = setup.approvals_changed().await;
    assert_eq!((notices.len(), notices[0].kind.as_str()), (1, "vacationOff"));
    assert_eq!(notices[0].summary, "Claude wants to switch the vacation reply off");
    // A pushed id that can't be one is asked about nowhere and doesn't ring.
    let before = setup.count("McpApproval/get");
    let odd = br#"{ "@type": "McpApprovalRequest", "accountId": "a1", "approvalId": "q/9", "kind": "send",
        "summary": "x" }"#;
    setup.engine.push_received(&setup.account_id, odd).await.unwrap();
    assert_eq!(setup.count("McpApproval/get"), before);
    // A push about another account is nothing for this one.
    let other =
        br#"{ "@type": "McpApprovalRequest", "accountId": "b9", "approvalId": "q3", "kind": "send", "summary": "x" }"#;
    let before = setup.count("McpApproval/get");
    setup.engine.push_received(&setup.account_id, other).await.unwrap();
    assert_eq!(setup.count("McpApproval/get"), before);

    // A state change makes the next sync look again; nothing new rings.
    let change = br#"{ "@type": "StateChange", "changed": { "a1": { "McpApproval": "a9" } } }"#;
    setup.engine.push_received(&setup.account_id, change).await.unwrap();
    assert_eq!(setup.count("McpApproval/get"), before + 1);

    // Yes: the server answers with what became of it.
    let decided = setup.engine.mcp_decide(&setup.account_id, "q1", true).await.unwrap();
    assert_eq!(decided.status, "approved");
    let changed = setup.engine.mcp_decide(&setup.account_id, "q2", true).await.unwrap();
    assert_eq!(changed.status, "changed", "the draft changed since: nothing was sent");
    let declined = setup.engine.mcp_decide(&setup.account_id, "q3", false).await.unwrap();
    assert_eq!(declined.status, "declined");
    // Decided already.
    let again = setup.engine.mcp_decide(&setup.account_id, "q1", false).await.unwrap_err();
    assert_eq!(again.code, uwumail_core::ErrorCode::InvalidInput);
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_drafts_name_their_assistant_and_not_for_ai_is_set_by_hand() {
    let setup = setup(true, &[]).await;
    let draft = setup.engine.inbox_messages_from("mini@a.test").unwrap().pop().expect("the draft arrived");
    let message = setup.engine.messages(std::slice::from_ref(&draft)).unwrap().pop().unwrap();
    assert!(message.keywords.contains(&"$aidraft".to_string()));
    let author = setup.engine.ai_draft(&draft).await.unwrap();
    assert_eq!(author, Some(AiDraft { connection_name: Some("Claude".into()) }));

    let keywords = HashMap::from([("$notforai".to_string(), true)]);
    setup.engine.set_keywords(std::slice::from_ref(&draft), &keywords).await.unwrap();
    assert_eq!(setup.server.lock().unwrap().patches.last(), Some(&json!({ "keywords/$notforai": true })));
    let message = setup.engine.messages(std::slice::from_ref(&draft)).unwrap().pop().unwrap();
    assert!(message.keywords.contains(&"$notforai".to_string()));
    // Other `$` keywords stay refused.
    let junk = HashMap::from([("$junk".to_string(), true)]);
    assert!(setup.engine.set_keywords(std::slice::from_ref(&draft), &junk).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_ai_assistants_has_no_approvals() {
    let setup = setup(false, &[("q1", "pending")]).await;
    assert_eq!(setup.count("McpApproval/get"), 0);
    assert!(setup.engine.mcp_approvals().await.unwrap().is_empty());
    assert!(setup.engine.mcp_decide(&setup.account_id, "q1", true).await.is_err());
    assert!(
        setup
            .server
            .lock()
            .unwrap()
            .usings
            .iter()
            .filter_map(Value::as_array)
            .all(|using| !using.contains(&json!(MCP)))
    );
    let push =
        br#"{ "@type": "McpApprovalRequest", "accountId": "a1", "approvalId": "q1", "kind": "send", "summary": "x" }"#;
    setup.engine.push_received(&setup.account_id, push).await.unwrap();
    assert_eq!(setup.count("McpApproval/get"), 0);
    // The keyword alone says an assistant wrote it; the name can't be asked here.
    let draft = setup.engine.inbox_messages_from("mini@a.test").unwrap().pop().unwrap();
    assert_eq!(setup.engine.ai_draft(&draft).await.unwrap(), Some(AiDraft { connection_name: None }));
}
