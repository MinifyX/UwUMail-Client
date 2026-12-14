//! Android: the mail engine runs for the whole process (crates/uwumail-android), started by
//! `UwuApplication.onCreate` before any window, so the foreground service, UnifiedPush and the
//! notification buttons work while the window is gone. The window borrows it. Kotlin reaches
//! Rust through the three `UwuNative` methods below, Rust reaches Kotlin through `UwuBridge`.

use std::path::PathBuf;
use std::sync::Arc;

use uwumail_android::jni::JNIEnv;
use uwumail_android::jni::objects::{JClass, JObject, JString};
use uwumail_android::jni::sys::jstring;

use crate::engine::Online;

/// `UwuNative.start`, from `UwuApplication.onCreate`.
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

/// `UwuNative.handOverContext`, from `MainActivity.onCreate` before android-activity sets up
/// ndk-context for the window (it aborts when the context is set already).
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_uwumail_UwuNative_handOverContext(_env: JNIEnv, _class: JClass) {
    uwumail_android::native::hand_over_context();
}

/// `UwuNative.call`, from notifications, shares, push and the network watcher.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_uwumail_UwuNative_call(
    env: JNIEnv,
    _class: JClass,
    method: JString,
    payload: JString,
) -> jstring {
    uwumail_android::native::call(env, method, payload)
}

/// `UwuNative.back`, Android's Back: the window steps back one level (`step-back` in app.slint),
/// or, on the mail list, UwUMail goes to the background.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_uwumail_UwuNative_back(_env: JNIEnv, _class: JClass) {
    let _ = slint::invoke_from_event_loop(|| {
        let stepped =
            CTX.with(|cell| cell.borrow().as_ref().and_then(|ctx| ctx.ui()).is_some_and(|ui| ui.invoke_step_back()));
        if !stepped && let Err(err) = uwumail_android::call("toBackground", &serde_json::json!({})) {
            crate::body::log(&format!("back: {err}"));
        }
    });
}

/// The process's engine for the window. `files` is the activity's internal data folder
/// (`…/files`); the engine works in its parent, `Context.getDataDir()`, like the Tauri app, so
/// both find the same `uwumail.db`.
pub fn online(files: PathBuf) -> Result<Arc<Online>, Box<dyn std::error::Error>> {
    let data = files.parent().map(PathBuf::from).unwrap_or(files);
    let engine = uwumail_android::engine_for_window(data.clone(), data.join("cache"))?;
    #[cfg(feature = "dev-account")]
    dev_account(&engine, &data.join("files").join("dev-account.json"));
    let runtime = uwumail_android::runtime().handle().clone();
    Ok(Arc::new(Online::shared(engine, runtime, data.join("uwumail.db"))))
}

/// Debug builds only (`scripts/android.sh debug`): a JMAP mailbox for tests, from
/// `files/dev-account.json` (`{"url": …, "user": …, "password": …}`, put there with
/// `adb shell run-as`), since the app can't add mailboxes yet. The file is removed once read; the
/// password goes to the keystore like any other.
#[cfg(feature = "dev-account")]
fn dev_account(engine: &uwumail_core::Engine, file: &std::path::Path) {
    let Ok(text) = std::fs::read_to_string(file) else { return };
    let _ = std::fs::remove_file(file);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let field = |name: &str| value[name].as_str().unwrap_or_default().to_string();
    let account = crate::engine::TestAccount { url: field("url"), user: field("user"), password: field("password") };
    let added = uwumail_android::runtime().block_on(crate::engine::add_test_account(engine, account));
    crate::body::log(&format!("dev account: {}", added.map_or_else(|e| e.to_string(), |()| "added".into())));
}

thread_local! {
    /// The window's context, for what arrives from other threads (updates, notification taps).
    static CTX: std::cell::RefCell<Option<crate::Ctx>> = const { std::cell::RefCell::new(None) };
}

/// The toast button that installs a downloaded update.
const INSTALL: &str = "Installieren";
/// How many pages of the inbox a tapped notification's mail is looked for in.
const OPEN_PAGES: usize = 20;

/// Ties the window to the process: the notification permission, the updater and what UwUMail
/// was opened for (a tapped notification).
pub fn attach(ctx: &crate::Ctx) {
    CTX.with(|cell| *cell.borrow_mut() = Some(ctx.clone()));
    if let Err(err) = uwumail_android::call("requestNotifications", &serde_json::json!({})) {
        crate::body::log(&format!("notifications: {err}"));
    }
    #[cfg(feature = "self-update")]
    {
        use uwumail_android::updates;
        let beta = env!("CARGO_PKG_VERSION").contains('-');
        updates::set_channel(if beta { updates::Channel::Beta } else { updates::Channel::Stable });
        updates::set_automatic(true);
        updates::start(|update| {
            let text = format!("UwUMail {} ist bereit", update.version);
            let _ = slint::invoke_from_event_loop(move || with_ctx(|ctx| ctx.show_toast(&text, INSTALL, false)));
        });
    }
    uwumail_android::launch::on_action(|| {
        let _ = slint::invoke_from_event_loop(|| with_ctx(launched));
    });
    launched(ctx);
}

fn with_ctx(work: impl FnOnce(&crate::Ctx)) {
    let ctx = CTX.with(|cell| cell.borrow().clone());
    if let Some(ctx) = ctx {
        work(&ctx);
    }
}

/// The toast's button: true when it was the update's ("Installieren"), which it then installs.
pub fn toast_acted(ctx: &crate::Ctx) -> bool {
    let Some(ui) = ctx.ui() else { return false };
    if ui.get_toast_action() != INSTALL {
        return false;
    }
    ctx.hide_toast();
    #[cfg(feature = "self-update")]
    if let Err(err) = uwumail_android::updates::install_now() {
        ctx.show_toast(&err.message, "", true);
    }
    true
}

/// What UwUMail was opened for, once the window is there.
fn launched(ctx: &crate::Ctx) {
    use uwumail_android::launch::LaunchAction;
    match uwumail_android::launch::take() {
        Some(LaunchAction::Open { thread_id, .. }) => open_thread(ctx, &thread_id),
        // The composer, approvals and news come with their pages.
        Some(other) => crate::body::log(&format!("launch not handled yet: {}", kind(&other))),
        None => {}
    }
}

fn kind(action: &uwumail_android::launch::LaunchAction) -> &'static str {
    use uwumail_android::launch::LaunchAction;
    match action {
        LaunchAction::Compose { .. } => "compose",
        LaunchAction::Open { .. } => "open",
        LaunchAction::Approval { .. } => "approval",
        LaunchAction::News { .. } => "news",
    }
}

/// Opens a thread from its notification: in the list on screen, or else in the inbox.
fn open_thread(ctx: &crate::Ctx, thread_id: &str) {
    let Some(ui) = ctx.ui() else { return };
    ui.set_section(0);
    let find = |ctx: &crate::Ctx| ctx.app.borrow().listing.threads.iter().position(|t| t.id == thread_id);
    let mut found = find(ctx);
    if found.is_none() {
        let inbox = ctx.app.borrow().entries.iter().position(|e| e.role == Some(crate::FolderRole::Inbox));
        if let Some(inbox) = inbox {
            ui.set_current_folder(inbox as i32);
            ctx.open_place(inbox);
        }
        found = find(ctx);
        for _ in 0..OPEN_PAGES {
            if found.is_some() {
                break;
            }
            let before = ctx.app.borrow().listing.threads.len();
            ctx.more(false);
            if ctx.app.borrow().listing.threads.len() == before {
                break;
            }
            found = find(ctx);
        }
    }
    match found {
        Some(index) => {
            ui.set_current_thread(index as i32);
            ui.invoke_thread_activated(index as i32);
        }
        None => crate::body::log("the notification's mail is not in the inbox"),
    }
}
