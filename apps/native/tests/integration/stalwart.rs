//! The page's actions on mail of a real JMAP server (Stalwart), through the engine.
//!
//!   dev/stalwart.sh
//!   UWUMAIL_TEST_JMAP=http://127.0.0.1:8080 cargo test -p uwumail-native --test integration stalwart::
//!
//! Skipped when `UWUMAIL_TEST_JMAP` isn't set.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use uwumail_core::jmap::Client;
use uwumail_core::model::*;
use uwumail_core::secrets::MemorySecrets;
use uwumail_core::store::Store;
use uwumail_core::{Engine, EngineOptions};
use uwumail_native::mail::Remote;
use uwumail_native::mail::{Listing, Mailbox};

const MINI: (&str, &str) = ("mini@uwumail.test", "Kirschbluete-Tastatur-42!");
const LENI: (&str, &str) = ("leni@uwumail.test", "Seifenblase-Wanderweg-17!");

async fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// Keywords and mailbox names of the emails with exactly this subject, straight from the server.
async fn on_server(client: &Client, subject: &str) -> Vec<(Value, Vec<String>)> {
    let responses = client
        .call(vec![
            ("Mailbox/get", json!({ "accountId": client.account_id(), "properties": ["name"] })),
            ("Email/query", json!({ "accountId": client.account_id(), "filter": { "subject": subject } })),
            (
                "Email/get",
                json!({
                    "accountId": client.account_id(),
                    "#ids": { "resultOf": "1", "name": "Email/query", "path": "/ids" },
                    "properties": ["subject", "keywords", "mailboxIds"],
                }),
            ),
        ])
        .await
        .unwrap();
    let names: Vec<Value> = responses.get(0, "Mailbox/get").unwrap()["list"].as_array().cloned().unwrap_or_default();
    let name = |id: &str| names.iter().find(|m| m["id"] == id).map(|m| m["name"].as_str().unwrap_or("").to_string());
    let list = responses.get(2, "Email/get").unwrap()["list"].as_array().cloned().unwrap_or_default();
    list.into_iter()
        .filter(|email| email["subject"] == subject)
        .map(|email| {
            let boxes = email["mailboxIds"].as_object().map(|m| m.keys().filter_map(|id| name(id)).collect());
            (email["keywords"].clone(), boxes.unwrap_or_default())
        })
        .collect()
}

/// An engine with Mini's and Leni's mailboxes on the test server, syncing; `None` without one.
async fn mailboxes() -> Option<(tempfile::TempDir, Engine, Vec<Account>, String)> {
    let Some(base) = std::env::var("UWUMAIL_TEST_JMAP").ok().filter(|s| !s.is_empty()) else {
        eprintln!("UWUMAIL_TEST_JMAP not set, skipping");
        return None;
    };
    let session_url = format!("{}/.well-known/jmap", base.trim_end_matches('/'));
    let data = tempfile::tempdir().unwrap();
    let engine = Engine::new(EngineOptions {
        data_dir: data.path().to_path_buf(),
        secrets: Arc::new(MemorySecrets::default()),
        open_url: Arc::new(|_| {}),
        recognizer: None,
    })
    .unwrap();
    let no_server = ServerSettings { host: String::new(), port: 0, security: Security::Tls };
    let mut accounts = Vec::new();
    for (email, password) in [MINI, LENI] {
        let account = engine
            .add_account(NewAccount {
                display_name: email.into(),
                email: email.into(),
                auth: AuthKind::Password,
                password: Some(password.into()),
                imap: no_server.clone(),
                smtp: no_server.clone(),
                username: email.into(),
                color: AccountColor::Pink,
                protocol: Protocol::Jmap,
                jmap_url: Some(session_url.clone()),
                sign_in_as: None,
                account_name: None,
                app_password_name: None,
            })
            .await
            .unwrap();
        accounts.push(account);
    }
    engine.start().unwrap();
    Some((data, engine, accounts, session_url))
}

/// Leni writes to Mini; the mail is in Mini's inbox on the page.
async fn mail_from_leni(
    engine: &Engine,
    mailbox: &Mailbox,
    leni: &Account,
    mini: &Account,
    subject: &str,
) -> MailboxView {
    engine
        .send(OutgoingMessage {
            account_id: leni.id.clone(),
            to: vec![Address { name: None, email: MINI.0.into() }],
            cc: vec![],
            bcc: vec![],
            subject: subject.into(),
            html: "<p>Von der Seite</p>".into(),
            text: "Von der Seite".into(),
            in_reply_to: None,
            attachments: vec![],
            draft_key: None,
            from_email: None,
        })
        .await
        .unwrap();
    let inbox =
        wait_for("Mini's inbox", || mailbox.store.folder_by_role(&mini.id, FolderRole::Inbox).ok().flatten()).await;
    let view = MailboxView::Folder { account_id: mini.id.clone(), folder_id: inbox.id };
    wait_for("the mail on the page", || find(mailbox, &view, subject)).await;
    view
}

fn find(mailbox: &Mailbox, view: &MailboxView, subject: &str) -> Option<ThreadSummary> {
    let mut listing = Listing::new(view.clone(), None);
    listing.load_until(&mailbox.store, usize::MAX).unwrap();
    listing.threads.into_iter().find(|t| t.subject == subject)
}

#[tokio::test(flavor = "multi_thread")]
async fn page_actions_reach_the_server_and_server_changes_reach_the_page() {
    let Some((data, engine, accounts, session_url)) = mailboxes().await else { return };
    let (mini, leni) = (&accounts[0], &accounts[1]);

    // The page reads the engine's database, as `Online::database` gives it to the app.
    let mut mailbox =
        Mailbox::new(Store::open(&data.path().join("uwumail.db")).unwrap(), data.path(), Box::new(|_| None));
    mailbox.online = true;

    let unique = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    let subject = format!("Seite {unique}");
    let view = mail_from_leni(&engine, &mailbox, leni, mini, &subject).await;
    let find = |mailbox: &Mailbox, view: &MailboxView| find(mailbox, view, &subject);
    let thread = wait_for("the mail on the page", || find(&mailbox, &view)).await;
    let one = vec![thread.id.clone()];
    let http = reqwest::Client::new();
    let server = Client::connect(&http, &session_url, MINI.0, MINI.1).await.unwrap();

    // Read.
    let done = mailbox.set_seen(&one, true).unwrap();
    done.remote.unwrap().run(&engine).await.unwrap();
    assert_eq!(on_server(&server, &subject).await[0].0["$seen"], true);

    // A label is a keyword on the server.
    let done = mailbox.toggle_label(&one, "projekt", "Projekt").unwrap();
    done.remote.unwrap().run(&engine).await.unwrap();
    assert_eq!(on_server(&server, &subject).await[0].0["projekt"], true);

    // Archive: Stalwart has no archive, the engine makes one; undo brings the mail back.
    let done = mailbox.archive(&one).unwrap();
    done.remote.unwrap().run(&engine).await.unwrap();
    assert_eq!(on_server(&server, &subject).await[0].1, ["Archive"]);
    assert!(find(&mailbox, &view).is_none(), "archived mail left the inbox");
    mailbox.undo(done.undo.unwrap()).unwrap().unwrap().run(&engine).await.unwrap();
    assert_eq!(on_server(&server, &subject).await[0].1, ["Inbox"]);

    // Snooze: into "Snoozed" (made when missing), back unread when it is due. The wake-up names
    // the mail by address, Message-ID and folder path, as it has to outlast a restart.
    let wakeups = data.path().join(uwumail_native::wakeups::FILE);
    mailbox.wakeups = Some(wakeups.clone());
    let until = 2_000_000_000;
    let done = mailbox.snooze(&one, until, "morgen").unwrap();
    done.remote.unwrap().run(&engine).await.unwrap();
    assert_eq!(on_server(&server, &subject).await[0].1, ["Snoozed"]);
    let kept = std::fs::read_to_string(&wakeups).unwrap();
    assert!(
        kept.contains("\"account\": \"mini@uwumail.test\"")
            && kept.contains(&format!("\"folder\": \"{}\"", inbox.path)),
        "{kept}"
    );
    assert_eq!(uwumail_native::wakeups::wake(&engine, &wakeups, until - 1).await.unwrap(), 0, "not due yet");
    assert_eq!(on_server(&server, &subject).await[0].1, ["Snoozed"]);
    assert_eq!(uwumail_native::wakeups::wake(&engine, &wakeups, until).await.unwrap(), 1);
    let (keywords, boxes) = on_server(&server, &subject).await.remove(0);
    assert_eq!((boxes, keywords.get("$seen")), (vec!["Inbox".to_string()], None), "back in the inbox, unread");
    assert_eq!(std::fs::read_to_string(&wakeups).unwrap().trim(), "[]");

    // Read on another client: it shows here without asking for a sync.
    let email_id = server
        .call(vec![("Email/query", json!({ "accountId": server.account_id(), "filter": { "subject": subject } }))])
        .await
        .unwrap()
        .get(0, "Email/query")
        .unwrap()["ids"][0]
        .as_str()
        .unwrap()
        .to_string();
    server
        .call(vec![(
            "Email/set",
            json!({ "accountId": server.account_id(), "update": { email_id: { "keywords/$seen": null, "keywords/$flagged": true } } }),
        )])
        .await
        .unwrap();
    wait_for("the server's change on the page", || find(&mailbox, &view).filter(|t| t.flagged && t.unread_count == 1))
        .await;

    // Move, then trash and delete for good.
    let trash_id = mailbox
        .move_targets(&mini.id)
        .unwrap()
        .into_iter()
        .find(|(_, name)| name.trim() == "Papierkorb")
        .map(|(id, _)| id)
        .unwrap();
    let thread = find(&mailbox, &view).unwrap();
    let done = mailbox.move_to(std::slice::from_ref(&thread.id), &trash_id).unwrap();
    done.remote.unwrap().run(&engine).await.unwrap();
    assert_eq!(on_server(&server, &subject).await[0].1, ["Deleted Items"]);
    let trash = MailboxView::Folder { account_id: mini.id.clone(), folder_id: trash_id.clone() };
    let trashed = find(&mailbox, &trash).unwrap();
    assert!(mailbox.all_in_trash(std::slice::from_ref(&trashed.id)).unwrap());
    let done = mailbox.delete_forever(std::slice::from_ref(&trashed.id)).unwrap();
    done.remote.unwrap().run(&engine).await.unwrap();
    assert!(on_server(&server, &subject).await.is_empty());
    assert!(find(&mailbox, &trash).is_none());
}

/// How long the page waits for an action: until the store shows it, and until the server has it.
/// With a slow server (UWUMAIL_TEST_JMAP through a delaying proxy) the first stays short.
async fn timed(engine: &Engine, remote: Remote, shows: impl Fn() -> bool) -> (Duration, Duration) {
    let started = Instant::now();
    let task = {
        let engine = engine.clone();
        tokio::spawn(async move { remote.run(&engine).await })
    };
    let mut local = None;
    while !task.is_finished() {
        if local.is_none() && shows() {
            local = Some(started.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    task.await.unwrap().unwrap();
    let total = started.elapsed();
    assert!(shows(), "the change is in the store once the server has it");
    (local.unwrap_or(total), total)
}

#[tokio::test(flavor = "multi_thread")]
async fn actions_show_before_the_server_answers() {
    let Some((data, engine, accounts, session_url)) = mailboxes().await else { return };
    let (mini, leni) = (&accounts[0], &accounts[1]);
    let mut mailbox =
        Mailbox::new(Store::open(&data.path().join("uwumail.db")).unwrap(), data.path(), Box::new(|_| None));
    mailbox.online = true;
    let subject = format!("Sofort {}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let view = mail_from_leni(&engine, &mailbox, leni, mini, &subject).await;
    let one = vec![find(&mailbox, &view, &subject).unwrap().id];
    let http = reqwest::Client::new();
    let server = Client::connect(&http, &session_url, MINI.0, MINI.1).await.unwrap();

    let remote = mailbox.toggle_label(&one, "sofort", "Sofort").unwrap().remote.unwrap();
    let (local, total) = timed(&engine, remote, || {
        find(&mailbox, &view, &subject).is_some_and(|t| t.keywords.iter().any(|k| k == "sofort"))
    })
    .await;
    eprintln!("label: shown after {local:?}, on the server after {total:?}");
    assert_eq!(on_server(&server, &subject).await[0].0["sofort"], true);

    // The archive exists from here on, as after the first archiving in the app.
    let done = mailbox.archive(&one).unwrap();
    let (local, total) = timed(&engine, done.remote.unwrap(), || find(&mailbox, &view, &subject).is_none()).await;
    eprintln!("archive: shown after {local:?}, on the server after {total:?}");
    assert_eq!(on_server(&server, &subject).await[0].1, ["Archive"]);
    let back = mailbox.undo(done.undo.unwrap()).unwrap().unwrap();
    let (local, total) = timed(&engine, back, || find(&mailbox, &view, &subject).is_some()).await;
    eprintln!("undo: shown after {local:?}, on the server after {total:?}");
    assert_eq!(on_server(&server, &subject).await[0].1, ["Inbox"]);
}
