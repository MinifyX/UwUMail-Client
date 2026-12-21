//! Android: the engine already runs for the whole process (crates/uwumail-android),
//! the window borrows it. Notifications, files and updates go through Kotlin.

use serde_json::json;
use tauri::{App, AppHandle, Emitter, Manager, RunEvent, Runtime, Wry};
use uwumail_android::jni::JNIEnv;
use uwumail_android::jni::objects::{JClass, JObject, JString};
use uwumail_android::jni::sys::jstring;
use uwumail_core::attachments::AttachmentFile;
use uwumail_core::mailto::MailtoDraft;
use uwumail_core::model::EngineEvent;
use uwumail_core::{Engine, Error};

#[cfg(feature = "self-update")]
pub use uwumail_android::updates::{self, Channel, ReadyUpdate};

/// Without an updater (the Google Play build) the types stay, so the same UI code works everywhere.
#[cfg(not(feature = "self-update"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Beta,
}

#[cfg(not(feature = "self-update"))]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub notes: Option<String>,
}

/// `UwuNative.start`, called from `UwuApplication.onCreate`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_uwumail_UwuNative_start(
    env: JNIEnv,
    _class: JClass,
    context: JObject,
    bridge: JClass,
    data_dir: JString,
    cache_dir: JString,
) {
    uwumail_android::native::start(env, context, bridge, data_dir, cache_dir);
}

/// `UwuNative.handOverContext`, from `MainActivity.onCreate` before the window starts.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_uwumail_UwuNative_handOverContext(_env: JNIEnv, _class: JClass) {
    uwumail_android::native::hand_over_context();
}

/// `UwuNative.call`, from notifications, shares and the network watcher.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_uwumail_UwuNative_call(
    env: JNIEnv,
    _class: JClass,
    method: JString,
    payload: JString,
) -> jstring {
    uwumail_android::native::call(env, method, payload)
}

pub fn before_start() {
    // Tauri joins the runtime the engine already uses.
    tauri::async_runtime::set(uwumail_android::runtime().handle().clone());
}

pub fn plugins(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    builder.plugin(tauri_plugin_biometric::init()).plugin(tauri_plugin_haptics::init())
}

pub fn start_engine(app: &mut App) -> Result<Engine, Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    uwumail_android::launch::on_action(move || {
        let _ = handle.emit("launch:action", ());
    });
    #[cfg(feature = "self-update")]
    {
        let handle = app.handle().clone();
        updates::start(move |update| {
            let _ = handle.emit("update:ready", update);
        });
    }
    let data_dir = app.path().app_data_dir()?;
    let cache_dir = app.path().app_cache_dir()?;
    Ok(uwumail_android::engine_for_window(data_dir, cache_dir)?)
}

pub fn after_start(_app: &mut App) -> tauri::Result<()> {
    Ok(())
}

/// New mail notifications come from the engine itself, also without a window.
pub fn on_engine_event(_app: &AppHandle, _engine: &Engine, _event: &EngineEvent) {}

pub fn on_run_event<R: Runtime>(_app: &AppHandle<R>, event: RunEvent) {
    // Android closes the window while the mail service keeps running; that
    // must not end the process.
    if let RunEvent::ExitRequested { api, code: None, .. } = event {
        api.prevent_exit();
    }
}

fn call(method: &str, payload: serde_json::Value) -> Result<Option<String>, Error> {
    uwumail_android::call(method, &payload)
}

/// App packages from mail never go to Android's installer, whatever the mail
/// claims the file is. Saving them to Downloads still works.
pub fn check_openable(file: &AttachmentFile) -> Result<(), Error> {
    if uwumail_core::attachments::is_app_package(&file.filename)
        || file.mime_type.eq_ignore_ascii_case("application/vnd.android.package-archive")
    {
        return Err(Error::invalid(
            "UwUMail doesn't open app packages from mails. Save the file if you expected it and trust the sender.",
        ));
    }
    Ok(())
}

pub fn open_file(_app: &AppHandle, file: &AttachmentFile) -> Result<(), Error> {
    call("openFile", json!({ "path": file.path, "filename": file.filename, "mimeType": file.mime_type }))?;
    Ok(())
}

/// An Android dialog, answered by the person, not by the web page.
pub async fn confirm(_app: &AppHandle, title: &str, text: String, ok: &str, cancel: &str) -> Result<bool, Error> {
    let payload = json!({ "title": title, "message": text, "ok": ok, "cancel": cancel });
    // Kotlin waits for the tap, so keep that off the async threads.
    let answer = tauri::async_runtime::spawn_blocking(move || call("confirm", payload))
        .await
        .map_err(|e| Error::internal(format!("The dialog failed: {e}")))??;
    Ok(answer.as_deref() == Some("true"))
}

/// Saves into Downloads/UwUMail; there is no save dialog on Android.
pub async fn save_file(_app: &AppHandle, file: &AttachmentFile) -> Result<bool, Error> {
    call("saveToDownloads", json!({ "path": file.path, "filename": file.filename, "mimeType": file.mime_type }))?;
    Ok(true)
}

/// Kept on the Android side too, so the engine starts with it before any window.
pub fn remember_offline_days(days: Option<u32>) -> Result<(), Error> {
    call("setPrefs", json!({ "offlineDays": days.unwrap_or(0) }))?;
    Ok(())
}

/// Quick capture on phones comes with widgets and share sheets (Space phase 4).
pub fn set_capture_shortcut(_app: &AppHandle, _shortcut: Option<&str>) -> Result<(), Error> {
    Ok(())
}

pub fn set_run_in_background(enabled: bool) -> Result<(), Error> {
    call("setPrefs", json!({ "backgroundPush": enabled }))?;
    Ok(())
}

pub fn take_mailto(_app: &AppHandle) -> Option<MailtoDraft> {
    None
}

pub fn take_launch_action() -> Option<serde_json::Value> {
    uwumail_android::launch::take().and_then(|action| serde_json::to_value(action).ok())
}

/// Kotlin keeps it (Prm.kt): the meeting notifications are alarms there, and the
/// "Chat importieren" share target is switched on or off with it.
pub fn prm_native_sync(_app: &AppHandle, snapshot: Option<serde_json::Value>) -> Result<(), Error> {
    call("prmSync", json!({ "snapshot": snapshot }))?;
    Ok(())
}

/// What the notification actions wrote while no page was running (Prm.kt).
pub fn prm_native_take() -> Result<Vec<serde_json::Value>, Error> {
    Ok(uwumail_android::call_json("prmTake", &json!({}))?.unwrap_or_default())
}

/// Android's share target opens the capture field with the text instead (Launch.kt), so nothing waits.
pub fn space_native_take() -> Result<Vec<crate::space_inbox::NativeCapture>, Error> {
    Ok(Vec::new())
}

pub fn space_native_ack(_ids: &[String]) -> Result<(), Error> {
    Ok(())
}

pub fn space_native_sync(today: Option<serde_json::Value>) -> Result<(), Error> {
    call("spaceSync", json!({ "today": today }))?;
    Ok(())
}

/// Only Android's on-device recognizer (Android 12+), never one that sends the audio away.
/// Kotlin asks it for the language, so off the async threads.
pub async fn dictation_available(language: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || call("dictationAvailable", json!({ "language": language })))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .as_deref()
        == Some("true")
}

/// Kotlin waits for the recognizer, so off the async threads.
pub async fn dictate(language: String) -> Result<Option<String>, Error> {
    tauri::async_runtime::spawn_blocking(move || call("dictate", json!({ "language": language })))
        .await
        .map_err(|e| Error::internal(format!("Dictation failed: {e}")))?
}

pub fn dictate_stop() {
    let _ = call("dictateStop", json!({}));
}

/// Kotlin waits for the person's answer, so off the async threads.
pub async fn prm_call_log_allowed(request: bool) -> Result<Option<bool>, Error> {
    let answer = tauri::async_runtime::spawn_blocking(move || call("prmCallLogAllowed", json!({ "request": request })))
        .await
        .map_err(|e| Error::internal(format!("The question failed: {e}")))??;
    Ok(match answer.as_deref() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    })
}

pub fn prm_call_log(since: i64) -> Result<Vec<serde_json::Value>, Error> {
    Ok(uwumail_android::call_json("prmCallLog", &json!({ "since": since }))?.unwrap_or_default())
}

/// Kotlin builds the notifications, also while no window is open, so it keeps the choice; its
/// texts come from the app's own resources. Muted accounts and quiet hours go along, so mail the
/// background watch finds keeps quiet too. The texts of sign-in code notifications stay with the
/// engine, which builds them (`uwumail_android::set_notify_prefs`).
pub fn set_notification_prefs(prefs: uwumail_core::notify::NotifyPrefs) -> Result<(), Error> {
    let quiet = prefs.quiet.map(|quiet| {
        json!({
            "from": quiet.from,
            "to": quiet.to,
            "days": quiet.days,
        })
    });
    call("setPrefs", json!({ "showContent": prefs.show_content, "mutedAccounts": prefs.muted, "quietHours": quiet }))?;
    uwumail_android::set_notify_prefs(prefs);
    Ok(())
}

pub fn set_mobile_prefs(language: String, tone: String, app_lock: bool) -> Result<(), Error> {
    call("setPrefs", json!({ "language": language, "tone": tone, "appLock": app_lock }))?;
    Ok(())
}

pub fn set_system_bars(dark: bool, background: String) -> Result<(), Error> {
    call("setSystemBars", json!({ "dark": dark, "background": background }))?;
    Ok(())
}

pub fn mobile_action(_app: &AppHandle, action: &str) -> Result<(), Error> {
    if !["requestNotifications", "uiReady", "watchSettings"].contains(&action) {
        return Err(Error::invalid("Unknown action"));
    }
    call(action, json!({}))?;
    Ok(())
}

/// UnifiedPush for JMAP accounts: the distributors on the phone, the one in use and how many
/// accounts get new mail through it (see Push.kt).
pub fn push_status() -> Result<Option<serde_json::Value>, Error> {
    uwumail_android::call_json("pushStatus", &json!({}))
}

/// Switches UnifiedPush on or off, with the distributor picked in the settings. Registering runs in
/// the background; the answer is the status right after the switch.
pub fn set_unified_push(enabled: bool, distributor: Option<String>) -> Result<Option<serde_json::Value>, Error> {
    uwumail_android::call_json("setUnifiedPush", &json!({ "enabled": enabled, "distributor": distributor }))
}

#[cfg(feature = "self-update")]
pub fn set_update_channel(_app: &AppHandle, channel: Channel) {
    updates::set_channel(channel);
}

#[cfg(feature = "self-update")]
pub fn set_update_checks(_app: &AppHandle, enabled: bool) {
    updates::set_automatic(enabled);
}

#[cfg(feature = "self-update")]
pub fn update_status(_app: &AppHandle) -> Option<ReadyUpdate> {
    updates::ready()
}

#[cfg(feature = "self-update")]
pub async fn check_for_updates(_app: &AppHandle) -> Result<Option<ReadyUpdate>, Error> {
    updates::check().await
}

#[cfg(feature = "self-update")]
pub async fn install_update(_app: &AppHandle) -> Result<(), Error> {
    updates::install_now()
}

// The Google Play build: nothing to look for, nothing waiting.
#[cfg(not(feature = "self-update"))]
pub fn set_update_channel(_app: &AppHandle, _channel: Channel) {}

#[cfg(not(feature = "self-update"))]
pub fn set_update_checks(_app: &AppHandle, _enabled: bool) {}

#[cfg(not(feature = "self-update"))]
pub fn update_status(_app: &AppHandle) -> Option<ReadyUpdate> {
    None
}

#[cfg(not(feature = "self-update"))]
pub async fn check_for_updates(_app: &AppHandle) -> Result<Option<ReadyUpdate>, Error> {
    Ok(None)
}

#[cfg(not(feature = "self-update"))]
pub async fn install_update(_app: &AppHandle) -> Result<(), Error> {
    Err(Error::invalid("This UwUMail gets new versions from Google Play."))
}
