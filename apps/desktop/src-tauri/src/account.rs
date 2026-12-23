//! What a mailbox's UwUMail server keeps for the person (masked addresses, the own profile
//! picture, sharing calendars), and contact photos at Microsoft and Google. The engine does the
//! work with the login it holds; these commands only hand it on.

use serde_json::{Map, Value};
use tauri::{AppHandle, State};
use uwumail_core::engine::{ContactMails, ReceiptAccount, ReceiptList, ServerAccountFeatures};
use uwumail_core::jmap_backups::{BackupFilter, BackupPreview, BackupSearch, RestoreOutcome};
use uwumail_core::jmap_masked::{MaskedAddress, MaskedInput, MaskedPatch};
use uwumail_core::jmap_news::{NewsAccount, NewsEmail};
use uwumail_core::jmap_prm::PrmSettings;
use uwumail_core::jmap_profile::{ProfilePatch, ProfilePicture};
use uwumail_core::jmap_receipts::{ReceiptExport, ReceiptFilter, ReceiptPatch};
use uwumail_core::jmap_shipments_manual::Recognized;
use uwumail_core::jmap_space::SpaceAccount;
use uwumail_core::jmap_spam::SpamAccount;
use uwumail_core::jmap_uwudocs::{UwuDocsPatch, UwuDocsStatus};
use uwumail_core::model::{Person, ReportAccount, ReportOverview, SenderGroup};
use uwumail_core::shipments::{IgnoredSender, Shipment, ShipmentAccount};
use uwumail_core::{Engine, Error};

type CommandResult<T> = Result<T, Error>;

/// Per mailbox on a UwUMail server: masked addresses and profile picture, where it has them.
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

/// Whether the mailbox's server is linked with UwUDocs; never the intake token.
#[tauri::command]
pub async fn uwudocs_status(engine: State<'_, Engine>, account_id: String) -> CommandResult<UwuDocsStatus> {
    engine.uwudocs_status(&account_id).await
}

/// Links with a pairing code, changes the address or automatic receipts, or disconnects.
#[tauri::command]
pub async fn set_uwudocs(
    engine: State<'_, Engine>,
    account_id: String,
    patch: UwuDocsPatch,
) -> CommandResult<UwuDocsStatus> {
    engine.set_uwudocs(&account_id, &patch).await
}

/// Files the mail, or one attachment of it (the app's attachment id or the server's blob id), in
/// UwUDocs; `again` sends what went there already once more.
#[tauri::command]
pub async fn send_to_uwudocs(
    engine: State<'_, Engine>,
    message_id: String,
    attachment_id: Option<String>,
    blob_id: Option<String>,
    again: Option<bool>,
) -> CommandResult<()> {
    engine.send_to_uwudocs(&message_id, attachment_id.as_deref(), blob_id.as_deref(), again.unwrap_or(false)).await
}

/// Every mailbox linked with UwUDocs, with its documents where this device is logged in.
#[tauri::command]
pub async fn uwudocs_libraries(engine: State<'_, Engine>) -> CommandResult<Vec<uwumail_core::engine::UwuDocsLibrary>> {
    engine.uwudocs_libraries().await
}

/// Logs in at the mailbox's UwUDocs; only the session is kept, in the keychain.
#[tauri::command]
pub async fn uwudocs_login(
    engine: State<'_, Engine>,
    account_id: String,
    name: String,
    password: String,
) -> CommandResult<()> {
    engine.uwudocs_login(&account_id, &name, &password).await
}

#[tauri::command]
pub async fn uwudocs_logout(engine: State<'_, Engine>, account_id: String) -> CommandResult<()> {
    engine.uwudocs_logout(&account_id).await
}

/// A UwUDocs document in the attachment cache, for the preview.
#[tauri::command]
pub async fn uwudocs_document_file(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    name: String,
) -> CommandResult<uwumail_core::attachments::AttachmentFile> {
    engine.uwudocs_document(&account_id, &id, &name).await
}

/// Saves a UwUDocs document where the person picks; false when cancelled.
#[tauri::command]
pub async fn save_uwudocs_document(
    app: AppHandle,
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    name: String,
) -> CommandResult<bool> {
    let file = engine.uwudocs_document(&account_id, &id, &name).await?;
    crate::platform::save_file(&app, &file).await
}

/// Deletes a document in UwUDocs, for good.
#[tauri::command]
pub async fn delete_uwudocs_document(engine: State<'_, Engine>, account_id: String, id: String) -> CommandResult<()> {
    engine.delete_uwudocs_document(&account_id, &id).await
}

/// Puts a document into these areas by hand; null sorts it automatically again.
#[tauri::command]
pub async fn set_uwudocs_area(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    areas: Option<Vec<String>>,
) -> CommandResult<()> {
    engine.set_uwudocs_area(&account_id, &id, areas).await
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

/// Whether a password mailbox's server signs in with UwUMail (for signing in again that way).
#[tauri::command]
pub async fn uwumail_login_available(engine: State<'_, Engine>, account_id: String) -> CommandResult<bool> {
    engine.uwumail_login_available(&account_id).await
}

/// Signs a mailbox in again with UwUMail: a new app password named `name` replaces its password.
#[tauri::command]
pub async fn uwumail_sign_in_again(
    engine: State<'_, Engine>,
    account_id: String,
    name: String,
) -> CommandResult<uwumail_core::model::Account> {
    engine.uwumail_sign_in_again(&account_id, &name).await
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

/// Per mailbox whether its DMARC/TLS reports go to the report overview, and how many it gets.
#[tauri::command]
pub fn report_accounts(engine: State<'_, Engine>) -> CommandResult<Vec<ReportAccount>> {
    engine.report_accounts()
}

/// Sends `mail:changed` for the mailbox, so lists and folder counts load again.
#[tauri::command]
pub fn set_reports_separate(engine: State<'_, Engine>, account_id: String, separate: bool) -> CommandResult<()> {
    engine.set_reports_separate(&account_id, separate)
}

/// The reports of the last `days` (1..=400); `pending` > 0 while some are still to be read.
#[tauri::command]
pub async fn report_overview(engine: State<'_, Engine>, days: u32) -> CommandResult<ReportOverview> {
    engine.report_overview(days).await
}

/// The sender groups with their rules and unread mail.
#[tauri::command]
pub fn sender_groups(engine: State<'_, Engine>) -> CommandResult<Vec<SenderGroup>> {
    engine.sender_groups()
}

/// Creates (empty id) or changes a group, its rules included; sends `mail:changed`.
#[tauri::command]
pub fn save_sender_group(engine: State<'_, Engine>, group: SenderGroup) -> CommandResult<SenderGroup> {
    engine.save_sender_group(&group)
}

#[tauri::command]
pub fn delete_sender_group(engine: State<'_, Engine>, id: String) -> CommandResult<()> {
    engine.delete_sender_group(&id)
}

/// Puts an address or `@domain` in a group, out of any other one.
#[tauri::command]
pub fn add_group_rule(engine: State<'_, Engine>, group_id: String, rule: String) -> CommandResult<()> {
    engine.add_group_rule(&group_id, &rule)
}

#[tauri::command]
pub fn remove_group_rule(engine: State<'_, Engine>, group_id: String, rule: String) -> CommandResult<()> {
    engine.remove_group_rule(&group_id, &rule)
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
    message_id: Option<String>,
) -> CommandResult<String> {
    engine.create_shipment(&account_id, &carrier, &number, title.as_deref(), message_id.as_deref()).await
}

/// "Als Paket erkennen" for one mail; `learn_sender` also counts the sender's later mail.
#[tauri::command]
pub async fn recognize_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    message_id: String,
    learn_sender: bool,
) -> CommandResult<Recognized> {
    engine.recognize_shipment(&account_id, &message_id, learn_sender).await
}

#[tauri::command]
pub async fn undo_recognize_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    message_id: String,
    forget_sender: bool,
) -> CommandResult<()> {
    engine.undo_recognize_shipment(&account_id, &message_id, forget_sender).await
}

/// The senders whose mail always counts as parcel mail, after taking `remove` off the list.
#[tauri::command]
pub async fn shipment_learned(
    engine: State<'_, Engine>,
    account_id: String,
    remove: Option<Vec<String>>,
) -> CommandResult<Vec<IgnoredSender>> {
    engine.learned_shipment_senders(&account_id, &remove.unwrap_or_default()).await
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

/// Puts parcel `other` into `id`, or takes it back out (`undo`).
#[tauri::command]
pub async fn merge_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    other: String,
    undo: bool,
) -> CommandResult<()> {
    engine.merge_shipment(&account_id, &id, &other, undo).await
}

#[tauri::command]
pub async fn delete_shipment(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    ignore_senders: Option<bool>,
) -> CommandResult<()> {
    engine.delete_shipment(&account_id, &id, ignore_senders.unwrap_or(false)).await
}

/// The senders whose mail makes no parcel, after taking `remove` off the list.
#[tauri::command]
pub async fn shipment_ignored(
    engine: State<'_, Engine>,
    account_id: String,
    remove: Option<Vec<String>>,
) -> CommandResult<Vec<IgnoredSender>> {
    engine.ignored_shipment_senders(&account_id, &remove.unwrap_or_default()).await
}

/// The mailboxes whose UwUMail server keeps receipts, and how.
#[tauri::command]
pub async fn receipt_accounts(engine: State<'_, Engine>) -> CommandResult<Vec<ReceiptAccount>> {
    engine.receipt_accounts().await
}

/// The receipts the filter names (its `emailId` is this device's message id), newest first.
#[tauri::command]
pub async fn receipts(
    engine: State<'_, Engine>,
    account_id: Option<String>,
    filter: ReceiptFilter,
) -> CommandResult<ReceiptList> {
    engine.receipts(account_id.as_deref(), filter).await
}

#[tauri::command]
pub async fn update_receipt(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
    patch: ReceiptPatch,
) -> CommandResult<()> {
    engine.update_receipt(&account_id, &id, &patch).await
}

/// Until when a deleted business receipt waits in the trash; null when it is gone.
#[tauri::command]
pub async fn delete_receipt(
    engine: State<'_, Engine>,
    account_id: String,
    id: String,
) -> CommandResult<Option<String>> {
    engine.delete_receipt(&account_id, &id).await
}

/// A receipt's PDF in the attachment cache, for the preview frame (asset protocol, like attachments).
#[tauri::command]
pub async fn receipt_document_file(
    engine: State<'_, Engine>,
    account_id: String,
    blob_id: String,
    name: String,
) -> CommandResult<uwumail_core::attachments::AttachmentFile> {
    engine.receipt_document(&account_id, &blob_id, &name).await
}

/// Saves a receipt's PDF where the person picks (Downloads on Android); false when cancelled.
#[tauri::command]
pub async fn save_receipt_document(
    app: AppHandle,
    engine: State<'_, Engine>,
    account_id: String,
    blob_id: String,
    name: String,
) -> CommandResult<bool> {
    let file = engine.receipt_document(&account_id, &blob_id, &name).await?;
    crate::platform::save_file(&app, &file).await
}

/// Makes the CSV or ZIP on the server and saves it where the person picks; false when cancelled.
#[tauri::command]
pub async fn export_receipts(
    app: AppHandle,
    engine: State<'_, Engine>,
    account_id: String,
    input: ReceiptExport,
) -> CommandResult<bool> {
    let file = engine.export_receipts(&account_id, &input).await?;
    crate::platform::save_file(&app, &file).await
}

/// Every entry (notes, relationships, plans …) of a contact, newest first.
#[tauri::command]
pub async fn contact_entries(engine: State<'_, Engine>, card_id: String) -> CommandResult<Vec<Value>> {
    engine.contact_entries(&card_id).await
}

/// Adds an entry to the contacts it names; returns its id.
#[tauri::command]
pub async fn create_contact_entry(engine: State<'_, Engine>, entry: Map<String, Value>) -> CommandResult<String> {
    engine.create_contact_entry(entry).await
}

#[tauri::command]
pub async fn update_contact_entry(
    engine: State<'_, Engine>,
    entry_id: String,
    patch: Map<String, Value>,
) -> CommandResult<()> {
    engine.update_contact_entry(&entry_id, patch).await
}

#[tauri::command]
pub async fn destroy_contact_entry(engine: State<'_, Engine>, entry_id: String) -> CommandResult<()> {
    engine.destroy_contact_entry(&entry_id).await
}

/// A page of the mail with a contact, newest first.
#[tauri::command]
pub async fn contact_mails(
    engine: State<'_, Engine>,
    card_id: String,
    position: Option<usize>,
) -> CommandResult<ContactMails> {
    engine.contact_mails(&card_id, position.unwrap_or(0)).await
}

/// Saves a contact as a .vcf where the user picks (Downloads on Android, Files on iOS).
/// Returns false when the user cancelled.
#[tauri::command]
pub async fn export_contact_vcard(app: AppHandle, engine: State<'_, Engine>, card_id: String) -> CommandResult<bool> {
    let file = engine.contact_vcard(&card_id).await?;
    crate::platform::save_file(&app, &file).await
}

/// The calendars a mailbox puts activities and reminders in: `auto`, `off` or a calendar id.
#[tauri::command]
pub async fn prm_settings(engine: State<'_, Engine>, account_id: String) -> CommandResult<PrmSettings> {
    engine.prm_settings(&account_id).await
}

#[tauri::command]
pub async fn set_prm_settings(
    engine: State<'_, Engine>,
    account_id: String,
    settings: PrmSettings,
) -> CommandResult<()> {
    engine.set_prm_settings(&account_id, settings).await
}

/// PRM 2's methods (channels, handles, chats, signals, photo libraries, suggestions, capture) in
/// the mailbox's own account, answered as they came, `error` answers included.
#[tauri::command]
pub async fn prm_call(
    engine: State<'_, Engine>,
    account_id: String,
    calls: Vec<(String, Value)>,
) -> CommandResult<Vec<(String, Value)>> {
    engine.prm_call(&account_id, calls).await
}

/// A chat export (base64, at most 50 MB) for `Prm/importChat`; returns the blob id.
#[tauri::command]
pub async fn prm_upload(
    engine: State<'_, Engine>,
    account_id: String,
    data: String,
    mime_type: String,
) -> CommandResult<String> {
    engine.prm_upload(&account_id, &data, &mime_type).await
}

/// The mailboxes whose UwUMail server has a spam filter the person can look after (their own
/// senders; rules and settings for admins); empty hides the spam filter area.
#[tauri::command]
pub async fn spam_accounts(engine: State<'_, Engine>) -> CommandResult<Vec<SpamAccount>> {
    engine.spam_accounts().await
}

/// The spam filter's JMAP methods (`SenderList/*`; `SpamRule/*`, `SpamSettings/*` for admins) in
/// the mailbox's own account, answered as they came, `error` answers included.
#[tauri::command]
pub async fn spam_call(
    engine: State<'_, Engine>,
    account_id: String,
    calls: Vec<(String, Value)>,
) -> CommandResult<Vec<(String, Value)>> {
    engine.spam_call(&account_id, calls).await
}

/// The mailboxes with News (UwUMail-Server docs/news.md); empty hides the News area.
#[tauri::command]
pub async fn news_accounts(engine: State<'_, Engine>) -> CommandResult<Vec<NewsAccount>> {
    engine.news_accounts().await
}

/// News's JMAP methods (`NewsSource/*`, `NewsCollection/*`, `NewsItem/*` only) in the mailbox's own
/// account; call ids are the positions, for back-references. Answers come back as they came,
/// `error` answers included.
#[tauri::command]
pub async fn news_call(
    engine: State<'_, Engine>,
    account_id: String,
    calls: Vec<(String, Value)>,
) -> CommandResult<Vec<(String, Value)>> {
    engine.news_call(&account_id, calls).await
}

/// A picture of a news item (`/jmap/image/…`) through the server's proxy, as a `data:` address.
#[tauri::command]
pub async fn news_image(engine: State<'_, Engine>, account_id: String, url: String) -> CommandResult<String> {
    engine.news_image(&account_id, &url).await
}

#[derive(serde::Serialize)]
pub struct OpmlImported {
    created: usize,
    failed: usize,
}

/// Subscribes to the feeds of an OPML file (at most 2 MB), as the page's file picker read it
/// (base64). No path: the page would reach any local file with one.
#[tauri::command]
pub async fn news_opml_import(
    engine: State<'_, Engine>,
    account_id: String,
    data: String,
) -> CommandResult<OpmlImported> {
    let (created, failed) = engine.news_opml_import(&account_id, &data).await?;
    Ok(OpmlImported { created, failed })
}

/// Saves the sources as an OPML file; false when the person cancelled.
#[tauri::command]
pub async fn news_opml_export(app: AppHandle, engine: State<'_, Engine>, account_id: String) -> CommandResult<bool> {
    let file = engine.news_opml_export(&account_id).await?;
    crate::platform::save_file(&app, &file).await
}

/// How many days News keeps items (`newsRetentionDays`).
#[tauri::command]
pub async fn news_retention(engine: State<'_, Engine>, account_id: String) -> CommandResult<u64> {
    engine.news_retention(&account_id).await
}

#[tauri::command]
pub async fn set_news_retention(engine: State<'_, Engine>, account_id: String, days: u64) -> CommandResult<()> {
    engine.set_news_retention(&account_id, days).await
}

/// The mailboxes with Space (UwUMail-Server docs/jmap-space.md); empty hides the Space area.
#[tauri::command]
pub async fn space_accounts(engine: State<'_, Engine>) -> CommandResult<Vec<SpaceAccount>> {
    engine.space_accounts().await
}

/// Space's JMAP methods (`SpaceNote/*`, `Journal/*`, `SpaceTask/*`, `Space/capture` only) in the
/// mailbox's own account; answers come back as they came, `error` answers included.
#[tauri::command]
pub async fn space_call(
    engine: State<'_, Engine>,
    account_id: String,
    calls: Vec<(String, Value)>,
) -> CommandResult<Vec<(String, Value)>> {
    engine.space_call(&account_id, calls).await
}

/// Uploads a journal photo (base64 from the page's file picker) into the mailbox's own account;
/// returns the blob id for `Journal/set` `photos`.
#[tauri::command]
pub async fn space_upload(
    engine: State<'_, Engine>,
    account_id: String,
    data: String,
    mime_type: String,
) -> CommandResult<String> {
    engine.space_upload(&account_id, &data, &mime_type).await
}

/// A journal photo of the mailbox as a `data:` URL.
#[tauri::command]
pub async fn space_photo(engine: State<'_, Engine>, account_id: String, blob_id: String) -> CommandResult<String> {
    engine.space_photo(&account_id, &blob_id).await
}

/// The server's id of a mail of the mailbox, for a Space link; null for mail it doesn't have (yet).
#[tauri::command]
pub fn space_email_id(
    engine: State<'_, Engine>,
    account_id: String,
    message_id: String,
) -> CommandResult<Option<String>> {
    engine.space_email_id(&account_id, &message_id)
}

/// A newsletter item's mail as this device's thread and message, or null while it isn't here.
#[tauri::command]
pub async fn news_email(
    engine: State<'_, Engine>,
    account_id: String,
    email_id: String,
) -> CommandResult<Option<NewsEmail>> {
    engine.news_email(&account_id, &email_id)
}
