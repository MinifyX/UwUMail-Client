//! What a mailbox's UUMail server keeps for the person (masked addresses, the own profile
//! picture, sharing calendars), and contact photos at Microsoft and Google. The engine does the
//! work with the login it holds; these commands only hand it on.

use tauri::State;
use uumail_core::engine::ServerAccountFeatures;
use uumail_core::jmap_backups::{BackupFilter, BackupPreview, BackupSearch, RestoreOutcome};
use uumail_core::jmap_masked::{MaskedAddress, MaskedInput, MaskedPatch};
use uumail_core::jmap_profile::{ProfilePatch, ProfilePicture};
use uumail_core::model::{Account, Person};
use uumail_core::shipments::{Shipment, ShipmentAccount};
use uumail_core::{Engine, Error};

type CommandResult<T> = Result<T, Error>;

/// Per mailbox on a UUMail server: masked addresses and profile picture, where it has them.
#[tauri::command]
pub async fn server_account_features(engine: State<'_, Engine>) -> CommandResult<Vec<ServerAccountFeatures>> {
    engine.server_account_features().await
}

#[tauri::command]
pub async fn masked_addresses(engine: State<'_, Engine>, account_id: String) -> CommandResult<Vec<MaskedAddress>> {
    engine.masked_addresses(&account_id).await
}

#[tauri::command]
pub async fn create_masked_address(
    engine: State<'_, Engine>,
    account_id: String,
    input: MaskedInput,
) -> CommandResult<MaskedAddress> {
    engine.create_masked_address(&account_id, &input).await
}

#[tauri::command]
pub async fn update_masked_address(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    patch: MaskedPatch,
) -> CommandResult<()> {
    engine.update_masked_address(&account_id, &id, &patch).await
}

#[tauri::command]
pub async fn profile_picture(engine: State<'_, Engine>, account_id: String) -> CommandResult<ProfilePicture> {
    engine.profile_picture(&account_id).await
}

/// A new picture as a `data:` URI the page cropped, or `None` to remove it.
#[tauri::command]
pub async fn set_profile_picture(
    engine: State<'_, Engine>,
    account_id: String,
    picture: Option<String>,
) -> CommandResult<ProfilePicture> {
    engine.set_profile_picture(&account_id, picture.as_deref()).await
}

#[tauri::command]
pub async fn update_profile_picture(
    engine: State<'_, Engine>,
    account_id: String,
    patch: ProfilePatch,
) -> CommandResult<()> {
    engine.update_profile_picture(&account_id, &patch).await
}

/// The mailbox's own deleted mail in its server's backups.
#[tauri::command]
pub async fn search_backups(
    engine: State<'_, Engine>,
    account_id: String,
    filter: BackupFilter,
) -> CommandResult<BackupSearch> {
    engine.search_backups(&account_id, &filter).await
}

#[tauri::command]
pub async fn preview_backup_mail(
    engine: State<'_, Engine>,
    account_id: String,
    ids: Vec<String>,
) -> CommandResult<Vec<BackupPreview>> {
    engine.preview_backup_mail(&account_id, &ids).await
}

/// Takes mail back into "Restored <date>" and syncs the mailbox.
#[tauri::command]
pub async fn restore_backup_mail(
    engine: State<'_, Engine>,
    account_id: String,
    ids: Vec<String>,
) -> CommandResult<RestoreOutcome> {
    engine.restore_backup_mail(&account_id, &ids).await
}

#[tauri::command]
pub async fn calendar_people(engine: State<'_, Engine>, account_id: String) -> CommandResult<Vec<Person>> {
    engine.calendar_people(&account_id).await
}

/// `level` is `read`, `write` or `all`; `None` stops sharing with the person.
#[tauri::command]
pub async fn share_calendar(
    engine: State<'_, Engine>,
    calendar_id: String,
    person_id: String,
    level: Option<String>,
) -> CommandResult<()> {
    engine.share_calendar(&calendar_id, &person_id, level.as_deref()).await
}

/// The photo Microsoft or Google keeps for a contact, as a `data:` URI.
#[tauri::command]
pub async fn contact_photo(engine: State<'_, Engine>, card_id: String) -> CommandResult<Option<String>> {
    engine.contact_photo(&card_id).await
}

/// Renames a mailbox; an empty name calls it by its address again.
#[tauri::command]
pub fn rename_account(engine: State<'_, Engine>, account_id: String, name: String) -> CommandResult<()> {
    engine.rename_account(&account_id, &name)
}

/// Runs the platform's WebAuthn sheet and returns the assertion for `/api/auth`.
#[tauri::command]
pub async fn passkey_get(
    options: uumail_core::passkey_login::PasskeyOptions,
) -> CommandResult<uumail_core::passkey_login::PasskeyAssertion> {
    #[cfg(target_os = "android")]
    {
        let answer: Option<serde_json::Value> = uumail_android::bridge::call_json("passkeyGet", &options)
            .map_err(|error| uumail_core::Error::auth(format!("The passkey could not be used: {error}")))?;
        let answer = answer.ok_or_else(|| uumail_core::Error::auth("The passkey was cancelled."))?;
        if let Some(message) = answer.get("error").and_then(serde_json::Value::as_str) {
            return Err(uumail_core::Error::auth(message.to_string()));
        }
        serde_json::from_value(answer).map_err(|_| uumail_core::Error::auth("The passkey answer isn't readable."))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = options;
        Err(uumail_core::Error::not_supported(
            "Passkey sign-in is available in the Android app; use the browser to sign in here.",
        ))
    }
}

/// A passkey challenge from a UUMail server, for the platform's WebAuthn call.
#[tauri::command]
pub async fn passkey_options(
    engine: State<'_, Engine>,
    session_url: String,
) -> CommandResult<uumail_core::passkey_login::PasskeyOptions> {
    engine.passkey_options(&session_url).await
}

/// Adds a mailbox with a WebAuthn assertion from the platform.
#[tauri::command]
pub async fn add_account_passkey(
    engine: State<'_, Engine>,
    session_url: String,
    email: String,
    name: String,
    credential: uumail_core::passkey_login::PasskeyAssertion,
) -> CommandResult<Account> {
    engine.add_account_passkey(&session_url, &email, &name, credential).await
}

/// Replaces a mailbox's password after checking it with the server.
#[tauri::command]
pub async fn set_account_password(
    engine: State<'_, Engine>,
    account_id: String,
    password: String,
) -> CommandResult<Account> {
    engine.set_account_password(&account_id, &password).await
}

/// Drops a mailbox's local mail cache and fetches everything again (e.g. after a server rebuild).
#[tauri::command]
pub async fn resync_account(engine: State<'_, Engine>, account_id: String) -> CommandResult<()> {
    engine.resync_account(&account_id).await
}

/// Whether a password mailbox's server signs in with UUMail (for signing in again that way).
#[tauri::command]
pub async fn uumail_login_available(engine: State<'_, Engine>, account_id: String) -> CommandResult<bool> {
    engine.uumail_login_available(&account_id).await
}

/// Signs a mailbox in again with UUMail: a new app password named `name` replaces its password.
#[tauri::command]
pub async fn uumail_sign_in_again(
    engine: State<'_, Engine>,
    account_id: String,
    name: String,
) -> CommandResult<uumail_core::model::Account> {
    engine.uumail_sign_in_again(&account_id, &name).await
}

/// What this computer is called, for naming its app password. `None` on phones, whose page knows
/// better ("iPhone", the Android model), and wherever the system doesn't say.
#[tauri::command]
pub fn device_name() -> Option<String> {
    computer_name().map(|name| name.trim().to_string()).filter(|name| !name.is_empty())
}

/// "Lorin's MacBook Pro", as in System Settings › General › Sharing; the host name otherwise.
#[cfg(target_os = "macos")]
fn computer_name() -> Option<String> {
    use std::ffi::{CStr, c_char, c_void};
    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCDynamicStoreCopyComputerName(store: *const c_void, encoding: *mut u32) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(string: *const c_void, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFRelease(object: *const c_void);
    }
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: a null store asks the system's own; the copied string is released once, after reading.
    let named = unsafe {
        let name = SCDynamicStoreCopyComputerName(std::ptr::null(), std::ptr::null_mut());
        if name.is_null() {
            None
        } else {
            let mut buffer = [0 as c_char; 256];
            let read = CFStringGetCString(name, buffer.as_mut_ptr(), buffer.len() as isize, UTF8);
            CFRelease(name);
            (read != 0).then(|| CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned())
        }
    };
    named.or_else(|| {
        let mut buffer = [0 as c_char; 256];
        // SAFETY: the buffer is as long as said, and gethostname ends the name with a zero there.
        let ok = unsafe { libc::gethostname(buffer.as_mut_ptr(), buffer.len()) } == 0;
        // SAFETY: gethostname wrote a zero-terminated name into the buffer.
        let host = ok.then(|| unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned())?;
        Some(readable_host_name(&host))
    })
}

#[cfg(target_os = "windows")]
fn computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(target_os = "linux")]
fn computer_name() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .ok()
        .map(|host| readable_host_name(&host))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn computer_name() -> Option<String> {
    None
}

/// `lorins-laptop.local` → `lorins laptop`.
#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn readable_host_name(host: &str) -> String {
    let host = host.trim();
    let host = host.strip_suffix(".local").or_else(|| host.strip_suffix(".lan")).unwrap_or(host);
    host.split('.').next().unwrap_or(host).replace(['-', '_'], " ")
}

#[cfg(test)]
mod tests {
    use super::readable_host_name;

    #[test]
    fn host_names_read_like_names() {
        assert_eq!(readable_host_name("Lorins-MacBook-Pro.local\n"), "Lorins MacBook Pro");
        assert_eq!(readable_host_name("nyop-desktop"), "nyop desktop");
        assert_eq!(readable_host_name("box.example.com"), "box");
    }
}

/// Per mailbox whether it has parcels and may switch them on its server.
#[tauri::command]
pub async fn shipment_accounts(engine: State<'_, Engine>) -> CommandResult<Vec<ShipmentAccount>> {
    engine.shipment_accounts().await
}

/// The hidden shipments of every mailbox, or the others, last changed first.
#[tauri::command]
pub async fn shipments(engine: State<'_, Engine>, hidden: bool) -> CommandResult<Vec<Shipment>> {
    engine.shipments(hidden).await
}

#[tauri::command]
pub async fn create_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    carrier: String,
    number: String,
    title: Option<String>,
) -> CommandResult<String> {
    engine.create_shipment(&account_id, &carrier, &number, title.as_deref()).await
}

/// An empty `title` goes back to the shop's name.
#[tauri::command]
pub async fn update_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    title: Option<String>,
    hidden: Option<bool>,
) -> CommandResult<()> {
    engine.update_shipment(&account_id, &id, title.as_deref().map(Some), hidden).await
}

/// Marks a status by hand, or takes that mark back (`undo`).
#[tauri::command]
pub async fn mark_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    at: String,
    status: String,
    undo: bool,
) -> CommandResult<()> {
    engine.mark_shipment(&account_id, &id, &at, &status, undo).await
}

/// Asks the server to ask the carrier now; `None` when it did, else why not.
#[tauri::command]
pub async fn refresh_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
) -> CommandResult<Option<String>> {
    engine.refresh_shipment(&account_id, &id).await
}

#[tauri::command]
pub async fn delete_shipment(engine: State<'_, Engine>, account_id: String, id: String) -> CommandResult<()> {
    engine.delete_shipment(&account_id, &id).await
}
