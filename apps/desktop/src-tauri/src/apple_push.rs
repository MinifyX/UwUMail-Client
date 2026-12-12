//! New mail through Apple's push service (APNs), on the iPhone and in the Mac App Store build.
//!
//! Apple only takes pushes for UwUMail signed with UwUMail's own key, which no self-hosted mail
//! server has. UwUPush Relay (github.com/MinifyX/UwUPush-Relay) stands in between: to the mail
//! server it is an ordinary Web Push service, like a UnifiedPush distributor on Android.
//!
//! 1. UwUMail asks the system for its APNs token (`registerForRemoteNotifications`; the answer
//!    comes to a method added to the app delegate, [`did_register`]).
//! 2. For every JMAP account whose server pushes over Web Push it makes Web Push keys, asks the
//!    relay for an endpoint bound to the token and to that server's VAPID key, and subscribes the
//!    server to it like on Android (`Engine::push_subscribe`), asking only for what is worth a
//!    notification (`alerts_only`), since Apple shows every push.
//! 3. The pushes go to the notification service extension (apple/NotificationService), which
//!    decrypts them with the keys from `push.json` in the shared app group and says which account
//!    has new mail, following the notification settings mirrored there. Verifications it leaves
//!    in the `push-inbox` folder, one file each; they are answered here. For new mail it reads
//!    sender and subject of the newest mail in the inbox itself, with the login kept for it in a
//!    Keychain group only the app and the extension share ([`keep_access`]), never in the file.
//! 4. An account whose server pushes gets its notifications only that way: the local ones of
//!    desktop.rs and ios.rs step aside ([`covers`]), so no mail rings twice.
//!
//! Neither the relay nor Apple can read a push; the relay learns that a server has news for a
//! device, and when. See UwUPush-Relay docs/design.md.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use aws_lc_rs::agreement::{ECDH_P256, PrivateKey};
use aws_lc_rs::encoding::{AsBigEndian, EcPrivateKeyBin};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::NSString;
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::passwords::{PasswordOptions, delete_generic_password_options, set_generic_password_options};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use uwumail_core::Engine;
use uwumail_core::jmap_push::Endpoint;
use uwumail_core::model::EngineEvent;

/// Where UwUMail's relay listens.
const RELAY: &str = "https://push.minifyx.de";
/// The app group the extension shares (entitlements of both).
#[cfg(target_os = "ios")]
const GROUP: &str = "group.app.uwumail";
#[cfg(target_os = "macos")]
const GROUP: &str = "7N8YX2CL7J.app.uwumail";
/// The Keychain group of the logins the extension reads the newest mail with (entitlements of
/// both; the app's own items stay in its first group).
const KEYCHAIN_GROUP: &str = "7N8YX2CL7J.app.uwumail.push";
const KEYCHAIN_SERVICE: &str = "app.uwumail.push";
/// Development-signed builds get their pushes from Apple's sandbox.
const ENV: &str = if cfg!(debug_assertions) { "sandbox" } else { "production" };
/// How often the inbox of the extension is looked at while UwUMail runs.
const INBOX_EVERY: Duration = Duration::from_secs(30);

static APP: OnceLock<AppHandle> = OnceLock::new();
/// `application:did…RemoteNotifications…:` as the system calls it.
type Handler = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);
/// The APNs token, hex, once the system handed it over.
static TOKEN: Mutex<Option<String>> = Mutex::new(None);
/// One round of registering at a time.
static ROUND: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What the app and the extension share (`push.json`). Holds keys, never mail.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Shared {
    /// Stays the same for this installation; makes the `deviceClientId` with the account.
    install: String,
    accounts: BTreeMap<String, Entry>,
    /// The notification settings the extension follows (notify_prefs.rs), written on every save.
    #[serde(default)]
    prefs: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    /// Shown as the notification's title.
    name: String,
    /// The account's Web Push key pair: the private half (32 bytes) for the extension, the
    /// public half for the server, and the auth secret. base64url.
    key: String,
    p256dh: String,
    auth: String,
    /// The relay's endpoint, and what it was made for: another token or server key needs a new one.
    url: String,
    token: String,
    vapid: String,
    /// The server took the subscription: its mail rings through the push, not locally.
    #[serde(default)]
    subscribed: bool,
}

/// Runs in `didFinishLaunching`, on the main thread.
pub fn register(app: &AppHandle) {
    let _ = APP.set(app.clone());
    // SAFETY: on the main thread, during launch; the app and its delegate exist by now, and the
    // methods added have the signatures the system calls them with ("v@:@@").
    unsafe {
        let class = if cfg!(target_os = "ios") { c"UIApplication" } else { c"NSApplication" };
        let Some(class) = AnyClass::get(class) else { return };
        let application: *mut AnyObject = msg_send![class, sharedApplication];
        let Some(application) = application.as_ref() else { return };
        let delegate: *mut AnyObject = msg_send![application, delegate];
        let Some(delegate) = delegate.as_ref() else {
            tracing::warn!("No app delegate to hear the push token");
            return;
        };
        let delegate_class = delegate.class() as *const AnyClass as *mut AnyClass;
        let types = c"v@:@@".as_ptr();
        let added = class_addMethod(
            delegate_class,
            sel!(application:didRegisterForRemoteNotificationsWithDeviceToken:),
            std::mem::transmute::<Handler, Imp>(did_register),
            types,
        );
        class_addMethod(
            delegate_class,
            sel!(application:didFailToRegisterForRemoteNotificationsWithError:),
            std::mem::transmute::<Handler, Imp>(did_fail),
            types,
        );
        if !added.as_bool() {
            tracing::warn!("The app delegate already hears push tokens; Apple push stays off");
            return;
        }
        let _: () = msg_send![application, registerForRemoteNotifications];
    }
    tauri::async_runtime::spawn(async {
        loop {
            tokio::time::sleep(INBOX_EVERY).await;
            answer_inbox().await;
        }
    });
}

unsafe extern "C-unwind" fn did_register(_: *mut AnyObject, _: Sel, _: *mut AnyObject, token: *mut AnyObject) {
    // SAFETY: the system hands over an NSData.
    let token = unsafe {
        let Some(token) = token.as_ref() else { return };
        let length: usize = msg_send![token, length];
        let bytes: *const u8 = msg_send![token, bytes];
        if bytes.is_null() {
            return;
        }
        std::slice::from_raw_parts(bytes, length).iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    *TOKEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(token);
    resync();
}

unsafe extern "C-unwind" fn did_fail(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: *mut AnyObject) {
    // A simulator, or a build without the push entitlement: the background refresh stays.
    tracing::info!("No APNs token; new mail only through the background refresh");
}

/// After the engine changed something about push: an account came or went, a server has a new key.
pub fn on_engine_event(event: &EngineEvent) {
    if let EngineEvent::PushChanged { reregister: true } = event {
        resync();
    }
}

fn resync() {
    tauri::async_runtime::spawn(async {
        if let Err(error) = sync().await {
            tracing::warn!("Apple push: {error}");
        }
        answer_inbox().await;
    });
}

/// The app group's folder, shared with the extension.
fn shared_dir() -> Option<PathBuf> {
    // SAFETY: plain Foundation calls; every object is checked for nil.
    unsafe {
        let class = AnyClass::get(c"NSFileManager")?;
        let manager: *mut AnyObject = msg_send![class, defaultManager];
        let group = NSString::from_str(GROUP);
        let url: *mut AnyObject =
            msg_send![manager.as_ref()?, containerURLForSecurityApplicationGroupIdentifier: &*group];
        let path: *mut NSString = msg_send![url.as_ref()?, path];
        Some(PathBuf::from(path.as_ref()?.to_string()))
    }
}

fn load(dir: &std::path::Path) -> Shared {
    std::fs::read(dir.join("push.json")).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}

fn save(dir: &std::path::Path, shared: &mut Shared) -> std::io::Result<()> {
    let prefs = crate::notify_prefs::get();
    shared.prefs = serde_json::json!({
        "showContent": prefs.show_content,
        "codeOnLockScreen": prefs.code_on_lock_screen,
        "news": prefs.news,
        "muted": prefs.muted,
        "quiet": prefs.quiet.map(|q| serde_json::json!({ "from": q.from, "to": q.to, "days": q.days })),
    });
    let temp = dir.join("push.json.tmp");
    std::fs::write(&temp, serde_json::to_vec(shared)?)?;
    let file = dir.join("push.json");
    std::fs::rename(temp, &file)?;
    exclude_from_backup(&file);
    Ok(())
}

/// The keys only open pushes, and a restored device makes new ones: they stay out of backups.
/// On the Mac, other programs of the same user can read the group container; that is accepted
/// (docs/apple-push.md).
fn exclude_from_backup(file: &std::path::Path) {
    // SAFETY: plain Foundation calls with the types they are declared with; nil is checked.
    unsafe {
        let (Some(url_class), Some(number)) = (AnyClass::get(c"NSURL"), AnyClass::get(c"NSNumber")) else { return };
        let path = NSString::from_str(&file.to_string_lossy());
        let url: *mut AnyObject = msg_send![url_class, fileURLWithPath: &*path];
        let yes: *mut AnyObject = msg_send![number, numberWithBool: true];
        let key = NSString::from_str("NSURLIsExcludedFromBackupKey");
        if let (Some(url), Some(yes)) = (url.as_ref(), yes.as_ref()) {
            let _: bool =
                msg_send![url, setResourceValue: yes, forKey: &*key, error: std::ptr::null_mut::<*mut AnyObject>()];
        }
    }
}

/// Whether `account_id`'s notifications come as pushes, so UwUMail shows none of its own.
pub fn covers(account_id: &str) -> bool {
    shared_dir().is_some_and(|dir| load(&dir).accounts.get(account_id).is_some_and(|entry| entry.subscribed))
}

/// The notification settings changed: the extension reads them from `push.json`.
pub fn prefs_changed() {
    tauri::async_runtime::spawn(async {
        let _round = ROUND.lock().await;
        let Some(dir) = shared_dir() else { return };
        if !dir.join("push.json").exists() {
            return;
        }
        if let Err(error) = save(&dir, &mut load(&dir)) {
            tracing::warn!("Apple push settings: {error}");
        }
    });
}

/// A new Web Push key pair and auth secret, base64url: (private, public, auth).
fn new_keys() -> Result<(String, String, String), String> {
    let key = PrivateKey::generate(&ECDH_P256).map_err(|_| "no key")?;
    let private: EcPrivateKeyBin = key.as_be_bytes().map_err(|_| "no key")?;
    let public = key.compute_public_key().map_err(|_| "no key")?;
    let mut auth = [0u8; 16];
    SystemRandom::new().fill(&mut auth).map_err(|_| "no randomness")?;
    Ok((B64.encode(private.as_ref()), B64.encode(public.as_ref()), B64.encode(auth)))
}

async fn relay_endpoint(token: &str, vapid: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Answer {
        url: String,
    }
    let answer = reqwest::Client::new()
        .post(format!("{RELAY}/v1/register"))
        .timeout(Duration::from_secs(20))
        .json(&serde_json::json!({ "token": token, "env": ENV, "vapid": vapid }))
        .send()
        .await
        .map_err(|error| format!("relay unreachable: {error}"))?;
    if !answer.status().is_success() {
        return Err(format!("relay said {}", answer.status()));
    }
    let answer: Answer = answer.json().await.map_err(|error| error.to_string())?;
    answer.url.starts_with(&format!("{RELAY}/")).then_some(answer.url).ok_or_else(|| "odd relay answer".into())
}

/// Brings every JMAP account with Web Push onto the relay, and the shared file in line.
async fn sync() -> Result<(), String> {
    let _round = ROUND.lock().await;
    let Some(token) = TOKEN.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return Ok(()) };
    let app = APP.get().ok_or("not started")?;
    let engine = app.try_state::<Engine>().ok_or("no engine")?.inner().clone();
    let dir = shared_dir().ok_or("no app group")?;
    let mut shared = load(&dir);
    if shared.install.is_empty() {
        let mut id = [0u8; 16];
        SystemRandom::new().fill(&mut id).map_err(|_| "no randomness")?;
        shared.install = B64.encode(id);
    }
    let (targets, unreachable) = engine.push_targets().await.map_err(|error| error.to_string())?;
    // Accounts that are gone, or whose server no longer pushes; one that didn't answer keeps its entry.
    shared.accounts.retain(|id, _| {
        let keep = unreachable.contains(id) || targets.iter().any(|t| &t.account_id == id);
        if !keep {
            keep_access(id, None);
        }
        keep
    });
    for target in targets {
        let mut entry = match shared.accounts.get(&target.account_id) {
            Some(entry) => entry.clone(),
            None => {
                let (key, p256dh, auth) = new_keys()?;
                Entry {
                    name: target.email.clone(),
                    key,
                    p256dh,
                    auth,
                    url: String::new(),
                    token: String::new(),
                    vapid: String::new(),
                    subscribed: false,
                }
            }
        };
        entry.name = target.email.clone();
        if entry.url.is_empty() || entry.token != token || entry.vapid != target.vapid_key {
            match relay_endpoint(&token, &target.vapid_key).await {
                Ok(url) => {
                    entry.url = url;
                    entry.token = token.clone();
                    entry.vapid = target.vapid_key.clone();
                    entry.subscribed = false;
                }
                Err(error) => {
                    tracing::warn!("Apple push for {}: {error}", target.account_id);
                    continue;
                }
            }
        }
        // Saved before subscribing: the verification can come before the server's answer does,
        // and the extension needs the keys to read it.
        shared.accounts.insert(target.account_id.clone(), entry.clone());
        save(&dir, &mut shared).map_err(|error| error.to_string())?;
        let endpoint = Endpoint { url: entry.url, p256dh: entry.p256dh, auth: entry.auth, alerts_only: true };
        let subscribed = engine.push_subscribe(&target.account_id, &shared.install, endpoint).await;
        if let Err(error) = &subscribed {
            tracing::warn!("Apple push for {}: {error}", target.account_id);
        }
        if let Some(entry) = shared.accounts.get_mut(&target.account_id) {
            entry.subscribed = subscribed.is_ok();
        }
        match engine.push_access(&target.account_id).await {
            Ok(access) => keep_access(&target.account_id, access.as_ref()),
            Err(error) => tracing::info!("No sender and subject in pushes of {}: {error}", target.account_id),
        }
    }
    save(&dir, &mut shared).map_err(|error| error.to_string())
}

fn keychain_item(account_id: &str) -> PasswordOptions {
    let mut item = PasswordOptions::new_generic_password(KEYCHAIN_SERVICE, account_id);
    item.set_access_group(KEYCHAIN_GROUP);
    item.use_protected_keychain();
    item
}

/// Keeps what the extension needs to read `account_id`'s newest mail (the login, see
/// `Engine::push_access`) in the shared Keychain group, readable after the first unlock, so a
/// push on a locked phone still finds it; `None` removes it.
fn keep_access(account_id: &str, access: Option<&uwumail_core::jmap_push::Access>) {
    // Replaced whole: an update can't change how an item may be read.
    let _ = delete_generic_password_options(keychain_item(account_id));
    let Some(access) = access else { return };
    let mut item = keychain_item(account_id);
    let kept = SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleAfterFirstUnlock), 0)
        .map_err(|error| error.to_string())
        .and_then(|control| {
            item.set_access_control(control);
            let raw = serde_json::to_vec(access).map_err(|error| error.to_string())?;
            set_generic_password_options(&raw, item).map_err(|error| error.to_string())
        });
    if let Err(error) = kept {
        tracing::warn!("Apple push login for {account_id}: {error}");
    }
}

/// Hands the verifications the extension kept to the engine, which answers them.
async fn answer_inbox() {
    #[derive(Deserialize)]
    struct Kept {
        account: String,
        body: String,
    }
    let (Some(dir), Some(app)) = (shared_dir(), APP.get()) else { return };
    let Some(engine) = app.try_state::<Engine>().map(|e| e.inner().clone()) else { return };
    // One file per message, written whole by the extension (which keeps at most 50).
    let Ok(files) = std::fs::read_dir(dir.join("push-inbox")) else { return };
    for file in files.flatten().map(|file| file.path()) {
        if file.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let raw = std::fs::read(&file).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        let Ok(kept) = serde_json::from_slice::<Kept>(&raw) else { continue };
        if let Err(error) = engine.push_received(&kept.account, kept.body.as_bytes()).await {
            tracing::info!("A kept push of {} went unanswered: {error}", kept.account);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_web_push_keys() {
        let (private, public, auth) = new_keys().unwrap();
        assert_eq!(B64.decode(private).unwrap().len(), 32);
        let public = B64.decode(public).unwrap();
        assert_eq!((public.len(), public[0]), (65, 4));
        assert_eq!(B64.decode(auth).unwrap().len(), 16);
    }
}
