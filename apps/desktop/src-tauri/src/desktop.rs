//! Windows, macOS and Linux: the engine starts with the window, the tray keeps
//! it running, updates come as a signed setup — except in the Mac App Store
//! build, which has no updater compiled in (`self_update`, build.rs) and gets
//! new versions from the store.

use std::sync::Arc;

use tauri::{App, AppHandle, Manager, RunEvent, Wry};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use uwumail_core::attachments::AttachmentFile;
use uwumail_core::mailto::MailtoDraft;
use uwumail_core::model::EngineEvent;
use uwumail_core::notify;
use uwumail_core::secrets::KeyringSecrets;
use uwumail_core::{Engine, EngineOptions, Error};

use crate::background;
#[cfg(self_update)]
use crate::updates;

#[cfg(self_update)]
pub use updates::{Channel, ReadyUpdate};

/// Without an updater (the App Store build) the types stay, so the same UI code works everywhere.
#[cfg(not(self_update))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Beta,
}

#[cfg(not(self_update))]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub notes: Option<String>,
}

pub fn before_start() {
    #[cfg(windows)]
    restrict_dll_search();
}

/// On Windows, DLLs loaded by name at runtime resolve from System32 only, never the install folder
/// or PATH. This is the runtime counterpart to `/DEPENDENTLOADFLAG` (build.rs), which only covers
/// statically imported DLLs, and mirrors the setup (M7). Called before anything else loads a DLL.
#[cfg(windows)]
fn restrict_dll_search() {
    // SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) from kernel32.
    unsafe extern "system" {
        fn SetDefaultDllDirectories(directory_flags: u32) -> i32;
    }
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

pub fn plugins(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    // Must come first, so a second start hands over before anything else runs.
    #[cfg(not(target_os = "macos"))]
    let builder =
        builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| background::on_second_instance(app, args)));
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(background::single_instance::init());
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(background::capture_shortcut_plugin());
    #[cfg(self_update)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
}

pub fn start_engine(app: &mut App) -> Result<Engine, Box<dyn std::error::Error>> {
    #[cfg(self_update)]
    if updates::apply_pending_on_start(app.handle()) {
        // The downloaded setup replaces this version and starts UwUMail again.
        std::process::exit(0);
    }
    let data_dir = app.path().app_data_dir()?;
    // Before anything can ring: how notifications read, as last chosen.
    crate::notify_prefs::init(&data_dir);
    let opener = app.handle().clone();
    // Only ever sign-in pages; anything but a web address stays unopened.
    let open_url = Arc::new(move |url: &str| match uwumail_core::links::external_url(url) {
        Ok(url) => {
            let _ = opener.opener().open_url(url, None::<&str>);
        }
        Err(_) => tracing::warn!("Refused to open an address that isn't a web address"),
    });
    let engine = tauri::async_runtime::block_on(async move {
        Engine::new(EngineOptions {
            data_dir,
            secrets: Arc::new(KeyringSecrets),
            open_url,
            recognizer: crate::ocr::recognizer(),
        })
    })?;
    engine.start()?;
    Ok(engine)
}

pub fn after_start(app: &mut App) -> tauri::Result<()> {
    background::setup(app)?;
    if let Some(window) = app.get_webview_window("main") {
        window.on_window_event(|event| {
            if let tauri::WindowEvent::Focused(true) = event {
                crate::mail_notifications::looked_at();
            }
        });
    }
    #[cfg(self_update)]
    updates::start(app.handle());
    // macOS ends an app on ⌘Q, from the Dock or the menu bar icon and when logging out without
    // asking the window. The guard asks the page first (`onMacQuit` in useMacShell.ts), which saves
    // the open draft and answers through `finish_quit`. Without it UwUMail still quits, as before.
    #[cfg(target_os = "macos")]
    {
        use tauri::Emitter;
        let handle = app.handle().clone();
        if let Err(error) = uwu_macos::install_quit_guard(move || handle.emit(uwu_macos::QUIT_EVENT, ()).is_ok()) {
            tracing::warn!("No quit guard: {error}");
        }
    }
    Ok(())
}

/// Rings for new mail while UwUMail is in the background.
pub fn on_engine_event(app: &AppHandle, engine: &Engine, event: &EngineEvent) {
    let focused = app.get_webview_window("main").and_then(|window| window.is_focused().ok()).unwrap_or(false);
    if focused {
        return;
    }
    // A parcel's notification has a place of its own per shipment and status.
    if let EngineEvent::ShipmentsChanged { notices } = event {
        let prefs = crate::notify_prefs::get();
        for notice in notices {
            if let Some((title, body)) = notify::shipment_notification(&prefs, notice) {
                #[cfg(target_os = "linux")]
                let body = notify::markup_escape(&body);
                let place = format!("shipment:{}:{}:{}", notice.account_id, notice.shipment_id, notice.status);
                crate::mail_notifications::show(app, &place, title, body);
            }
        }
        return;
    }
    // New news items: one notification per source or collection. A click opens UwUMail (the
    // notification plugin has no click handler on the desktop), not the item itself.
    if let EngineEvent::NewsChanged { notices } = event {
        let prefs = crate::notify_prefs::get();
        for notice in notices {
            if crate::apple_push::covers(&notice.account_id) {
                continue; // the push brings it (apple_push.rs)
            }
            if let Some((title, body)) = notify::news_notification(&prefs, notice) {
                let list = notice.source_id.as_deref().or(notice.collection_id.as_deref()).unwrap_or_default();
                let place = format!("news:{}:{list}", notice.account_id);
                crate::mail_notifications::show(app, &place, title, body);
            }
        }
        return;
    }
    // A Space task's reminder: one notification per task. A click opens UwUMail (the notification
    // plugin has no click handler on the desktop); the page opens the task when it comes to the
    // front (useSpaceReminders).
    if let EngineEvent::SpaceChanged { reminders, review, year_review } = event {
        let prefs = crate::notify_prefs::get();
        for reminder in reminders {
            if crate::apple_push::covers(&reminder.account_id) {
                continue; // the push brings it (apple_push.rs)
            }
            let (title, body) = notify::reminder_notification(&prefs, reminder);
            #[cfg(target_os = "linux")]
            let body = notify::markup_escape(&body);
            let place = format!("space:{}:{}", reminder.account_id, reminder.task_id);
            crate::mail_notifications::show(app, &place, title, body);
        }
        // The evening review: the page offers it in a toast when UwUMail comes to the front (useSpaceReminders).
        if let Some(review) = review.as_ref().filter(|review| !crate::apple_push::covers(&review.account_id))
            && let Some((title, body)) = notify::review_notification(&prefs, review)
        {
            #[cfg(target_os = "linux")]
            let body = notify::markup_escape(&body);
            crate::mail_notifications::show(app, &format!("space-review:{}", review.account_id), title, body);
        }
        // December's year review offer: the page offers it the same way.
        if let Some(review) = year_review.as_ref().filter(|review| !crate::apple_push::covers(&review.account_id))
            && let Some((title, body)) = notify::year_review_notification(&prefs, review)
        {
            #[cfg(target_os = "linux")]
            let body = notify::markup_escape(&body);
            crate::mail_notifications::show(app, &format!("space-year-review:{}", review.account_id), title, body);
        }
        return;
    }
    // An AI assistant waits for a yes: one notification per approval. The desktop systems have no
    // "Look" and "Reject" buttons here (the notification plugin has no desktop actions); a click
    // opens UwUMail, whose banner leads to the approval.
    if let EngineEvent::ApprovalsChanged { notices, .. } = event {
        let prefs = crate::notify_prefs::get();
        for notice in notices {
            if crate::apple_push::covers(&notice.account_id) {
                continue; // the push brings it (apple_push.rs)
            }
            if let Some((title, body)) = notify::approval_notification(&prefs, notice) {
                #[cfg(target_os = "linux")]
                let body = notify::markup_escape(&body);
                let place = format!("approval:{}:{}", notice.account_id, notice.approval_id);
                crate::mail_notifications::show(app, &place, title, body);
            }
        }
        return;
    }
    let EngineEvent::MailReceived { account_id, message_ids } = event else { return };
    // An account whose server pushes rings through the push alone (apple_push.rs).
    if crate::apple_push::covers(account_id) {
        return;
    }
    // Muted accounts and quiet hours (Settings → Notifications) keep the mail silent.
    let prefs = crate::notify_prefs::get();
    if !prefs.rings_now(account_id) {
        return;
    }
    // A mail with a sign-in code gets a notification of its own (in its own place, so the next
    // mail doesn't replace it). Its body is what may show on a locked screen: only where the code
    // is for, unless Settings let the code show there. The desktop systems have no "Copy code"
    // button here (the notification plugin has no desktop actions); a click opens UwUMail, whose
    // code bar copies it.
    let mut plain = Vec::with_capacity(message_ids.len());
    for id in message_ids {
        match engine.code_notification(&prefs, id, notify::NotifyPlatform::Desktop) {
            Some((_, note)) => {
                #[cfg(target_os = "linux")]
                let body = notify::markup_escape(&note.locked_body);
                #[cfg(not(target_os = "linux"))]
                let body = note.locked_body;
                crate::mail_notifications::show(app, &format!("code:{id}"), note.title, body);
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
        // One notification per account until UwUMail is looked at again (mail_notifications.rs).
        let (count, newest) = crate::mail_notifications::add(account_id, &mails);
        // Written by whoever sent the mail: plain, on one line and short (see uwumail_core::notify).
        if let Some((title, body)) = notify::mail_notification(&prefs, count, &newest) {
            // Linux notification servers may read the body as markup (security review 0.10 NT-1).
            // The title (summary) is plain text by the freedesktop spec; escaping it would show `&amp;`.
            #[cfg(target_os = "linux")]
            let body = notify::markup_escape(&body);
            crate::mail_notifications::show(app, account_id, title, body);
        }
    }
}

/// macOS hands `mailto:` links over as an "open URL" event instead of on the
/// command line, and clicking the Dock icon brings a hidden window back (⌘W only hides it).
pub fn on_run_event(app: &AppHandle, event: RunEvent) {
    #[cfg(target_os = "macos")]
    {
        match event {
            RunEvent::Opened { urls } => background::on_opened(app, urls.iter().map(|url| url.as_str())),
            RunEvent::Reopen { has_visible_windows: false, .. } => background::show_main_window(app),
            _ => {}
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, event);
    }
}

/// Every attachment may be opened on desktop; dangerous ones are confirmed first.
pub fn check_openable(_file: &AttachmentFile) -> Result<(), Error> {
    Ok(())
}

pub fn open_file(app: &AppHandle, file: &AttachmentFile) -> Result<(), Error> {
    app.opener()
        .open_path(file.path.to_string_lossy(), None::<&str>)
        .map_err(|e| Error::internal(format!("Couldn't open the attachment: {e}")))
}

/// A native warning dialog, answered by the person, not by the web page.
///
/// The safe answer (`cancel`) is the first button, so it is the one Enter picks, and only a click
/// on `ok` counts as yes: closing the dialog or Escape never does. This goes to rfd directly:
/// tauri-plugin-dialog reports a closed dialog as a click on the second custom button, which
/// would be `ok` once the safe answer comes first.
pub async fn confirm(app: &AppHandle, title: &str, text: String, ok: &str, cancel: &str) -> Result<bool, Error> {
    let (answer, answered) = tokio::sync::oneshot::channel();
    let (title, ok, cancel) = (title.to_owned(), ok.to_owned(), cancel.to_owned());
    // Like the plugin: the dialog is made on the main thread and waited for on another one.
    app.run_on_main_thread(move || {
        let shown = rfd::AsyncMessageDialog::new()
            .set_title(title)
            .set_description(text)
            .set_level(rfd::MessageLevel::Warning)
            .set_buttons(rfd::MessageButtons::OkCancelCustom(cancel, ok.clone()))
            .show();
        std::thread::spawn(move || {
            let result = tauri::async_runtime::block_on(shown);
            let _ = answer.send(is_yes(&result, &ok));
        });
    })
    .map_err(|e| Error::internal(format!("The dialog failed: {e}")))?;
    answered.await.map_err(|_| Error::internal("The dialog failed."))
}

/// Only the button that says yes: never `Ok`/`Cancel`, which is how a closed dialog comes back.
fn is_yes(result: &rfd::MessageDialogResult, ok: &str) -> bool {
    matches!(result, rfd::MessageDialogResult::Custom(label) if label == ok)
}

/// Asks where to save in the native save dialog and copies the attachment there.
pub async fn save_file(app: &AppHandle, file: &AttachmentFile) -> Result<bool, Error> {
    let dialog = app.dialog().file().set_file_name(uwumail_core::attachments::safe_filename(&file.filename));
    let destination = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
        .await
        .map_err(|e| Error::internal(format!("The dialog failed: {e}")))?;
    let Some(destination) = destination.and_then(|path| path.into_path().ok()) else { return Ok(false) };
    let source = file.path.clone();
    // A big file on a slow drive would hold an async worker for the whole copy.
    tauri::async_runtime::spawn_blocking(move || {
        // The file is already in the cache; the page never decides which file gets copied.
        std::fs::copy(&source, &destination)
            .map_err(|e| Error::invalid(format!("Couldn't save to {}: {e}", destination.display())))?;
        // A saved attachment stays marked as downloaded, whatever the copy took along.
        uwumail_core::attachments::mark_from_internet(&destination);
        Ok::<_, Error>(())
    })
    .await
    .map_err(|e| Error::internal(format!("Saving failed: {e}")))??;
    Ok(true)
}

/// The engine keeps the setting while it runs; desktop starts with everything.
pub fn remember_offline_days(_days: Option<u32>) -> Result<(), Error> {
    Ok(())
}

pub fn set_capture_shortcut(app: &AppHandle, shortcut: Option<&str>) -> Result<(), Error> {
    background::set_capture(app, shortcut)
}

pub fn set_run_in_background(enabled: bool) -> Result<(), Error> {
    background::set_run_in_background(enabled);
    Ok(())
}

pub fn take_mailto(app: &AppHandle) -> Option<MailtoDraft> {
    background::take_mailto(app)
}

pub fn take_launch_action() -> Option<serde_json::Value> {
    None
}

pub fn prm_native_sync(_app: &AppHandle, _snapshot: Option<serde_json::Value>) -> Result<(), Error> {
    Ok(())
}

pub fn prm_native_take() -> Result<Vec<serde_json::Value>, Error> {
    Ok(Vec::new())
}

pub fn space_native_take() -> Result<Vec<crate::space_inbox::NativeCapture>, Error> {
    Ok(Vec::new())
}

pub fn space_native_ack(_ids: &[String]) -> Result<(), Error> {
    Ok(())
}

pub fn space_native_sync(_today: Option<serde_json::Value>) -> Result<(), Error> {
    Ok(())
}

/// No speech recognition on computers that is sure to stay on the device, so no dictation.
pub async fn dictation_available(_language: String) -> bool {
    false
}

pub async fn dictate(_language: String) -> Result<Option<String>, Error> {
    Err(Error::invalid("Dictation isn't available here."))
}

pub fn dictate_stop() {}

pub async fn prm_call_log_allowed(_request: bool) -> Result<Option<bool>, Error> {
    Ok(None)
}

pub fn prm_call_log(_since: i64) -> Result<Vec<serde_json::Value>, Error> {
    Ok(Vec::new())
}

pub fn set_notification_prefs(prefs: notify::NotifyPrefs) -> Result<(), Error> {
    crate::notify_prefs::set(prefs);
    Ok(())
}

pub fn set_mobile_prefs(_language: String, _tone: String, _app_lock: bool) -> Result<(), Error> {
    Ok(())
}

pub fn set_system_bars(_dark: bool, _background: String) -> Result<(), Error> {
    Ok(())
}

pub fn mobile_action(_app: &AppHandle, _action: &str) -> Result<(), Error> {
    Ok(())
}

/// UnifiedPush is Android's; nothing to show here.
pub fn push_status() -> Result<Option<serde_json::Value>, Error> {
    Ok(None)
}

pub fn set_unified_push(_enabled: bool, _distributor: Option<String>) -> Result<Option<serde_json::Value>, Error> {
    Ok(None)
}

#[cfg(self_update)]
pub fn set_update_channel(app: &AppHandle, channel: Channel) {
    updates::set_channel(app, channel);
}

#[cfg(self_update)]
pub fn set_update_checks(app: &AppHandle, enabled: bool) {
    updates::set_automatic(app, enabled);
}

#[cfg(self_update)]
pub fn update_status(app: &AppHandle) -> Option<ReadyUpdate> {
    updates::ready(app)
}

#[cfg(self_update)]
pub async fn check_for_updates(app: &AppHandle) -> Result<Option<ReadyUpdate>, Error> {
    updates::check(app).await
}

#[cfg(self_update)]
pub async fn install_update(app: &AppHandle) -> Result<(), Error> {
    updates::install_now(app).await
}

// The App Store build: nothing to look for, nothing waiting.
#[cfg(not(self_update))]
pub fn set_update_channel(_app: &AppHandle, _channel: Channel) {}

#[cfg(not(self_update))]
pub fn set_update_checks(_app: &AppHandle, _enabled: bool) {}

#[cfg(not(self_update))]
pub fn update_status(_app: &AppHandle) -> Option<ReadyUpdate> {
    None
}

#[cfg(not(self_update))]
pub async fn check_for_updates(_app: &AppHandle) -> Result<Option<ReadyUpdate>, Error> {
    Ok(None)
}

#[cfg(not(self_update))]
pub async fn install_update(_app: &AppHandle) -> Result<(), Error> {
    Err(Error::invalid("This UwUMail gets new versions from the App Store."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_yes_button_counts_as_yes() {
        use rfd::MessageDialogResult as Answer;
        assert!(is_yes(&Answer::Custom("Open anyway".into()), "Open anyway"));
        assert!(!is_yes(&Answer::Custom("Don't open".into()), "Open anyway"));
        // A closed dialog or Escape.
        for closed in [Answer::Cancel, Answer::Ok, Answer::Yes, Answer::No] {
            assert!(!is_yes(&closed, "Open anyway"));
        }
    }
}
