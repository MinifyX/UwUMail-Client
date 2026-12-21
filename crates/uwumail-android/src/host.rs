//! The mail engine as a process-wide service.
//!
//! On Android the window can go away while UwUMail keeps running for new mail
//! in a foreground service. The engine therefore starts with the process (from
//! `UwuApplication.onCreate`) instead of with the Tauri window, and the window
//! borrows it while it's open.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use uwumail_core::jmap_push::Endpoint;
use uwumail_core::model::{EngineEvent, FlagChange, Message};
use uwumail_core::notify;
use uwumail_core::{Engine, EngineOptions, Error, Result};

use crate::{bridge, launch, secrets::KeystoreSecrets};

/// Android gives a broadcast about ten seconds.
const NOTIFICATION_ACTION_TIMEOUT: Duration = Duration::from_secs(8);
/// A push message keeps UwUMail awake this long at most for its sync.
const PUSH_MESSAGE_TIMEOUT: Duration = Duration::from_secs(25);
/// Asking every JMAP server whether it takes push subscriptions.
const PUSH_TARGETS_TIMEOUT: Duration = Duration::from_secs(30);
/// Making, renewing or ending one push subscription.
const PUSH_SUBSCRIPTION_TIMEOUT: Duration = Duration::from_secs(30);
/// Renewing every subscription from the background job; Android gives a job about ten minutes.
const PUSH_MAINTAIN_TIMEOUT: Duration = Duration::from_secs(120);

/// Where the provider sends the browser after signing in. Registered in the OAuth apps too (docs/oauth.md).
const OAUTH_REDIRECT: &str = uwumail_core::oauth::APP_LINK;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static ENGINE: OnceLock<Engine> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();
/// The notification settings of the window, for the texts of sign-in code notifications. Until
/// a window passed them (process started by push), the defaults apply: English texts and no
/// code on the lock screen.
static NOTIFY_PREFS: Mutex<Option<notify::NotifyPrefs>> = Mutex::new(None);

/// Keeps the window's notification settings for mail that comes while no window is open.
pub fn set_notify_prefs(prefs: notify::NotifyPrefs) {
    *NOTIFY_PREFS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(prefs);
}

fn notify_prefs() -> notify::NotifyPrefs {
    NOTIFY_PREFS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone().unwrap_or_default()
}

/// The Tokio runtime shared with Tauri (see `tauri::async_runtime::set`).
pub fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("uwumail")
            .build()
            .expect("the Tokio runtime starts")
    })
}

/// The running engine. Blocks until the process has started it, which happens
/// before any window exists.
pub fn engine() -> Engine {
    ENGINE.wait().clone()
}

/// The engine for the window. Normally the process started it already; if
/// that failed, the window starts it so the app still opens (without the
/// Android bridge, passwords then can't be saved and the log says why).
pub fn engine_for_window(data_dir: PathBuf, cache_dir: PathBuf) -> Result<Engine> {
    for _ in 0..100 {
        if let Some(engine) = ENGINE.get() {
            return Ok(engine.clone());
        }
        if crate::native::start_error().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    crate::native::log("the process didn't start the engine, the window starts it");
    start_engine(data_dir, cache_dir)?;
    Ok(engine())
}

/// The app's cache folder (shared files, updates, files opened in other apps).
pub fn cache_dir() -> &'static PathBuf {
    CACHE_DIR.wait()
}

pub(crate) fn start_engine(data_dir: PathBuf, cache_dir: PathBuf) -> Result<()> {
    if ENGINE.get().is_some() {
        return Ok(());
    }
    let _ = CACHE_DIR.set(cache_dir);
    // Only ever sign-in pages; anything but a web address stays unopened (Files.openUrl checks too).
    let open_url = Arc::new(|url: &str| {
        let Ok(url) = uwumail_core::links::external_url(url) else {
            tracing::warn!("Refused to open an address that isn't a web address");
            return;
        };
        if let Err(error) = bridge::call("openUrl", &json!({ "url": url })) {
            tracing::warn!("{error}");
        }
    });
    let _entered = runtime().enter();
    let engine = Engine::new(EngineOptions {
        data_dir,
        secrets: Arc::new(KeystoreSecrets),
        open_url,
        recognizer: Some(Arc::new(crate::ocr::MlKit)),
    })?;
    // Signing in with Microsoft comes back through this link (see AndroidManifest.xml): the app may
    // be paused while the browser is in front. Google only takes the loopback (oauth::takes_app_link).
    engine.use_oauth_app_link(OAUTH_REDIRECT);
    // Phones keep the last 90 days complete unless Settings say otherwise.
    let days =
        bridge::call("offlineDays", &json!({})).ok().flatten().and_then(|days| days.parse::<u32>().ok()).unwrap_or(90);
    engine.set_offline_days((days > 0).then_some(days))?;
    engine.start()?;

    let mut events = engine.subscribe();
    let notifier = engine.clone();
    runtime().spawn(async move {
        loop {
            match events.recv().await {
                Ok(EngineEvent::MailReceived { account_id, message_ids }) => {
                    if let Err(error) = notify(&notifier, &account_id, &message_ids) {
                        tracing::warn!("Couldn't show the notification: {error}");
                    }
                }
                // Parcel news from the server or found in new mail; Kotlin shows it unless UwUMail is on screen.
                Ok(EngineEvent::ShipmentsChanged { notices }) => {
                    let prefs = notify_prefs();
                    for notice in &notices {
                        let Some((title, body)) = notify::shipment_notification(&prefs, notice) else { continue };
                        let args = json!({
                            "accountId": notice.account_id,
                            "shipmentId": notice.shipment_id,
                            "status": notice.status,
                            "title": title,
                            "body": body,
                        });
                        if let Err(error) = bridge::call("notifyShipment", &args) {
                            tracing::warn!("Couldn't show the parcel notification: {error}");
                        }
                    }
                }
                // New news items: Kotlin shows them unless UwUMail is on screen; a tap opens the
                // one item, or the list of its source or collection.
                Ok(EngineEvent::NewsChanged { notices }) => {
                    let prefs = notify_prefs();
                    for notice in &notices {
                        let Some((title, body)) = notify::news_notification(&prefs, notice) else { continue };
                        let action = notice.action();
                        let args = json!({
                            "accountId": notice.account_id,
                            "itemId": action.get("itemId"),
                            "sourceId": notice.source_id,
                            "collectionId": notice.collection_id,
                            "title": title,
                            "body": body,
                        });
                        if let Err(error) = bridge::call("notifyNews", &args) {
                            tracing::warn!("Couldn't show the news notification: {error}");
                        }
                    }
                }
                // A Space task's reminder: Kotlin shows it unless UwUMail is on screen (where the
                // page shows it); a tap opens the task.
                Ok(EngineEvent::SpaceChanged { reminders, review, year_review }) => {
                    let prefs = notify_prefs();
                    for reminder in &reminders {
                        let (title, body) = notify::reminder_notification(&prefs, reminder);
                        let args = json!({
                            "accountId": reminder.account_id,
                            "taskId": reminder.task_id,
                            "title": title,
                            "body": body,
                        });
                        if let Err(error) = bridge::call("notifySpaceReminder", &args) {
                            tracing::warn!("Couldn't show the reminder: {error}");
                        }
                    }
                    // The evening review, on the reminders' channel; a tap opens it (no `taskId`).
                    if let Some(review) = &review
                        && let Some((title, body)) = notify::review_notification(&prefs, review)
                    {
                        let args = json!({ "accountId": review.account_id, "title": title, "body": body });
                        if let Err(error) = bridge::call("notifySpaceReminder", &args) {
                            tracing::warn!("Couldn't show the evening review: {error}");
                        }
                    }
                    // December's year review offer, the same way; a tap opens it with the year chosen.
                    if let Some(review) = &year_review
                        && let Some((title, body)) = notify::year_review_notification(&prefs, review)
                    {
                        let args = json!({ "accountId": review.account_id, "year": review.year, "title": title, "body": body });
                        if let Err(error) = bridge::call("notifySpaceReminder", &args) {
                            tracing::warn!("Couldn't show the year review offer: {error}");
                        }
                    }
                }
                // An AI assistant waits for a yes: Kotlin shows it with "Look" and "Reject" unless
                // UwUMail is on screen (where the banner shows it).
                Ok(EngineEvent::ApprovalsChanged { notices, .. }) => {
                    let prefs = notify_prefs();
                    for notice in &notices {
                        let Some((title, body)) = notify::approval_notification(&prefs, notice) else { continue };
                        let args = json!({
                            "accountId": notice.account_id,
                            "approvalId": notice.approval_id,
                            "title": title,
                            "body": body,
                            "hidden": prefs.approval_hidden,
                            "look": prefs.approval_look,
                            "reject": prefs.approval_reject,
                        });
                        if let Err(error) = bridge::call("notifyApproval", &args) {
                            tracing::warn!("Couldn't show the approval notification: {error}");
                        }
                    }
                }
                // Kotlin registers with the push service again, or decides whether the mail
                // service still has to stay connected. It only queues that and returns.
                Ok(EngineEvent::PushChanged { reregister }) => {
                    if let Err(error) = bridge::call("pushChanged", &json!({ "reregister": reregister })) {
                        tracing::warn!("Couldn't pass on the push change: {error}");
                    }
                }
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
    });
    let _ = ENGINE.set(engine);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NotifiedMessage<'a> {
    id: &'a str,
    thread_id: &'a str,
    /// Written by whoever sent the mail: plain, on one line and short (see uwumail_core::notify).
    from: String,
    subject: String,
    snippet: String,
    /// A sign-in code the server found in it: Kotlin shows it instead of sender and subject.
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<NotifiedCode>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NotifiedCode {
    title: String,
    body: String,
    /// What the lock screen shows: only where the code is for, unless the settings allow more.
    locked_body: String,
    /// What "Copy code" puts on the clipboard; none for a sign-in link.
    copy: Option<String>,
    copy_label: String,
    /// "Code on lock screen": without it Kotlin keeps the code out of the notification while the
    /// phone is locked, whatever the system shows there.
    on_lock_screen: bool,
    /// When the code expires (Unix seconds): the notification goes away then.
    expires_at: Option<i64>,
}

/// Hands new mail to Kotlin, which shows it unless UwUMail is on screen.
fn notify(engine: &Engine, account_id: &str, message_ids: &[String]) -> Result<()> {
    let messages: Vec<Message> =
        engine.messages(message_ids)?.into_iter().filter(|message| !message.flags.seen).collect();
    if messages.is_empty() {
        return Ok(());
    }
    let account = engine.list_accounts()?.into_iter().find(|account| account.id == account_id);
    let prefs = notify_prefs();
    let notified: Vec<NotifiedMessage> = messages
        .iter()
        .map(|message| NotifiedMessage {
            id: &message.id,
            thread_id: &message.thread_id,
            from: notify::notification_sender(message.from.name.as_deref(), &message.from.email),
            subject: notify::notification_text(&message.subject, notify::MAX_LINE),
            snippet: notify::notification_text(&message.snippet, notify::MAX_LINE),
            code: engine.code_notification(&prefs, &message.id, notify::NotifyPlatform::Android).map(|(code, note)| {
                NotifiedCode {
                    title: note.title,
                    body: note.body,
                    locked_body: note.locked_body,
                    copy: note.copy,
                    copy_label: prefs.copy_code.clone(),
                    on_lock_screen: prefs.code_on_lock_screen,
                    expires_at: code.for_notification().expires_at,
                }
            }),
        })
        .collect();
    bridge::call(
        "notifyMail",
        &json!({
            "accountId": account_id,
            "accountEmail": account.as_ref().map(|account| account.email.as_str()),
            "messages": notified,
        }),
    )?;
    Ok(())
}

/// The running engine for calls that must not wait for it (see [`engine`]).
fn running() -> Result<Engine> {
    ENGINE.get().cloned().ok_or_else(|| Error::internal("The mail engine isn't running."))
}

/// Runs push work on a Java thread and waits for it, at most `limit`.
fn push_work<T>(limit: Duration, work: impl Future<Output = Result<T>>) -> Result<T> {
    runtime()
        .block_on(tokio::time::timeout(limit, work))
        .map_err(|_| Error::connection("The mail server took too long."))?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushEndpoint {
    account_id: String,
    install_id: String,
    #[serde(flatten)]
    endpoint: Endpoint,
}

/// Calls from Kotlin (`UwuNative.call`).
pub(crate) fn handle(method: &str, payload: &str) -> Result<Option<String>> {
    let payload: serde_json::Value = if payload.is_empty() { json!({}) } else { serde_json::from_str(payload)? };
    match method {
        // "Mark as read" / "Archive" on a notification.
        // Runs on a Java thread that keeps the broadcast alive until the server knows.
        "notificationAction" => {
            let ids: Vec<String> = serde_json::from_value(payload["messageIds"].clone())?;
            let engine = engine();
            let work = async {
                match payload["action"].as_str() {
                    Some("read") => engine.set_flags(&ids, FlagChange { seen: Some(true), flagged: None }).await,
                    Some("archive") => engine.archive(&ids).await.map(|_| ()),
                    other => Err(Error::invalid(format!("Unknown notification action {other:?}"))),
                }
            };
            match runtime().block_on(tokio::time::timeout(NOTIFICATION_ACTION_TIMEOUT, work)) {
                Ok(result) => result?,
                Err(_) => tracing::warn!("The server took too long for a notification action"),
            }
            Ok(None)
        }
        // "Reject" on an approval notification: declines it without opening UwUMail. Runs on a
        // Java thread that keeps the broadcast alive until the server knows.
        "approvalAction" => {
            let account_id = payload["accountId"].as_str().unwrap_or_default();
            let approval_id = payload["approvalId"].as_str().unwrap_or_default();
            if payload["action"].as_str() != Some("reject") {
                return Err(Error::invalid("Unknown approval action"));
            }
            uwumail_core::jmap_mcp::check_id(approval_id)?;
            let engine = engine();
            match runtime().block_on(tokio::time::timeout(
                NOTIFICATION_ACTION_TIMEOUT,
                engine.mcp_decide(account_id, approval_id, false),
            )) {
                Ok(result) => {
                    result?;
                }
                Err(_) => tracing::warn!("The server took too long to decline an approval"),
            }
            Ok(None)
        }
        // A share, a mailto: link or a tapped notification.
        "launch" => {
            launch::deliver(payload)?;
            Ok(None)
        }
        // The browser came back from signing in. Only the waiting sign-in can use the link: it
        // checks `state` and needs its PKCE verifier, so a link from anywhere else changes nothing.
        "oauthRedirect" => {
            let url = payload["url"].as_str().unwrap_or_default();
            let accepted = ENGINE.get().is_some_and(|engine| engine.finish_sign_in(url));
            // Never the link itself: it carries the authorization code.
            crate::native::log(if accepted { "sign-in link handed over" } else { "sign-in link ignored" });
            Ok(Some(accepted.to_string()))
        }
        // How far the start got, for the log.
        "status" => Ok(Some(
            json!({
                "started": crate::native::started(),
                "engine": ENGINE.get().is_some(),
                "error": crate::native::start_error(),
            })
            .to_string(),
        )),
        // UnifiedPush: the JMAP accounts whose servers take push subscriptions, with their keys.
        // Called on a Java thread; asks the servers.
        "pushTargets" => {
            let engine = running()?;
            let (targets, unreachable) = push_work(PUSH_TARGETS_TIMEOUT, engine.push_targets())?;
            Ok(Some(json!({ "targets": targets, "unreachable": unreachable }).to_string()))
        }
        // The push service gave an account an endpoint: subscribe the server to it.
        "pushEndpoint" => {
            let request: PushEndpoint = serde_json::from_value(payload)?;
            let engine = running()?;
            push_work(
                PUSH_SUBSCRIPTION_TIMEOUT,
                engine.push_subscribe(&request.account_id, &request.install_id, request.endpoint),
            )?;
            Ok(None)
        }
        // A decrypted push message. Returns once its sync is done, so Kotlin keeps UwUMail awake meanwhile.
        "pushMessage" => {
            let account_id = payload["accountId"].as_str().unwrap_or_default();
            let body = payload["body"].as_str().unwrap_or_default();
            let engine = running()?;
            push_work(PUSH_MESSAGE_TIMEOUT, engine.push_received(account_id, body.as_bytes()))?;
            Ok(None)
        }
        // The account left the push service, or UnifiedPush was switched off.
        "pushUnsubscribe" => {
            let account_id = payload["accountId"].as_str().unwrap_or_default();
            let engine = running()?;
            push_work(PUSH_SUBSCRIPTION_TIMEOUT, engine.push_unsubscribe(account_id))?;
            Ok(None)
        }
        // Now and then from a background job: renews the subscriptions before they end.
        "pushMaintain" => {
            let engine = running()?;
            push_work(PUSH_MAINTAIN_TIMEOUT, engine.push_maintain())?;
            Ok(None)
        }
        // How many accounts get new mail through the push service. Only reads the store.
        "pushOverview" => {
            let overview = running()?.push_overview()?;
            Ok(Some(json!({ "overview": overview, "coversAll": overview.covers_all() }).to_string()))
        }
        // The phone got (back) online: reconnect right away instead of waiting.
        "networkAvailable" => {
            if let Some(engine) = ENGINE.get() {
                engine.sync_now(None);
            }
            Ok(None)
        }
        other => Err(Error::invalid(format!("Unknown call {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejecting_an_approval_needs_an_id_that_can_be_one() {
        // Refused before the engine is asked (none runs in this test).
        for bad in ["", "q/1", "q 1"] {
            let payload = json!({ "action": "reject", "accountId": "acc", "approvalId": bad }).to_string();
            let error = handle("approvalAction", &payload).unwrap_err();
            assert_eq!(error.code, uwumail_core::ErrorCode::InvalidInput, "{bad:?}");
        }
    }
}
