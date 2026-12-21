//! iPhone and iPad: one process, the engine starts with the window.
//!
//! iOS gives no app a service that keeps running, so mail arrives while
//! UwUMail is open and whenever iOS wakes it up in the background for a
//! moment to look (ios_refresh.rs). Notifications, Face ID
//! and haptics come from Tauri's own plugins. Attachments are saved into
//! UwUMail's folder in the Files app, because iOS has no "save as" of its own.

use std::path::PathBuf;
use std::sync::Arc;

use objc2::msg_send;
use objc2::runtime::AnyObject;
use serde::{Deserialize, Serialize};
use tauri::{App, AppHandle, Manager, RunEvent, Runtime, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use uwumail_core::attachments::AttachmentFile;
use uwumail_core::mailto::MailtoDraft;
use uwumail_core::model::EngineEvent;
use uwumail_core::notify;
use uwumail_core::secrets::KeyringSecrets;
use uwumail_core::{Engine, EngineOptions, Error};

/// UwUMail doesn't update itself on iOS: a new version comes from wherever the
/// app was installed from. The types stay, so the same UI code works everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Beta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub notes: Option<String>,
}

pub fn before_start() {}

pub fn plugins(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_biometric::init())
        .plugin(tauri_plugin_haptics::init())
}

pub fn start_engine(app: &mut App) -> Result<Engine, Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    // Before anything can ring: how notifications read, as last chosen.
    crate::notify_prefs::init(&data_dir);
    let opener = app.handle().clone();
    // Only ever sign-in pages; anything but a web address stays unopened.
    let open_url = Arc::new(move |url: &str| {
        if let Ok(url) = uwumail_core::links::external_url(url) {
            let _ = opener.opener().open_url(url, None::<&str>);
        }
    });
    let engine = tauri::async_runtime::block_on(async move {
        Engine::new(EngineOptions {
            data_dir,
            secrets: Arc::new(KeyringSecrets),
            open_url,
            recognizer: crate::ocr::recognizer(),
        })
    })?;
    // Signing in with Microsoft comes back through `app.uwumail://oauth` (CFBundleURLTypes in
    // Info.ios.plist): iOS pauses the app while Safari is in front, so no loopback listener would answer.
    engine.use_oauth_app_link(uwumail_core::oauth::APP_LINK);
    engine.start()?;
    // Shows up in Xcode's console when the app is run from there.
    println!("UwUMail: engine running");
    Ok(engine)
}

/// Runs inside `didFinishLaunching`, where iOS wants the background refresh registered.
pub fn after_start(app: &mut App) -> tauri::Result<()> {
    crate::ios_refresh::register(app.handle());
    crate::ios_notifications::register(app.handle());
    disable_pinch_zoom(app);
    paint_under_the_bars(app);
    Ok(())
}

/// The app doesn't zoom (index.html's viewport, styles/app.css, lib/noZoom.ts): switches off the
/// web view's own pinch as well, whatever a page says. Scrolling and the page's own touches stay.
fn disable_pinch_zoom(app: &App) {
    let Some(window) = app.get_webview_window("main") else { return };
    let done = window.with_webview(|webview| {
        let view = webview.inner().cast::<AnyObject>();
        // SAFETY: `inner` is the window's live WKWebView and this runs on the main thread; every
        // object is checked for nil before a message goes to it.
        unsafe {
            let Some(view) = view.as_ref() else { return };
            let scroll: *mut AnyObject = msg_send![view, scrollView];
            let Some(scroll) = scroll.as_ref() else { return };
            let _: () = msg_send![scroll, setBouncesZoom: false];
            let pinch: *mut AnyObject = msg_send![scroll, pinchGestureRecognizer];
            if let Some(pinch) = pinch.as_ref() {
                let _: () = msg_send![pinch, setEnabled: false];
            }
        }
    });
    if let Err(error) = done {
        tracing::warn!("could not switch off pinch zoom: {error}");
    }
}

/// The page's background reaches under the status bar and the home indicator, as before wry 0.57.
/// The page stays inside the safe area (no `viewport-fit=cover`); WebKit paints the strips above
/// and below it with the page's background only while the web view is opaque. wry 0.57 makes it
/// see-through on the system background instead, which showed as a black (or white) bar at the
/// top and the bottom.
fn paint_under_the_bars(app: &App) {
    let Some(window) = app.get_webview_window("main") else { return };
    let done = window.with_webview(|webview| {
        let view = webview.inner().cast::<AnyObject>();
        // SAFETY: `inner` is the window's live WKWebView and this runs on the main thread; it is
        // checked for nil before the message goes to it.
        unsafe {
            if let Some(view) = view.as_ref() {
                let _: () = msg_send![view, setOpaque: true];
            }
        }
    });
    if let Err(error) = done {
        tracing::warn!("could not make the web view opaque: {error}");
    }
}

/// Rings for new mail that arrived while UwUMail wasn't the app in front — also when iOS woke it
/// up in the background to look (ios_refresh.rs). Nothing rings while it is in front, so a banner
/// never lands on top of the mail itself.
pub fn on_engine_event(app: &AppHandle, engine: &Engine, event: &EngineEvent) {
    if crate::ios_refresh::in_foreground() {
        return;
    }
    if let EngineEvent::ShipmentsChanged { notices } = event {
        let prefs = crate::notify_prefs::get();
        for notice in notices {
            if let Some((title, body)) = notify::shipment_notification(&prefs, notice) {
                let _ = app.notification().builder().title(title).body(body).show();
            }
        }
        return;
    }
    // New news items: a tap opens the one item, or the list of its source or collection
    // (ios_notifications.rs).
    if let EngineEvent::NewsChanged { notices } = event {
        let prefs = crate::notify_prefs::get();
        for notice in notices {
            if crate::apple_push::covers(&notice.account_id) {
                continue; // the push brings it (apple_push.rs)
            }
            if let Some((title, body)) = notify::news_notification(&prefs, notice) {
                let mut builder = app.notification().builder().title(title).body(body);
                for (key, value) in crate::ios_notifications::news_extras(notice) {
                    builder = builder.extra(key, value);
                }
                let _ = builder.show();
            }
        }
        return;
    }
    // A Space task's reminder: a tap opens the task (ios_notifications.rs).
    if let EngineEvent::SpaceChanged { reminders, review, year_review } = event {
        let prefs = crate::notify_prefs::get();
        for reminder in reminders {
            if crate::apple_push::covers(&reminder.account_id) {
                continue; // the push brings it (apple_push.rs)
            }
            let (title, body) = notify::reminder_notification(&prefs, reminder);
            let mut builder = app.notification().builder().title(title).body(body);
            for (key, value) in crate::ios_notifications::space_extras(reminder) {
                builder = builder.extra(key, value);
            }
            let _ = builder.show();
        }
        // The evening review: a tap opens it.
        if let Some(review) = review.as_ref().filter(|review| !crate::apple_push::covers(&review.account_id))
            && let Some((title, body)) = notify::review_notification(&prefs, review)
        {
            let builder = app.notification().builder().title(title).body(body);
            let _ = builder.extra(crate::ios_notifications::SPACE_REVIEW_ACCOUNT_ID, review.account_id.clone()).show();
        }
        // December's year review offer: a tap opens the review with that year chosen.
        if let Some(review) = year_review.as_ref().filter(|review| !crate::apple_push::covers(&review.account_id))
            && let Some((title, body)) = notify::year_review_notification(&prefs, review)
        {
            let builder = app.notification().builder().title(title).body(body);
            let _ = builder
                .extra(crate::ios_notifications::SPACE_YEAR_REVIEW_ACCOUNT_ID, review.account_id.clone())
                .extra(crate::ios_notifications::SPACE_YEAR_REVIEW_YEAR, review.year.to_string())
                .show();
        }
        return;
    }
    // An AI assistant waits for a yes. No "Look" and "Reject" buttons (the notification plugin
    // registers no action types); a tap opens UwUMail, whose banner leads to the approval.
    if let EngineEvent::ApprovalsChanged { notices, .. } = event {
        let prefs = crate::notify_prefs::get();
        for notice in notices {
            if crate::apple_push::covers(&notice.account_id) {
                continue; // the push brings it (apple_push.rs)
            }
            if let Some((title, body)) = notify::approval_notification(&prefs, notice) {
                let _ = app.notification().builder().title(title).body(body).show();
            }
        }
        return;
    }
    let EngineEvent::MailReceived { account_id, message_ids } = event else { return };
    // An account whose server pushes rings through the push alone (apple_push.rs).
    if crate::apple_push::covers(account_id) {
        return;
    }
    // Muted accounts and quiet hours (Settings → Notifications) keep the mail silent; the
    // extension follows them too for what comes as a push.
    let prefs = crate::notify_prefs::get();
    if !prefs.rings_now(account_id) {
        return;
    }
    // A mail with a sign-in code gets a notification of its own. iOS can't tell a banner from the
    // lock screen here, so the body is what may show locked: only where the code is for, unless
    // Settings let the code show there. There is no "Copy code" button (the notification plugin
    // registers no action types); a tap opens the mail, whose code bar copies it.
    let mut plain = Vec::with_capacity(message_ids.len());
    for id in message_ids {
        match engine.code_notification(&prefs, id, notify::NotifyPlatform::Ios) {
            Some((code, note)) => {
                let _ = opening(app, &code.thread_id, id).title(note.title).body(note.locked_body).show();
            }
            None => plain.push(id.clone()),
        }
    }
    if plain.is_empty() {
        return;
    }
    if let Ok(messages) = engine.messages(&plain) {
        let mails: Vec<notify::NotifiedMail<'_>> = messages
            .iter()
            .map(|message| notify::NotifiedMail {
                name: message.from.name.as_deref(),
                email: &message.from.email,
                subject: &message.subject,
                snippet: &message.snippet,
            })
            .collect();
        // Written by whoever sent the mail: plain, on one line and short (see uwumail_core::notify).
        if let Some((title, body)) = {
            let (count, newest) = notify::lines(&mails);
            notify::mail_notification(&prefs, count, &newest)
        } {
            // One mail opens with a tap; several leave UwUMail at the list, as Android's summary does.
            let builder = match messages.as_slice() {
                [message] => opening(app, &message.thread_id, &message.id),
                _ => app.notification().builder(),
            };
            let _ = builder.title(title).body(body).show();
        }
    }
}

/// A notification whose tap opens the mail (ios_notifications.rs).
fn opening(app: &AppHandle, thread_id: &str, message_id: &str) -> tauri_plugin_notification::NotificationBuilder<Wry> {
    app.notification()
        .builder()
        .extra(crate::ios_notifications::THREAD_ID, thread_id)
        .extra(crate::ios_notifications::MESSAGE_ID, message_id)
}

/// The Space widget's link (apple/Extensions/Widgets).
const SPACE_CAPTURE_LINK: &str = "app.uwumail://space/capture";

/// Links UwUMail was opened with. Besides the Space widget's, only the sign-in link counts: the
/// engine hands it to the sign-in that is waiting, which checks `state` and its PKCE verifier,
/// so a link from anywhere else changes nothing. The link itself is never logged, it carries the authorization code.
pub fn on_run_event<R: Runtime>(app: &AppHandle<R>, event: RunEvent) {
    let RunEvent::Opened { urls } = event else { return };
    for url in urls {
        // The Space widget's tap: only opens the empty capture field.
        if url.as_str() == SPACE_CAPTURE_LINK {
            crate::ios_notifications::deliver(serde_json::json!({ "kind": "spaceCapture" }));
            continue;
        }
        let Some(engine) = app.try_state::<Engine>() else { return };
        let accepted = engine.finish_sign_in(url.as_str());
        println!("UwUMail: {}", if accepted { "sign-in link handed over" } else { "link ignored" });
    }
}

/// Profiles, apps and shortcuts from a mail never reach iOS, whatever the mail
/// claims the file is. Saving them to the Files app still works.
pub fn check_openable(file: &AttachmentFile) -> Result<(), Error> {
    if uwumail_core::attachments::is_ios_installable(&file.filename)
        || file.mime_type.eq_ignore_ascii_case("application/x-apple-aspen-config")
    {
        return Err(Error::invalid(
            "UwUMail doesn't open profiles or apps from mails. Save the file if you expected it and trust the sender.",
        ));
    }
    Ok(())
}

/// Handing a file to another app needs iOS' share sheet, which UwUMail doesn't
/// have yet. Pictures, PDFs and text open in UwUMail itself; the rest is saved.
pub fn open_file(_app: &AppHandle, _file: &AttachmentFile) -> Result<(), Error> {
    Err(Error::invalid(
        "UwUMail can't hand this file to another app on the iPhone yet. Save it — it lands in the Files app under UwUMail.",
    ))
}

/// An iOS dialog, answered by the person, not by the web page. Only a tap on `ok` counts as yes.
pub async fn confirm(app: &AppHandle, title: &str, text: String, ok: &str, cancel: &str) -> Result<bool, Error> {
    let dialog = app
        .dialog()
        .message(text)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(ok.into(), cancel.into()));
    let result = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show_with_result())
        .await
        .map_err(|e| Error::internal(format!("The dialog failed: {e}")))?;
    Ok(matches!(result, tauri_plugin_dialog::MessageDialogResult::Custom(label) if label == ok))
}

/// Saves into UwUMail's folder in the Files app; iOS has no save dialog that
/// picks a folder for us. An existing file is never overwritten.
pub async fn save_file(app: &AppHandle, file: &AttachmentFile) -> Result<bool, Error> {
    let folder =
        app.path().document_dir().map_err(|e| Error::internal(format!("Couldn't find the Files folder: {e}")))?;
    std::fs::create_dir_all(&folder).map_err(|e| Error::internal(format!("Couldn't open the Files folder: {e}")))?;
    let destination = free_name(&folder, &uwumail_core::attachments::safe_filename(&file.filename));
    let source = file.path.clone();
    // A big file would hold an async worker for the whole copy.
    tauri::async_runtime::spawn_blocking(move || {
        // The file is already in the cache; the page never decides which file gets copied.
        std::fs::copy(&source, &destination)
            .map_err(|e| Error::invalid(format!("Couldn't save {}: {e}", destination.display())))?;
        Ok::<_, Error>(())
    })
    .await
    .map_err(|e| Error::internal(format!("Saving failed: {e}")))??;
    Ok(true)
}

/// `bild.png`, then `bild (2).png`, so a second mail with the same name keeps both.
fn free_name(folder: &std::path::Path, filename: &str) -> PathBuf {
    let first = folder.join(filename);
    if !first.exists() {
        return first;
    }
    let (stem, suffix) = match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_string(), format!(".{ext}")),
        _ => (filename.to_string(), String::new()),
    };
    for number in 2..1000 {
        let candidate = folder.join(format!("{stem} ({number}){suffix}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// The engine keeps the setting while it runs, and on iOS it only runs with the app.
pub fn remember_offline_days(_days: Option<u32>) -> Result<(), Error> {
    Ok(())
}

/// Quick capture on phones comes with widgets and share sheets (Space phase 4).
pub fn set_capture_shortcut(_app: &AppHandle, _shortcut: Option<&str>) -> Result<(), Error> {
    Ok(())
}

/// iOS decides by itself when a resting app may look for mail (ios_refresh.rs, switched off under
/// Settings → General → Background App Refresh); nothing to switch here. The setting stays hidden.
pub fn set_run_in_background(_enabled: bool) -> Result<(), Error> {
    Ok(())
}

pub fn take_mailto(_app: &AppHandle) -> Option<MailtoDraft> {
    None
}

/// The mail whose notification was tapped (ios_notifications.rs).
pub fn take_launch_action() -> Option<serde_json::Value> {
    crate::ios_notifications::take()
}

/// The widget, the shortcuts and "Wie war …?" (ios_prm.rs).
pub fn prm_native_sync(app: &AppHandle, snapshot: Option<serde_json::Value>) -> Result<(), Error> {
    crate::ios_prm::sync(app, snapshot)
}

pub fn prm_native_take() -> Result<Vec<serde_json::Value>, Error> {
    crate::ios_prm::take()
}

/// Space's widget, shortcut and share sheet, and dictation (ios_space.rs).
pub fn space_native_take() -> Result<Vec<crate::space_inbox::NativeCapture>, Error> {
    crate::ios_space::take()
}

pub fn space_native_ack(ids: &[String]) -> Result<(), Error> {
    crate::ios_space::ack(ids)
}

pub fn space_native_sync(today: Option<serde_json::Value>) -> Result<(), Error> {
    crate::ios_space::sync(today)
}

pub async fn dictation_available(language: String) -> bool {
    crate::ios_space::dictation_available(&language)
}

pub async fn dictate(language: String) -> Result<Option<String>, Error> {
    crate::ios_space::dictate(language).await
}

pub fn dictate_stop() {
    crate::ios_space::dictate_stop();
}

/// iOS lets no app read the call log.
pub async fn prm_call_log_allowed(_request: bool) -> Result<Option<bool>, Error> {
    Ok(None)
}

pub fn prm_call_log(_since: i64) -> Result<Vec<serde_json::Value>, Error> {
    Ok(Vec::new())
}

/// Notifications only go out while UwUMail itself runs, so iOS needs no copy
/// of the language, the tone or the app lock.
pub fn set_notification_prefs(prefs: notify::NotifyPrefs) -> Result<(), Error> {
    crate::notify_prefs::set(prefs);
    Ok(())
}

pub fn set_mobile_prefs(_language: String, _tone: String, _app_lock: bool) -> Result<(), Error> {
    Ok(())
}

/// The status bar takes its color from the page behind it (`env(safe-area-inset-*)`).
pub fn set_system_bars(_dark: bool, _background: String) -> Result<(), Error> {
    Ok(())
}

pub fn mobile_action(app: &AppHandle, action: &str) -> Result<(), Error> {
    match action {
        // iOS asks once, the first time UwUMail has a mailbox to watch.
        "requestNotifications" => {
            app.notification()
                .request_permission()
                .map_err(|e| Error::internal(format!("Couldn't ask for notifications: {e}")))?;
            Ok(())
        }
        // The web view drew its first screen and reached the engine through IPC.
        "uiReady" => {
            println!("UwUMail: ui ready");
            Ok(())
        }
        "watchSettings" => Ok(()),
        _ => Err(Error::invalid("Unknown action")),
    }
}

/// UnifiedPush is Android's; nothing to show here.
pub fn push_status() -> Result<Option<serde_json::Value>, Error> {
    Ok(None)
}

pub fn set_unified_push(_enabled: bool, _distributor: Option<String>) -> Result<Option<serde_json::Value>, Error> {
    Ok(None)
}

pub fn set_update_channel(_app: &AppHandle, _channel: Channel) {}

pub fn set_update_checks(_app: &AppHandle, _enabled: bool) {}

pub fn update_status(_app: &AppHandle) -> Option<ReadyUpdate> {
    None
}

pub async fn check_for_updates(_app: &AppHandle) -> Result<Option<ReadyUpdate>, Error> {
    Ok(None)
}

pub async fn install_update(_app: &AppHandle) -> Result<(), Error> {
    Err(Error::invalid("On the iPhone a new UwUMail comes from where you installed it."))
}
