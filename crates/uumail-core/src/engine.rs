//! The engine ties store, secrets, IMAP and SMTP together and runs one
//! background sync task per account.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex as AsyncMutex, Notify, OwnedMutexGuard, broadcast};
use tokio::task::JoinHandle;

use crate::attachments::{self, AttachmentCache, AttachmentFile};
use crate::error::{Error, ErrorCode, Result};
use crate::imap::{self, ImapSession, Login};
use crate::jmap::Client as JmapClient;
use crate::jmap::StateChange;
use crate::mail_images::MailImages;
use crate::model::*;
use crate::pictures::{PictureLookup, PictureServer, SenderPicture, SenderPictures};
use crate::secrets::{Secret, SecretStore};
use crate::smtp::{self, SmtpAuth, Threading};
use crate::store::{AccountRecord, FolderInfo, FolderRecord, MessageLocation, Store};
use crate::{autoconfig, calendar, contacts, folders, internal_only, mime, oauth};
use crate::{jmap_settings, jmap_sieve, jmap_signatures, jmap_sync, jmap_vacation};

/// A device signature's address for every domain; `@domain` is one for a whole domain.
const ALL_DOMAINS: &str = "*";
const FULL_SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
const IDLE_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// The JMAP type of the shared settings.
const USER_SETTINGS: &str = "UserSettings";
/// JMAP types whose changes are nothing for the mail.
const NOT_MAIL: [&str; 7] =
    [USER_SETTINGS, "Calendar", "CalendarEvent", "ParticipantIdentity", "AddressBook", "ContactCard", "SieveScript"];
/// JMAP servers without push are asked for changes this often.
const JMAP_POLL_EVERY: Duration = Duration::from_secs(60);
/// Server search over IMAP asks at most this many folders per mailbox.
const SEARCH_FOLDERS: usize = 25;
/// The longest "undo send" wait the page may ask for.
const MAX_SEND_DELAY: u64 = 60;
/// JMAP identities are asked for at most this often per account.
const IDENTITIES_EVERY: Duration = Duration::from_secs(10 * 60);
/// How long the composer's signatures wait for one UUMail server's signatures per domain.
const DOMAIN_SIGNATURES_WAIT: Duration = Duration::from_secs(4);
/// Sign-in links waiting to be looked at; more at once only comes from someone flooding the link.
const SIGN_IN_LINK_QUEUE: usize = 8;
/// How long a search that found no CalDAV or CardDAV server keeps the calendar or the contacts from
/// being offered at start. Afterwards they are offered once more, so a server added since is noticed.
const DAV_NONE_REMEMBERED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Whether a search that found no DAV server, at `at` (unix seconds), still counts.
fn dav_none_recent(at: Option<i64>) -> bool {
    at.is_some_and(|at| now_millis() / 1000 - at < DAV_NONE_REMEMBERED.as_secs() as i64)
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub type UrlOpener = Arc<dyn Fn(&str) + Send + Sync>;

pub struct EngineOptions {
    pub data_dir: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
    pub open_url: UrlOpener,
    /// The system's OCR for the text in pictures of mailboxes whose server doesn't read them;
    /// `None` where there is none (Linux).
    pub recognizer: Option<Arc<dyn crate::ocr::TextRecognizer>>,
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Runtime {
    status: AccountStatus,
    wake: Arc<Notify>,
    task: Option<JoinHandle<()>>,
    commands: Arc<AsyncMutex<Option<ImapSession>>>,
}

impl Runtime {
    fn new() -> Self {
        Self {
            status: AccountStatus::Idle,
            wake: Arc::new(Notify::new()),
            task: None,
            commands: Arc::new(AsyncMutex::new(None)),
        }
    }
}

struct Inner {
    store: Store,
    secrets: Arc<dyn SecretStore>,
    http: reqwest::Client,
    events: broadcast::Sender<EngineEvent>,
    open_url: UrlOpener,
    runtime: tokio::runtime::Handle,
    accounts: Mutex<HashMap<String, Runtime>>,
    tokens: AsyncMutex<HashMap<String, (String, Instant)>>,
    attachments: AttachmentCache,
    pictures: SenderPictures,
    mail_images: MailImages,
    /// (account id, path) of folders created by UUMail, with when.
    created_folders: Mutex<HashMap<(String, String), Instant>>,
    /// Signed-in JMAP connections by account id.
    jmap: AsyncMutex<HashMap<String, Arc<JmapClient>>>,
    /// IMAP accounts on a UUMail server, signed in over JMAP only so that server fetches their
    /// pictures. `None` when that didn't work; it isn't tried again while the app runs, so a server
    /// that refuses never sees more than one attempt. Apart from `jmap`, so nothing else takes these
    /// accounts for JMAP ones.
    picture_logins: AsyncMutex<HashMap<String, Option<Arc<JmapClient>>>>,
    /// Mail from the last this many days is kept complete; older mail as
    /// previews. 0 keeps everything.
    offline_days: AtomicU32,
    /// When each JMAP account's identities were last fetched.
    identities_checked: Mutex<HashMap<String, Instant>>,
    /// Per JMAP login, the session state its shared mailboxes were last matched with.
    jmap_shares_seen: Mutex<HashMap<String, String>>,
    /// The app link OAuth providers send the browser back to (Android); loopback when unset.
    oauth_redirect: Mutex<Option<String>>,
    /// The sign-in waiting for that link. It gets every such link and picks its own by `state`.
    pending_sign_in: Mutex<Option<tokio::sync::mpsc::Sender<String>>>,
    /// Where each account's calendars live (JMAP, a CalDAV home, or nowhere).
    calendar_sources: AsyncMutex<HashMap<String, calendar::SourceState>>,
    /// Each account's calendars, with when they were read.
    calendar_lists: Mutex<HashMap<String, (Instant, Vec<calendar::CalendarEntry>)>>,
    /// Where each account's contacts live (JMAP, a CardDAV home, or nowhere).
    contacts_sources: AsyncMutex<HashMap<String, contacts::SourceState>>,
    /// Each account's address books, with when they were read.
    address_book_lists: Mutex<HashMap<String, (Instant, Vec<contacts::BookEntry>)>>,
    /// Each account's contact cards, with when they were read.
    contact_card_lists: Mutex<HashMap<String, (Instant, Vec<contacts::RemoteCard>)>>,
    /// One JMAP sync per account at a time: the sync loop and a push message may both start one.
    sync_locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    /// Push subscriptions are made, answered and renewed one at a time.
    push_lock: AsyncMutex<()>,
    /// When each account's session was last read again to look for a new push key.
    push_key_checked: Mutex<HashMap<String, Instant>>,
    /// Reads the text in pictures on this device (see `ocr`).
    recognizer: Option<Arc<dyn crate::ocr::TextRecognizer>>,
    /// Pictures being read on this device right now, across all mails.
    ocr_permits: Arc<tokio::sync::Semaphore>,
    /// The text in the pictures of the mails read last.
    image_texts: Mutex<crate::ocr::ResultCache>,
    /// The sign-in codes still valid per account, in memory only (see `verification_ops`).
    verification_codes: Mutex<verification_ops::CodeCache>,
    /// The AI assistant's streams and auto-label queue.
    assist: assist_ops::AssistState,
    /// Graph and Google tokens and addresses for calendars and contacts of cloud sign-ins.
    cloud: cloud_ops::CloudState,
    /// One search for shared mailboxes at a time (see `shared_ops`).
    shared_lock: AsyncMutex<()>,
    /// The encrypted local-folders vault (PC only). None until set up / unlocked.
    local_vault: Mutex<Option<uumail_vault::VaultStore>>,
    /// Free local folders: plain .eml files on this device (no license, no password).
    local_plain: std::sync::atomic::AtomicBool,
    /// Directory holding the free local folder .eml files.
    local_mail_dir: PathBuf,
    /// Path of the local vault file (under data_dir).
    vault_path: std::path::PathBuf,
    /// Where shared mailboxes are asked for; a local fake in tests.
    autodiscover_url: Mutex<String>,
    /// Whether accounts sync in the background; tests that must not reach any server switch it off.
    background_sync: std::sync::atomic::AtomicBool,
    /// The outbox task (undo send and send later, see `send_later_ops`).
    send_later: send_later_ops::OutboxState,
    /// Accounts whose server shipments were looked at for notifications since start or since a
    /// push said they changed.
    shipments_checked: Mutex<HashSet<String>>,
    /// One change to the shipments kept on this device at a time.
    shipments_lock: Mutex<()>,
}

enum Credential {
    Password(String),
    Token(String),
}

/// Runs an IMAP command on the account's command connection and reconnects
/// once if the connection turned out to be dead.
macro_rules! with_session {
    ($inner:expr, $account:expr, |$session:ident| $body:expr) => {{
        let mut attempt = 0;
        loop {
            let mut guard = $inner.command_session($account).await?;
            let $session = guard.as_mut().expect("command session is connected");
            match $body.await {
                Ok(value) => break Ok::<_, Error>(value),
                Err(error) if error.code == ErrorCode::ConnectionFailed && attempt == 0 => {
                    *guard = None;
                    attempt += 1;
                }
                Err(error) => {
                    if error.code == ErrorCode::ConnectionFailed {
                        *guard = None;
                    }
                    break Err(error);
                }
            }
        }
    }};
}

mod account_ops;
pub use account_ops::ServerAccountFeatures;
mod assist_ops;
mod birthday_ops;
mod calendar_ops;
mod cloud_ops;
mod contacts_ops;
mod feed_ops;
mod folder_ops;
mod invite_ops;
mod local_ops;
mod login_ops;
mod ocr_ops;
mod photo_ops;
mod price_ops;
mod push_ops;
mod refresh_ops;
pub use refresh_ops::RefreshOutcome;
mod jmap_shared_ops;
mod send_later_ops;
mod shared_ops;
mod shipment_ops;
mod snooze_ops;
mod verification_ops;
pub use snooze_ops::{SNOOZED_FOLDER, SnoozedMessage, UnsnoozeOutcome};

impl Engine {
    /// Must be called inside a Tokio runtime.
    pub fn new(options: EngineOptions) -> Result<Self> {
        std::fs::create_dir_all(&options.data_dir)
            .map_err(|e| Error::internal(format!("Couldn't create the data folder: {e}")))?;
        let store = Store::open(&options.data_dir.join("uumail.db"))?;
        let http = crate::tls::http_client()?
            .user_agent(concat!("UUMail/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| Error::internal(format!("HTTP client setup failed: {e}")))?;
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                secrets: options.secrets,
                http,
                events,
                open_url: options.open_url,
                runtime: tokio::runtime::Handle::current(),
                accounts: Mutex::new(HashMap::new()),
                tokens: AsyncMutex::new(HashMap::new()),
                attachments: AttachmentCache::new(&options.data_dir),
                pictures: SenderPictures::new(&options.data_dir)?,
                mail_images: MailImages::new()?,
                created_folders: Mutex::new(HashMap::new()),
                jmap: AsyncMutex::new(HashMap::new()),
                picture_logins: AsyncMutex::new(HashMap::new()),
                offline_days: AtomicU32::new(0),
                identities_checked: Mutex::new(HashMap::new()),
                jmap_shares_seen: Mutex::new(HashMap::new()),
                oauth_redirect: Mutex::new(None),
                pending_sign_in: Mutex::new(None),
                calendar_sources: AsyncMutex::new(HashMap::new()),
                calendar_lists: Mutex::new(HashMap::new()),
                contacts_sources: AsyncMutex::new(HashMap::new()),
                address_book_lists: Mutex::new(HashMap::new()),
                contact_card_lists: Mutex::new(HashMap::new()),
                sync_locks: Mutex::new(HashMap::new()),
                push_lock: AsyncMutex::new(()),
                push_key_checked: Mutex::new(HashMap::new()),
                recognizer: options.recognizer,
                ocr_permits: Arc::new(tokio::sync::Semaphore::new(crate::ocr::PARALLEL)),
                image_texts: Mutex::new(crate::ocr::ResultCache::default()),
                verification_codes: Mutex::new(verification_ops::CodeCache::default()),
                assist: assist_ops::AssistState::new(),
                cloud: cloud_ops::CloudState::default(),
                shared_lock: AsyncMutex::new(()),
                local_vault: Mutex::new(None),
                local_plain: std::sync::atomic::AtomicBool::new(false),
                local_mail_dir: options.data_dir.join("local-mail"),
                vault_path: options.data_dir.join("local-vault.uumailvault"),
                autodiscover_url: Mutex::new(crate::shared::AUTODISCOVER_URL.to_string()),
                background_sync: std::sync::atomic::AtomicBool::new(true),
                send_later: Default::default(),
                shipments_checked: Mutex::default(),
                shipments_lock: Mutex::default(),
            }),
        })
    }

    /// Signs in through an app link instead of a loopback listener, for platforms where the
    /// app may pause while the browser is in front (Android: `app.uumail://oauth`).
    pub fn use_oauth_app_link(&self, uri: &str) {
        *self.inner.oauth_redirect.lock().unwrap() = Some(uri.to_string());
    }

    /// Hands the URL the app was opened with to the waiting sign-in. Returns false when it isn't
    /// the sign-in link or nothing is waiting. Any app or web page can open the link, so the
    /// sign-in keeps waiting until a link with its own `state` arrives (see `oauth::sign_in`).
    pub fn finish_sign_in(&self, url: &str) -> bool {
        let expected = self.inner.oauth_redirect.lock().unwrap().clone();
        if !expected.is_some_and(|uri| url.starts_with(&format!("{uri}?"))) {
            return false;
        }
        match self.inner.pending_sign_in.lock().unwrap().as_ref() {
            // A full queue means someone is flooding the link; the real one comes with the browser.
            Some(waiting) => waiting.try_send(url.to_string()).is_ok(),
            None => false,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    /// Starts background sync for every saved account, and sends what was
    /// still waiting in the outbox when UUMail last stopped.
    pub fn start(&self) -> Result<()> {
        // Free local folders are on from the moment they were set up, not only while the
        // settings page is open: the local account row in the store is its memory.
        if self.inner.store.local_account()?.is_some() {
            self.inner.local_plain.store(true, Ordering::Relaxed);
        }
        assist_ops::start_auto_labels(self.clone());
        // Shared mailboxes added by hand before they could be nested go under their account.
        self.nest_shared_mailboxes();
        shared_ops::start_shared_search(self.clone());
        for account in self.inner.store.accounts()? {
            self.inner.spawn_sync(&account.id);
        }
        // Also what was due while UUMail was closed: it goes now.
        self.run_outbox();
        Ok(())
    }

    /// Every mailbox, each shared mailbox right after the account it is opened with.
    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let links = self.inner.store.account_links()?;
        let records = shared_ops::nested_order(self.inner.store.accounts()?, &links);
        let accounts = self.inner.accounts.lock().unwrap();
        let mut list: Vec<Account> = records
            .into_iter()
            .map(|record| {
                let link = links.get(&record.id).cloned().unwrap_or_default();
                let shared_search = shared_ops::shared_search_of(&record, &link);
                let status = accounts.get(&record.id).map(|r| r.status.clone()).unwrap_or(AccountStatus::Idle);
                let mut protocols = Vec::new();
                if !record.imap.host.is_empty() && !record.smtp.host.is_empty() {
                    protocols.push(Protocol::Imap);
                }
                if trusted_jmap_url(&record).is_some() && record.auth == AuthKind::Password {
                    protocols.push(Protocol::Jmap);
                }
                // A shared mailbox of a JMAP login is only there over JMAP.
                if link.jmap_account_id.is_some() {
                    protocols = vec![Protocol::Jmap];
                }
                Account {
                    id: record.id,
                    name: record.name,
                    email: record.email,
                    display_name: record.display_name,
                    color: record.color,
                    auth: record.auth,
                    status,
                    protocol: record.protocol,
                    protocols,
                    server_shared: link.jmap_account_id.is_some(),
                    read_only: link.jmap_account_id.is_some() && link.read_only,
                    parent_id: link.parent_id.filter(|parent| links.contains_key(parent)),
                    shared_search,
                }
            })
            .collect();
        // The local folders pseudo-account is hidden from Store::accounts() so no
        // sync/push loop sees it; surface it here only when the vault is ready.
        if self.local_folders_ready()
            && let Some(local) = self.inner.store.local_account()?
        {
            list.push(Account {
                id: local.id,
                name: local.name,
                email: local.email,
                display_name: local.display_name,
                color: local.color,
                auth: local.auth,
                status: AccountStatus::Idle,
                protocol: local.protocol,
                protocols: Vec::new(),
                server_shared: false,
                read_only: false,
                parent_id: None,
                shared_search: None,
            });
        }
        Ok(list)
    }

    /// Every address UUMail can send from: each mailbox's own, then its aliases.
    pub fn list_identities(&self) -> Result<Vec<Identity>> {
        let mut identities: Vec<Identity> = self
            .inner
            .store
            .accounts()?
            .into_iter()
            .map(|account| Identity {
                id: account.id.clone(),
                account_id: account.id,
                email: account.email,
                name: account.display_name,
                primary: true,
                from_server: false,
            })
            .collect();
        // Each mailbox's aliases right after its own address.
        let aliases = self.inner.store.identities()?;
        let mut grouped = Vec::with_capacity(identities.len() + aliases.len());
        for own in identities.drain(..) {
            let account_id = own.account_id.clone();
            grouped.push(own);
            grouped.extend(aliases.iter().filter(|alias| alias.account_id == account_id).cloned());
        }
        Ok(grouped)
    }

    /// Adds an alias typed in by hand; whether the server accepts it shows when sending.
    pub fn add_identity(&self, account_id: &str, email: &str, name: &str) -> Result<Identity> {
        let account = self.inner.store.account(account_id)?;
        let email = email.trim();
        email
            .parse::<lettre::Address>()
            .map_err(|_| Error::invalid(format!("\"{email}\" isn't a valid email address.")))?;
        if email.eq_ignore_ascii_case(&account.email) {
            return Err(Error::invalid("That's already this mailbox's own address."));
        }
        let name = name.trim();
        let id = self
            .inner
            .store
            .insert_identity(&account.id, email, name)?
            .ok_or_else(|| Error::invalid("This address is already set up."))?;
        Ok(Identity {
            id,
            account_id: account.id,
            email: email.to_string(),
            name: name.to_string(),
            primary: false,
            from_server: false,
        })
    }

    /// The name shown with an address; for a mailbox's own address that's its display name.
    pub fn rename_identity(&self, identity_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if self.inner.store.accounts()?.iter().any(|a| a.id == identity_id) {
            return self.inner.store.set_account_display_name(identity_id, name);
        }
        if !self.inner.store.rename_identity(identity_id, name)? {
            return Err(Error::not_found("This address no longer exists."));
        }
        Ok(())
    }

    pub fn remove_identity(&self, identity_id: &str) -> Result<()> {
        if !self.inner.store.delete_identity(identity_id)? {
            return Err(Error::invalid("Addresses from the mail server are managed there."));
        }
        Ok(())
    }

    pub fn list_signatures(&self) -> Result<Vec<Signature>> {
        self.inner.store.signatures()
    }

    /// Adds or updates a signature for one of the sender addresses.
    pub fn save_signature(&self, mut signature: Signature) -> Result<Signature> {
        const MAX_SIGNATURE: usize = 1024 * 1024;
        if signature.html.len() > MAX_SIGNATURE {
            return Err(Error::invalid("This signature is too big. Try a smaller picture."));
        }
        let email = signature.email.trim().to_string();
        let identities = self.list_identities()?;
        signature.email = if email == ALL_DOMAINS {
            // The signature of every domain without one of its own (lib/localSignatures).
            email
        } else if let Some(domain) = email.strip_prefix('@') {
            // The signature of all addresses of a domain that have none of their own.
            let domain = domain.to_ascii_lowercase();
            let known = identities.iter().any(|identity| {
                identity.email.rsplit_once('@').is_some_and(|(_, own)| own.eq_ignore_ascii_case(&domain))
            });
            if !known {
                return Err(Error::invalid("None of your sender addresses is on this domain."));
            }
            format!("@{domain}")
        } else {
            identities
                .into_iter()
                .find(|identity| identity.email.eq_ignore_ascii_case(&email))
                .ok_or_else(|| Error::invalid("This sender address isn't set up."))?
                .email
        };
        signature.name = signature.name.trim().to_string();
        if signature.id.is_empty() {
            signature.id = uuid::Uuid::new_v4().to_string();
        }
        self.inner.store.save_signature(&signature)?;
        Ok(signature)
    }

    /// Stores a signature that came from the settings sync, as it came: its address may not be
    /// set up on this device (yet). The page has cleaned its HTML already.
    pub fn put_synced_signature(&self, mut signature: Signature) -> Result<Signature> {
        const MAX_SIGNATURE: usize = 1024 * 1024;
        let valid_id = (1..=64).contains(&signature.id.len())
            && signature.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !valid_id {
            return Err(Error::invalid("This signature id makes no sense."));
        }
        if signature.html.len() > MAX_SIGNATURE {
            return Err(Error::invalid("This signature is too big. Try a smaller picture."));
        }
        signature.email = signature.email.trim().to_string();
        signature.name = signature.name.trim().chars().take(100).collect();
        self.inner.store.save_signature(&signature)?;
        Ok(signature)
    }

    pub fn delete_signature(&self, signature_id: &str) -> Result<()> {
        if !self.inner.store.delete_signature(signature_id)? {
            return Err(Error::not_found("This signature no longer exists."));
        }
        Ok(())
    }

    /// The From address for a message: the chosen identity of the account, or its own address.
    fn sender_for(&self, account: &AccountRecord, from_email: Option<&str>) -> Result<Address> {
        let Some(email) = from_email.filter(|email| !email.eq_ignore_ascii_case(&account.email)) else {
            return Ok(sender(account));
        };
        let identity = self
            .inner
            .store
            .identities()?
            .into_iter()
            .find(|i| i.account_id == account.id && i.email.eq_ignore_ascii_case(email))
            .ok_or_else(|| Error::invalid("This sender address isn't set up for this mailbox."))?;
        let name = Some(identity.name).filter(|n| !n.is_empty()).or_else(|| Some(account.display_name.clone()));
        Ok(Address { name: name.filter(|n| !n.is_empty()), email: identity.email })
    }

    pub async fn discover_settings(&self, email: &str) -> Result<DiscoveredSettings> {
        autoconfig::discover(&self.inner.http, email).await
    }

    /// The page an administrator opens to allow UUMail for a whole company,
    /// for a mailbox whose sign-in ended in [`ErrorCode::AdminConsentRequired`].
    ///
    /// [`ErrorCode::AdminConsentRequired`]: crate::error::ErrorCode::AdminConsentRequired
    pub fn microsoft_admin_consent_url(&self, email: &str) -> Result<String> {
        let (_, domain) = autoconfig::split_email(email)?;
        oauth::admin_consent_url(&domain)
    }

    pub async fn add_account(&self, new: NewAccount) -> Result<Account> {
        autoconfig::split_email(&new.email)?;
        let jmap_url = new.jmap_url.as_deref().map(str::trim).filter(|url| !url.is_empty()).map(String::from);
        let wants_jmap = new.protocol == Protocol::Jmap && new.auth == AuthKind::Password;
        let has_imap = !new.imap.host.trim().is_empty() && !new.smtp.host.trim().is_empty();
        if wants_jmap && jmap_url.is_none() {
            return Err(Error::invalid("The JMAP address is missing."));
        }
        if !wants_jmap && !has_imap {
            return Err(Error::invalid("Server addresses are missing."));
        }
        if self.inner.store.accounts()?.iter().any(|a| a.email.eq_ignore_ascii_case(new.email.trim())) {
            return Err(Error::invalid("This mailbox is already in UUMail."));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let mut record = AccountRecord {
            id: id.clone(),
            name: login_ops::account_name(new.account_name.as_deref().unwrap_or_default())?
                .unwrap_or_else(|| new.email.trim().to_string()),
            email: new.email.trim().to_string(),
            display_name: new.display_name.trim().to_string(),
            color: new.color,
            auth: new.auth,
            username: new.username.trim().to_string(),
            imap: new.imap.clone(),
            smtp: new.smtp.clone(),
            protocol: if wants_jmap { Protocol::Jmap } else { Protocol::Imap },
            jmap_url: jmap_url.clone().filter(|_| new.auth == AuthKind::Password),
        };

        // The Microsoft token of the sign-in, which tells whose it is.
        let mut signed_in = None;
        let secret = match new.auth {
            AuthKind::Password => {
                let uumail_login = new.app_password_name.as_deref().map(str::trim).filter(|name| !name.is_empty());
                let password = match (uumail_login, &jmap_url) {
                    // Signing in with UUMail: the server makes an app password for this device.
                    (Some(name), Some(url)) => {
                        let made = self.uumail_app_password(url, &record.email, name).await?;
                        record.username = made.username.trim().to_string();
                        made.password
                    }
                    (Some(_), None) => return Err(Error::invalid("The JMAP address is missing.")),
                    (None, _) => new
                        .password
                        .clone()
                        .filter(|p| !p.is_empty())
                        .ok_or_else(|| Error::invalid("Enter your password."))?,
                };
                let check_imap = async |record: &AccountRecord| -> Result<()> {
                    let mut session =
                        imap::login(&record.imap, Login::Password { username: &record.username, password: &password })
                            .await?;
                    let _ = session.logout().await;
                    Ok(())
                };
                match (wants_jmap, &jmap_url) {
                    (true, Some(url)) => {
                        match JmapClient::connect(&self.inner.http, url, &record.username, &password).await {
                            Ok(client) => {
                                self.inner.jmap.lock().await.insert(id.clone(), Arc::new(client));
                            }
                            // Something that only looked like JMAP: use IMAP when that works.
                            Err(error) if has_imap => {
                                tracing::warn!("JMAP sign-in failed, trying IMAP: {error}");
                                record.protocol = Protocol::Imap;
                                if check_imap(&record).await.is_err() {
                                    return Err(error);
                                }
                                record.jmap_url = None;
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    _ => check_imap(&record).await?,
                }
                Secret::Password { password }
            }
            AuthKind::Microsoft | AuthKind::Google => {
                let provider =
                    if new.auth == AuthKind::Microsoft { OAuthProvider::Microsoft } else { OAuthProvider::Google };
                // Before the browser opens: the token must not be able to go anywhere else.
                autoconfig::check_oauth_servers(provider, &[&record.imap, &record.smtp])?;
                // Whose sign-in page to show: the mailbox owner, or the person who has
                // access to a shared mailbox.
                let sign_in_as =
                    new.sign_in_as.as_deref().map(str::trim).filter(|a| !a.is_empty()).unwrap_or(&record.email);
                let tokens = self.browser_sign_in(provider, sign_in_as).await?;
                let refresh_token = tokens
                    .refresh_token
                    .clone()
                    .ok_or_else(|| Error::auth("The provider didn't allow offline access. Please try again."))?;
                let mut session = imap::login(
                    &record.imap,
                    Login::OAuth {
                        username: oauth_mailbox(&record.username, &record.email),
                        access_token: &tokens.access_token,
                    },
                )
                .await?;
                let _ = session.logout().await;
                if provider == OAuthProvider::Microsoft {
                    signed_in = Some(tokens.access_token.clone());
                }
                self.inner
                    .tokens
                    .lock()
                    .await
                    .insert(id.clone(), (tokens.access_token, Instant::now() + tokens.expires_in));
                Secret::OAuth { refresh_token, microsoft_app: tokens.app }
            }
        };

        self.inner.secrets.set(&id, &secret)?;
        if let Err(error) = self.inner.store.insert_account(&record) {
            let _ = self.inner.secrets.delete(&id);
            return Err(error);
        }
        if let Some(token) = signed_in {
            self.after_microsoft_sign_in(&record, &token);
        }
        self.inner.spawn_sync(&id);
        self.inner.emit(EngineEvent::MailChanged { account_id: id.clone() });
        self.inner.emit(EngineEvent::PushChanged { reregister: record.protocol == Protocol::Jmap });
        self.list_accounts()?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| Error::internal("The new mailbox disappeared."))
    }

    /// Replaces the password of one mailbox after the server accepted it. Nothing is written
    /// until a real sign-in succeeded, so a typo can never lock the person out of their mail.
    pub async fn set_account_password(&self, account_id: &str, password: &str) -> Result<Account> {
        let password = password.trim();
        if password.is_empty() {
            return Err(Error::invalid("Enter the new password."));
        }
        let record = self.inner.store.account(account_id)?;
        if record.auth != AuthKind::Password {
            return Err(Error::invalid("This mailbox signs in with a provider, not a password."));
        }
        // JMAP when the mailbox uses it, IMAP otherwise. Both are the same checks add_account
        // makes, so a new password is known to work before it replaces the old one.
        if record.protocol == Protocol::Jmap {
            if let Some(url) = record.jmap_url.as_deref() {
                let client = JmapClient::connect(&self.inner.http, url, &record.username, password).await?;
                self.inner.jmap.lock().await.insert(account_id.to_string(), Arc::new(client));
            } else {
                return Err(Error::invalid("The JMAP address is missing."));
            }
        } else {
            let mut session =
                imap::login(&record.imap, Login::Password { username: &record.username, password }).await?;
            let _ = session.logout().await;
        }
        // Accepted: only now replace the secret.
        self.inner.secrets.set(account_id, &Secret::Password { password: password.to_string() })?;
        // A rejected password left the sync task with a dead connection; drop it so the next sync
        // signs in afresh with the new one.
        // Take what is needed out of the lock before awaiting: holding a std mutex across an
        // await would block the other accounts' sync tasks.
        let old_session = {
            let mut accounts = self.inner.accounts.lock().unwrap();
            accounts.get_mut(account_id).and_then(|runtime| {
                if let Some(task) = runtime.task.take() {
                    task.abort();
                }
                runtime.commands.clone().try_lock_owned().ok()?.take()
            })
        };
        if let Some(mut session) = old_session {
            let _ = session.logout().await;
        }
        self.inner.jmap.lock().await.remove(account_id);
        self.inner.set_status(account_id, AccountStatus::Idle);
        self.inner.spawn_sync(account_id);
        self.inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        self.list_accounts()?
            .into_iter()
            .find(|account| account.id == account_id)
            .ok_or_else(|| Error::not_found("This mailbox is no longer here."))
    }

    /// Removes a mailbox, and with it the shared mailboxes opened with its sign-in.
    pub async fn remove_account(&self, account_id: &str) -> Result<()> {
        self.remove_account_with(account_id, false).await
    }

    /// Removes one mailbox and nothing else.
    async fn remove_one_account(&self, account_id: &str) -> Result<()> {
        self.stop_push_briefly(account_id).await;
        let runtime = self.inner.accounts.lock().unwrap().remove(account_id);
        if let Some(runtime) = runtime {
            if let Some(task) = runtime.task {
                task.abort();
            }
            if let Some(mut session) = runtime.commands.lock().await.take() {
                let _ = session.logout().await;
            }
        }
        self.inner.tokens.lock().await.remove(account_id);
        self.inner.jmap.lock().await.remove(account_id);
        self.inner.calendar_sources.lock().await.remove(account_id);
        self.inner.calendar_lists.lock().unwrap().remove(account_id);
        self.inner.forget_verification_codes(account_id);
        self.inner.forget_cloud(account_id).await;
        self.remove_cached_attachments(account_id)?;
        self.inner.store.delete_account(account_id)?;
        self.inner.secrets.delete(account_id)?;
        self.inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        self.inner.emit(EngineEvent::PushChanged { reregister: true });
        self.inner.emit(EngineEvent::AccountsChanged {});
        Ok(())
    }

    /// Asks the server to stop pushing for an account that goes away or leaves JMAP. The server
    /// would keep the subscription until it ends otherwise; a server that doesn't answer quickly
    /// isn't waited for.
    async fn stop_push_briefly(&self, account_id: &str) {
        if self.inner.push_record(account_id).is_none() {
            return;
        }
        match tokio::time::timeout(Duration::from_secs(5), self.push_unsubscribe(account_id)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::info!("Couldn't end the push subscription of {account_id}: {error}"),
            Err(_) => tracing::info!("The server took too long to end the push subscription of {account_id}"),
        }
    }

    /// Attachment files stay on disk after their mail is gone from the database, so they go first.
    fn remove_cached_attachments(&self, account_id: &str) -> Result<()> {
        for message_id in self.inner.store.account_message_ids(account_id)? {
            self.inner.attachments.remove_message(&message_id);
        }
        Ok(())
    }

    /// Switches an account between IMAP/SMTP and JMAP. The local cache is
    /// rebuilt, because the two protocols identify messages differently.
    pub async fn set_protocol(&self, account_id: &str, protocol: Protocol) -> Result<Account> {
        let account = self.inner.store.account(account_id)?;
        let available = self.list_accounts()?.into_iter().find(|a| a.id == account_id).map(|a| a.protocols);
        if !available.is_some_and(|protocols| protocols.contains(&protocol)) {
            return Err(Error::invalid("This mailbox can't use that protocol."));
        }
        if account.protocol != protocol {
            // Shared mailboxes of a JMAP login are only there over JMAP.
            if protocol != Protocol::Jmap {
                for child in self.inner.store.shared_children(account_id)? {
                    if self.inner.jmap_share_of(&child).is_some() {
                        self.remove_one_account(&child).await?;
                    }
                }
            }
            self.stop_push_briefly(account_id).await;
            if protocol == Protocol::Jmap {
                let url = account.jmap_url.as_deref().unwrap_or_default();
                let Secret::Password { password } = self.inner.secrets.get(account_id)? else {
                    return Err(Error::invalid("This mailbox can't use that protocol."));
                };
                let client = JmapClient::connect(&self.inner.http, url, &account.username, &password).await?;
                self.inner.jmap.lock().await.insert(account_id.to_string(), Arc::new(client));
            }
            let runtime = self.inner.accounts.lock().unwrap().remove(account_id);
            if let Some(runtime) = runtime {
                if let Some(task) = runtime.task {
                    task.abort();
                }
                if let Some(mut session) = runtime.commands.lock().await.take() {
                    let _ = session.logout().await;
                }
            }
            self.remove_cached_attachments(account_id)?;
            self.inner.store.clear_account_mail(account_id)?;
            self.inner.store.set_account_protocol(account_id, protocol)?;
            self.inner.spawn_sync(account_id);
            self.inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
            self.inner.emit(EngineEvent::PushChanged { reregister: true });
        }
        self.list_accounts()?
            .into_iter()
            .find(|a| a.id == account_id)
            .ok_or_else(|| Error::not_found("This mailbox no longer exists."))
    }

    pub fn sync_now(&self, account_id: Option<&str>) {
        let accounts = self.inner.accounts.lock().unwrap();
        for (id, runtime) in accounts.iter() {
            if account_id.is_none_or(|wanted| wanted == id) {
                runtime.wake.notify_one();
            }
        }
    }

    /// Drop this mailbox's local mail cache and fetch everything again from the server.
    ///
    /// Useful when a server was rebuilt: old rows then point at ids/blobs the server no longer has,
    /// and an incremental sync won't fix them. The account, its password and its settings stay.
    pub async fn resync_account(&self, account_id: &str) -> Result<()> {
        if self.inner.store.account(account_id).is_err() {
            return Err(Error::not_found("This mailbox no longer exists."));
        }
        self.stop_push_briefly(account_id).await;
        let runtime = self.inner.accounts.lock().unwrap().remove(account_id);
        if let Some(runtime) = runtime {
            if let Some(task) = runtime.task {
                task.abort();
            }
            if let Ok(mut session) = runtime.commands.try_lock()
                && let Some(mut session) = session.take()
            {
                tokio::task::spawn(async move { session.logout().await });
            }
        }
        self.remove_cached_attachments(account_id)?;
        self.inner.store.clear_account_mail(account_id)?;
        self.inner.spawn_sync(account_id);
        self.inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        // stop_push_briefly() removed the server-side subscription; register a fresh one.
        self.inner.emit(EngineEvent::PushChanged { reregister: true });
        Ok(())
    }

    pub fn list_folders(&self, account_id: Option<&str>) -> Result<Vec<Folder>> {
        self.inner.store.folders(account_id)
    }

    pub fn list_threads(&self, query: &ThreadQuery) -> Result<ThreadPage> {
        self.inner.store.list_threads(query)
    }

    /// Per label, how much mail outside trash and junk carries it; unread of that.
    pub fn label_counts(&self, labels: &[LabelRef]) -> Result<Vec<LabelCount>> {
        self.inner.store.label_counts(labels)
    }

    /// Keeps mail from the last `days` complete and older mail as previews
    /// (sender, subject, preview; the body loads when opened). `None` keeps
    /// everything. Bodies already stored that are now too old are dropped.
    pub fn set_offline_days(&self, days: Option<u32>) -> Result<()> {
        self.inner.offline_days.store(days.unwrap_or(0), Ordering::Relaxed);
        if let Some(cutoff) = self.inner.full_after() {
            self.inner.store.forget_bodies_before(cutoff)?;
        }
        Ok(())
    }

    /// Searches on the servers for `query.search`, also in mail that was never
    /// downloaded, which then joins the local store as previews. Looks in the
    /// view's folder, or everywhere but trash and junk for unified views, and
    /// only in the query's mailboxes when it names some.
    pub async fn search_server(&self, query: &ThreadQuery) -> Result<ThreadPage> {
        let search = crate::search_query::SearchQuery::parse(query.search.as_deref().unwrap_or_default());
        if search.is_empty() {
            return Err(Error::invalid("Enter something to search for."));
        }
        let text = &search;
        let mut found = Vec::new();
        for account in self.inner.store.accounts()? {
            if query.account_ids.as_ref().is_some_and(|ids| !ids.contains(&account.id)) {
                continue;
            }
            let folder_view = match &query.view {
                MailboxView::Folder { account_id, folder_id } if *account_id == account.id => Some(folder_id.clone()),
                MailboxView::Folder { .. } => continue,
                MailboxView::Label { account_ids, .. } if !account_ids.contains(&account.id) => continue,
                MailboxView::Unified { .. } | MailboxView::Label { .. } => None,
            };
            let result = if account.protocol == Protocol::Jmap {
                self.search_jmap(&account.id, text, folder_view.as_deref()).await
            } else {
                self.search_imap(&account.id, text, folder_view.as_deref()).await
            };
            match result {
                Ok(ids) => found.extend(ids),
                // One unreachable mailbox shouldn't hide the others' results.
                Err(error) => tracing::warn!("Server search in {} failed: {error}", account.email),
            }
        }
        self.inner.store.list_threads_of(query, &found)
    }

    async fn search_jmap(
        &self,
        account_id: &str,
        text: &crate::search_query::SearchQuery,
        folder_id: Option<&str>,
    ) -> Result<Vec<String>> {
        let client = self.inner.jmap_client(account_id).await?;
        let mailbox = match folder_id {
            Some(id) => Some(self.inner.store.folder(id)?.path),
            None => None,
        };
        jmap_sync::search(&client, &self.inner.store, account_id, text, mailbox.as_deref()).await
    }

    async fn search_imap(
        &self,
        account_id: &str,
        text: &crate::search_query::SearchQuery,
        folder_id: Option<&str>,
    ) -> Result<Vec<String>> {
        let folders: Vec<FolderRecord> = match folder_id {
            Some(id) => vec![self.inner.store.folder(id)?],
            None => self
                .inner
                .store
                .folder_records(account_id)?
                .into_iter()
                .filter(|f| f.selectable && !matches!(f.role, Some(FolderRole::Trash | FolderRole::Junk)))
                .take(SEARCH_FOLDERS)
                .collect(),
        };
        let mut ids = Vec::new();
        for folder in &folders {
            ids.extend(with_session!(self.inner, account_id, |session| imap::search_folder(
                session,
                &self.inner.store,
                folder,
                text
            ))?);
        }
        Ok(ids)
    }

    /// Loads a conversation and downloads bodies that were synced headers-only.
    pub async fn get_thread(&self, thread_id: &str, conversations: bool) -> Result<ThreadDetail> {
        let detail = self.inner.store.get_thread(thread_id, conversations)?;
        let missing: Vec<String> = detail
            .messages
            .iter()
            .filter(|m| !self.inner.store.has_body(&m.id).unwrap_or(true))
            .map(|m| m.id.clone())
            .collect();
        // Mail stored before winmail.dat was read lists the TNEF part itself: read once more, when
        // the server can be reached.
        let stale: Vec<String> = detail
            .messages
            .iter()
            .filter(|m| !missing.contains(&m.id) && m.attachments.iter().any(is_tnef_file))
            .filter(|m| reread_tnef().lock().unwrap().insert(m.id.clone()))
            .map(|m| m.id.clone())
            .collect();
        if missing.is_empty() && stale.is_empty() {
            return Ok(detail);
        }
        let wanted: Vec<String> = missing.iter().chain(&stale).cloned().collect();
        for location in self.inner.store.locations(&wanted)? {
            let raw = self.inner.raw_message(&location).await;
            let raw = match raw {
                Ok(raw) => raw,
                Err(error) if stale.contains(&location.id) => {
                    tracing::debug!("Couldn't read a winmail.dat mail again: {error}");
                    continue;
                }
                Err(error) => return Err(error),
            };
            // Attachments extracted from an earlier reading may be numbered differently.
            self.inner.attachments.remove_message(&location.id);
            self.inner.store.set_body(&location.id, &mime::parse(&raw))?;
        }
        self.inner.store.get_thread(thread_id, conversations)
    }

    pub async fn set_flags(&self, message_ids: &[String], change: FlagChange) -> Result<()> {
        let mut locations = self.inner.store.locations(message_ids)?;
        self.inner.refuse_read_only(&locations)?;
        let before = self.inner.store.flag_state(message_ids)?;
        self.inner.store.apply_flag_change(message_ids, change)?;
        self.inner.emit_changed(&locations);
        // Local mail has no server: mirror the flag change into the vault index and
        // keep it out of the JMAP/IMAP push loops below.
        let local_ids: Vec<String> =
            locations.iter().filter(|l| crate::local::is_local(&l.account_id)).map(|l| l.id.clone()).collect();
        if !local_ids.is_empty() {
            let mut guard = self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
            if !self.inner.local_plain.load(Ordering::Relaxed)
                && let Some(store) = guard.as_mut()
            {
                for id in &local_ids {
                    if let Some(seen) = change.seen {
                        let _ = store.index().execute(
                            "UPDATE messages SET seen=? WHERE source_id=? OR id=?",
                            rusqlite::params![seen as i32, id, id],
                        );
                    }
                    if let Some(flagged) = change.flagged {
                        let _ = store.index().execute(
                            "UPDATE messages SET flagged=? WHERE source_id=? OR id=?",
                            rusqlite::params![flagged as i32, id, id],
                        );
                    }
                }
                let _ = store.save();
            }
            locations.retain(|l| !crate::local::is_local(&l.account_id));
        }
        let mut pushed: HashSet<String> = HashSet::new();
        let result: Result<()> = async {
            self.inner.resolve_placeholders(&mut locations).await?;
            for (account_id, remote_ids) in group_remote(&locations) {
                let keywords: Vec<(&str, bool)> = [("$seen", change.seen), ("$flagged", change.flagged)]
                    .into_iter()
                    .filter_map(|(keyword, value)| value.map(|on| (keyword, on)))
                    .collect();
                let client = self.inner.jmap_client(&account_id).await?;
                jmap_sync::set_keywords(&client, &remote_ids, &keywords).await?;
                pushed.extend(
                    locations
                        .iter()
                        .filter(|l| l.account_id == account_id && l.remote_id.is_some())
                        .map(|l| l.id.clone()),
                );
            }
            for ((account_id, path), uids) in group_by_folder(&locations) {
                if let Some(seen) = change.seen {
                    let op = if seen { "+FLAGS.SILENT (\\Seen)" } else { "-FLAGS.SILENT (\\Seen)" };
                    with_session!(self.inner, &account_id, |session| imap::store_flags(session, &path, &uids, op))?;
                }
                if let Some(flagged) = change.flagged {
                    let op = if flagged { "+FLAGS.SILENT (\\Flagged)" } else { "-FLAGS.SILENT (\\Flagged)" };
                    with_session!(self.inner, &account_id, |session| imap::store_flags(session, &path, &uids, op))?;
                }
                pushed.extend(
                    locations
                        .iter()
                        .filter(|l| l.account_id == account_id && l.remote_id.is_none() && l.folder_path == path)
                        .map(|l| l.id.clone()),
                );
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            // Set back what no server took, so the change neither reverts later nor diverges unnoticed.
            let mut back: HashMap<(Option<bool>, Option<bool>), Vec<String>> = HashMap::new();
            for (id, old) in before.into_iter().filter(|(id, _)| !pushed.contains(id)) {
                back.entry((old.seen, old.flagged)).or_default().push(id);
            }
            for ((seen, flagged), ids) in back {
                self.inner.store.apply_flag_change(&ids, FlagChange { seen, flagged })?;
            }
            self.inner.emit_changed(&locations);
            return Err(error);
        }
        Ok(())
    }

    /// Marks every unread mail of a view or mailbox as read, on the servers too. Shared mailboxes
    /// that may only be read are left as they are. Returns the marked ids, for undoing.
    pub async fn mark_all_read(&self, scope: &MarkReadScope) -> Result<Vec<String>> {
        let unread = self.inner.store.unread_ids(scope)?;
        if unread.is_empty() {
            return Ok(unread);
        }
        let mut writable = HashMap::new();
        let mut ids = Vec::with_capacity(unread.len());
        for location in self.inner.store.locations(&unread)? {
            let ok = *writable
                .entry(location.account_id.clone())
                .or_insert_with(|| self.inner.refuse_read_only_account(&location.account_id).is_ok());
            if ok {
                ids.push(location.id);
            }
        }
        self.set_flags(&ids, FlagChange { seen: Some(true), flagged: None }).await?;
        Ok(ids)
    }

    /// Moves mail into the archive. Returns what moved and from where, for undoing.
    pub async fn archive(&self, message_ids: &[String]) -> Result<Vec<MovedMessage>> {
        self.inner.move_to(message_ids, MoveTarget::Role(FolderRole::Archive)).await
    }

    /// Moves mail into the trash. What's already there stays and isn't returned.
    pub async fn trash(&self, message_ids: &[String]) -> Result<Vec<MovedMessage>> {
        self.inner.move_to(message_ids, MoveTarget::Role(FolderRole::Trash)).await
    }

    /// Deletes mail in the trash for good, on the server too. Mail that isn't in
    /// the trash (anymore) is left alone. Returns how many messages were deleted.
    pub async fn delete_forever(&self, message_ids: &[String]) -> Result<usize> {
        self.inner.delete_forever(message_ids).await
    }

    /// Moves mail into another folder of the same mailbox.
    pub async fn move_messages(&self, message_ids: &[String], folder_id: &str) -> Result<Vec<MovedMessage>> {
        self.inner.move_to(message_ids, MoveTarget::Folder(folder_id.to_string())).await
    }

    /// "Spam" moves mail into the junk folder, "not spam" back to the inbox. Servers that learn
    /// from it get the `$Junk` / `$NotJunk` keywords too.
    pub async fn mark_spam(&self, message_ids: &[String], spam: bool) -> Result<Vec<MovedMessage>> {
        let locations = self.inner.store.locations(message_ids)?;
        self.inner.refuse_read_only(&locations)?;
        let role = if spam { FolderRole::Junk } else { FolderRole::Inbox };
        // IMAP flags first: its uids belong to the source folder and are gone after the move.
        for ((account_id, path), uids) in group_by_folder(&locations) {
            // Local mail has no server to learn from; moving it below is the whole job.
            if crate::local::is_local(&account_id) {
                continue;
            }
            let (add, remove) = if spam { ("$Junk", "$NotJunk") } else { ("$NotJunk", "$Junk") };
            // Servers without custom keywords refuse this; moving still works.
            let _ = with_session!(self.inner, &account_id, |session| imap::store_flags(
                session,
                &path,
                &uids,
                &format!("+FLAGS.SILENT ({add})")
            ));
            let _ = with_session!(self.inner, &account_id, |session| imap::store_flags(
                session,
                &path,
                &uids,
                &format!("-FLAGS.SILENT ({remove})")
            ));
        }
        // Then move. The local folder is updated here, and a JMAP server may file the mail into
        // Junk on its own once $junk is set, so the keyword goes last.
        let moved = self.inner.move_to(message_ids, MoveTarget::Role(role)).await?;
        // A JMAP email id survives the move, so its keyword can follow it into the junk folder.
        for (account_id, remote_ids) in group_remote(&locations) {
            let client = self.inner.jmap_client(&account_id).await?;
            let _ = jmap_sync::set_keywords(&client, &remote_ids, &[("$junk", spam), ("$notjunk", !spam)]).await;
        }
        Ok(moved)
    }

    /// Unsubscribes from the list a mail came from: with one click where the sender allows it (and
    /// `one_click` is set), otherwise by mail, otherwise the sender's page is for the app to open.
    /// A one click that was sent and refused is reported as such, with nothing else done: the mail
    /// or the page only follow when asked for again with `one_click` false.
    pub async fn unsubscribe(&self, message_id: &str, one_click: bool) -> Result<UnsubscribeOutcome> {
        let message = self
            .inner
            .store
            .messages_by_ids(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let options =
            message.unsubscribe.clone().ok_or_else(|| Error::invalid("This mail has no way to unsubscribe."))?;

        if one_click
            && options.one_click
            && let Some(url) = options.url.as_deref().and_then(|url| url::Url::parse(url).ok())
            && crate::pictures::is_public_web_url(&url)
        {
            // No redirects: a public link must not be able to send the request into the local network.
            // Through the privacy proxy when one is set: the list learns about it anyway, just not from where.
            static ONE_CLICK: crate::tls::PrivacyClient = crate::tls::PrivacyClient::new(|builder| {
                builder
                    .user_agent(crate::mail_images::AGENT)
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_secs(20))
            });
            return Ok(match one_click_post(&ONE_CLICK.get().await?, url).await {
                Ok(()) => UnsubscribeOutcome::Done,
                Err(reason) => {
                    tracing::warn!("One-click unsubscribe failed: {reason}");
                    UnsubscribeOutcome::OneClickFailed { reason, fallback: unsubscribe_fallback(&options) }
                }
            });
        }

        if let Some(target) = options.mailto.as_deref().and_then(unsubscribe_mail) {
            let identities = self.list_identities()?;
            let addressed: Vec<String> = message.to.iter().chain(&message.cc).map(|a| a.email.to_lowercase()).collect();
            // From the address the newsletter was sent to, if that's one of the mailbox's.
            let from_email = identities
                .iter()
                .find(|i| i.account_id == message.account_id && addressed.contains(&i.email.to_lowercase()))
                .map(|i| i.email.clone());
            // Never the header's own body: the mail goes out under the reader's name, and a
            // stranger's text has no place in it.
            let text = "unsubscribe".to_string();
            self.send(OutgoingMessage {
                account_id: message.account_id.clone(),
                to: vec![Address { name: None, email: target.address }],
                cc: vec![],
                bcc: vec![],
                subject: target.subject,
                html: mime::text_to_html(&text),
                text,
                in_reply_to: None,
                attachments: vec![],
                draft_key: None,
                from_email,
            })
            .await?;
            return Ok(UnsubscribeOutcome::Done);
        }

        match options.url {
            Some(url) => Ok(UnsubscribeOutcome::OpenPage { url }),
            None => Err(Error::invalid("This mail has no way to unsubscribe that works.")),
        }
    }

    /// Inbox mail from an address, e.g. a newsletter's earlier issues.
    pub fn inbox_messages_from(&self, email: &str) -> Result<Vec<String>> {
        self.inner.store.inbox_messages_from(email)
    }

    /// Blocked senders: the app's own list, whose new mail it moves into junk, and what each account keeps on
    /// its UUMail server. A server that can't be reached leaves out its entries.
    pub async fn blocked_senders(&self) -> Result<Vec<BlockedSender>> {
        let mut blocked: Vec<BlockedSender> = self
            .inner
            .store
            .blocked_senders()?
            .into_iter()
            .map(|entry| BlockedSender { entry, account_id: None, server_id: None })
            .collect();
        for account in self.inner.store.accounts()? {
            if account.protocol != Protocol::Jmap {
                continue;
            }
            let listed = async {
                let client = self.inner.jmap_client(&account.id).await?;
                if !client.session.sender_lists {
                    return Ok(Vec::new());
                }
                jmap_sync::server_blocked_senders(&client).await
            }
            .await;
            match listed {
                Ok(listed) => blocked.extend(listed.into_iter().map(|(id, entry)| BlockedSender {
                    entry,
                    account_id: Some(account.id.clone()),
                    server_id: Some(id),
                })),
                Err(error) => tracing::warn!("Couldn't read the blocked senders on the server: {error}"),
            }
        }
        Ok(blocked)
    }

    /// Blocks an address or `@domain`. For an account on a UUMail server the server keeps the entry, so it
    /// holds while the app is closed and on every device; otherwise this app does.
    pub async fn block_sender(&self, entry: &str, account_id: Option<&str>) -> Result<BlockedSender> {
        let entry = entry.trim().to_lowercase();
        let valid = match entry.strip_prefix('@') {
            Some(domain) => domain.contains('.') && matches!(url::Host::parse(domain), Ok(url::Host::Domain(_))),
            None => entry.parse::<lettre::Address>().is_ok(),
        };
        if !valid {
            return Err(Error::invalid(format!("\"{entry}\" isn't an address or @domain.")));
        }
        if let Some(account_id) = account_id
            && self.inner.store.account(account_id)?.protocol == Protocol::Jmap
        {
            let client = self.inner.jmap_client(account_id).await?;
            if client.session.sender_lists {
                let (id, entry) = jmap_sync::block_on_server(&client, &entry).await?;
                return Ok(BlockedSender { entry, account_id: Some(account_id.to_string()), server_id: Some(id) });
            }
        }
        self.inner.store.block_sender(&entry)?;
        Ok(BlockedSender { entry, account_id: None, server_id: None })
    }

    /// The accounts whose UUMail server keeps settings for its apps, for the settings sync.
    /// Accounts that can't be reached right now are left out.
    pub async fn settings_sync_accounts(&self) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for account in self.inner.store.accounts()? {
            if account.protocol != Protocol::Jmap {
                continue;
            }
            match self.inner.jmap_client(&account.id).await {
                Ok(client) if client.session.user_settings => found.push(account.id),
                Ok(_) => {}
                Err(error) => tracing::debug!("Couldn't ask {} about its settings: {error}", account.id),
            }
        }
        Ok(found)
    }

    /// The accounts whose UUMail server runs mail rules (JMAP with Sieve scripts). Accounts that
    /// can't be reached right now are left out.
    pub async fn rule_accounts(&self) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for account in self.inner.store.accounts()? {
            if account.protocol != Protocol::Jmap {
                continue;
            }
            match self.inner.jmap_client(&account.id).await {
                Ok(client) if client.session.sieve_account_id.is_some() => found.push(account.id),
                Ok(_) => {}
                Err(error) => tracing::debug!("Couldn't ask {} about mail rules: {error}", account.id),
            }
        }
        Ok(found)
    }

    /// The account the rules belong to: the one asked for, or the first that has rules.
    async fn rules_client(&self, account_id: Option<&str>) -> Result<Arc<JmapClient>> {
        let account_id = match account_id {
            Some(id) => id.to_string(),
            None => self
                .rule_accounts()
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| Error::not_supported("None of your mailboxes can keep mail rules."))?,
        };
        if self.inner.store.account(&account_id)?.protocol != Protocol::Jmap {
            return Err(Error::not_supported("Mail rules need a mailbox on a UUMail server."));
        }
        let client = self.inner.jmap_client(&account_id).await?;
        if client.session.sieve_account_id.is_none() {
            return Err(Error::not_supported("This mail server doesn't keep mail rules."));
        }
        Ok(client)
    }

    /// The script called "UUMail" and whether the server runs it.
    pub async fn mail_rules(&self, account_id: Option<&str>) -> Result<MailRules> {
        jmap_sieve::load(&*self.rules_client(account_id).await?).await
    }

    /// Uploads the script as "UUMail" and makes it the one the server runs.
    pub async fn save_mail_rules(&self, script: &str, account_id: Option<&str>) -> Result<()> {
        jmap_sieve::save(&*self.rules_client(account_id).await?, script).await
    }

    /// What the server finds wrong with a script, or `None`.
    pub async fn validate_mail_rules(&self, script: &str, account_id: Option<&str>) -> Result<Option<String>> {
        jmap_sieve::validate(&*self.rules_client(account_id).await?, script).await
    }

    /// The out-of-office reply of the login's own account on a JMAP server that offers it.
    pub async fn vacation_response(&self, account_id: &str) -> Result<VacationResponse> {
        let client = self.inner.jmap_client(account_id).await?;
        jmap_vacation::load(&client).await
    }

    /// Saves the out-of-office reply of the login's own account.
    pub async fn save_vacation_response(&self, account_id: &str, vacation: &VacationResponse) -> Result<()> {
        let client = self.inner.jmap_client(account_id).await?;
        jmap_vacation::save(&client, vacation).await
    }

    /// The settings an account's UUMail server keeps for all devices of the login.
    pub async fn user_settings(&self, account_id: &str) -> Result<UserSettings> {
        let client = self.inner.jmap_client(account_id).await?;
        jmap_settings::load(&client).await
    }

    /// Sets keys of the shared settings (`null` removes one); with `if_in_state` only if nothing
    /// else was written since.
    pub async fn save_user_settings(
        &self,
        account_id: &str,
        changes: &serde_json::Map<String, serde_json::Value>,
        if_in_state: Option<&str>,
    ) -> Result<UserSettingsSaved> {
        let client = self.inner.jmap_client(account_id).await?;
        let saved = jmap_settings::save(&client, changes, if_in_state).await?;
        // Parcels switched here show (or go) right away, not only after the next sync.
        if saved.ok
            && changes.contains_key("shipments")
            && client.session.shipments_offered
            && let Err(error) = self.reread_session(account_id).await
        {
            tracing::debug!("Couldn't read the session of {account_id} again: {error}");
        }
        Ok(saved)
    }

    /// Signatures per domain of every account whose UUMail server has them. Accounts that can't
    /// be reached right now, or don't answer within [`DOMAIN_SIGNATURES_WAIT`], are left out; their
    /// addresses keep what the composer knows. All are asked at once, so one slow server can't hold
    /// up the signature of every new mail (C-4).
    pub async fn domain_signatures(&self) -> Result<Vec<AccountSignatures>> {
        let accounts: Vec<_> =
            self.inner.store.accounts()?.into_iter().filter(|account| account.protocol == Protocol::Jmap).collect();
        let asks = accounts.into_iter().map(|account| async move {
            let ask = async {
                let client = self.inner.jmap_client(&account.id).await?;
                if client.session.signatures_account_id.is_none() {
                    return Ok(None);
                }
                jmap_signatures::load(&client).await.map(Some)
            };
            match tokio::time::timeout(DOMAIN_SIGNATURES_WAIT, ask).await {
                Ok(Ok(Some(overview))) => Some(AccountSignatures { account_id: account.id, overview }),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => {
                    tracing::debug!("Couldn't load the signatures of {}: {error}", account.id);
                    None
                }
                Err(_) => {
                    tracing::debug!("{} took too long to tell its signatures", account.id);
                    None
                }
            }
        });
        Ok(futures::future::join_all(asks).await.into_iter().flatten().collect())
    }

    /// Changes an account's signatures per domain on its server, all or nothing; returns the
    /// overview after the change.
    pub async fn save_domain_signatures(
        &self,
        account_id: &str,
        change: &serde_json::Value,
    ) -> Result<AccountSignatures> {
        if self.inner.store.account(account_id)?.protocol != Protocol::Jmap {
            return Err(Error::not_supported("Signatures per domain need a mailbox on a UUMail server."));
        }
        let client = self.inner.jmap_client(account_id).await?;
        let overview = jmap_signatures::save(&client, change).await?;
        Ok(AccountSignatures { account_id: account_id.to_string(), overview })
    }

    pub async fn unblock_sender(&self, sender: &BlockedSender) -> Result<()> {
        match (&sender.account_id, &sender.server_id) {
            (Some(account_id), Some(id)) => {
                let client = self.inner.jmap_client(account_id).await?;
                jmap_sync::unblock_on_server(&client, id).await
            }
            _ => self.inner.store.unblock_sender(&sender.entry),
        }
    }

    fn threading_for(&self, in_reply_to: Option<&str>) -> Result<Option<Threading>> {
        Ok(match in_reply_to {
            Some(id) => self
                .inner
                .store
                .threading_headers(id)?
                .map(|(parent_message_id, references)| Threading { parent_message_id, references }),
            None => None,
        })
    }

    /// Saves what the composer has into the account's Drafts folder and removes the draft's
    /// earlier version. The returned key identifies the draft for the next save.
    pub async fn save_draft(&self, draft: OutgoingMessage) -> Result<SavedDraft> {
        let account = self.inner.store.account(&draft.account_id)?;
        let key = match draft.draft_key.as_deref() {
            Some(key) if smtp::is_draft_key(key) => key.to_string(),
            Some(_) => return Err(Error::invalid("This draft can't be saved.")),
            None => smtp::new_message_id(&account.email),
        };
        let threading = self.threading_for(draft.in_reply_to.as_deref())?;
        let from = self.sender_for(&account, draft.from_email.as_deref())?;
        let message = smtp::build(&smtp::Mail {
            from: &from,
            to: &draft.to,
            cc: &draft.cc,
            bcc: &draft.bcc,
            subject: &draft.subject,
            text: &draft.text,
            html: &draft.html,
            threading: threading.as_ref(),
            attachments: &draft.attachments,
            message_id: Some(&key),
            draft: true,
        })?;
        let raw = message.formatted();

        // IMAP covers Microsoft and Google accounts too: they sign in with OAuth but save over IMAP.
        let message_id = if account.protocol == Protocol::Jmap {
            let client = self.inner.jmap_client(&account.id).await?;
            let saved = jmap_sync::save_draft(&client, &self.inner.store, &account.id, raw, &key).await?;
            self.inner.wake(&account.id);
            saved
        } else {
            let folder = self.inner.ensure_folder(&account.id, FolderRole::Drafts).await?;
            with_session!(self.inner, &account.id, |session| imap::append(
                session,
                &folder.path,
                &raw,
                Some("(\\Seen \\Draft)")
            ))?;
            let uids = with_session!(self.inner, &account.id, |session| imap::uids_with_message_id(
                session,
                &folder.path,
                &key
            ))?;
            let message_id = if let Some((&newest, older)) = uids.split_last() {
                with_session!(self.inner, &account.id, |session| imap::delete_permanently(
                    session,
                    &folder.path,
                    older
                ))?;
                self.inner.store.delete_uids(&folder.id, older)?;
                let flags = MessageFlags { seen: true, draft: true, ..MessageFlags::default() };
                let size = raw.len() as u64;
                let inserted = self.inner.store.insert_message(
                    &account.id,
                    &folder.id,
                    newest,
                    flags,
                    size,
                    Some(mime::now()),
                    &mime::parse(&raw),
                )?;
                // Already there when a sync was quicker.
                match inserted {
                    Some(id) => Some(id),
                    None => self.inner.store.id_by_uid(&folder.id, newest)?,
                }
            } else {
                // The server didn't find it by its Message-ID: nothing to open it by.
                None
            };
            self.inner.emit(EngineEvent::MailChanged { account_id: account.id.clone() });
            message_id
        };
        Ok(SavedDraft { draft_key: key, saved_at: mime::iso8601(mime::now()), message_id })
    }

    /// Removes every saved version of a draft.
    pub async fn delete_draft(&self, account_id: &str, draft_key: &str) -> Result<()> {
        if !smtp::is_draft_key(draft_key) {
            return Err(Error::invalid("This draft can't be deleted."));
        }
        let account = self.inner.store.account(account_id)?;
        let Some(folder) = self.inner.store.folder_by_role(account_id, FolderRole::Drafts)? else { return Ok(()) };
        if account.protocol == Protocol::Jmap {
            let client = self.inner.jmap_client(account_id).await?;
            jmap_sync::delete_draft(&client, &self.inner.store, account_id, draft_key).await?;
            self.inner.wake(account_id);
        } else {
            let uids = with_session!(self.inner, account_id, |session| imap::uids_with_message_id(
                session,
                &folder.path,
                draft_key
            ))?;
            with_session!(self.inner, account_id, |session| imap::delete_permanently(session, &folder.path, &uids))?;
        }
        // Also what the last sync brought in, so the draft disappears right away.
        let local = self.inner.store.ids_by_header_id(&folder.id, draft_key)?;
        self.inner.store.delete_messages(&local)?;
        self.inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        Ok(())
    }

    /// A draft from the Drafts folder with everything needed to keep writing it.
    pub async fn open_draft(&self, message_id: &str) -> Result<DraftContent> {
        let message = self
            .inner
            .store
            .messages_by_ids(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This draft no longer exists."))?;
        let location = self
            .inner
            .store
            .locations(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This draft no longer exists."))?;
        let folder = self.inner.store.folder(&location.folder_id)?;
        if !message.flags.draft && folder.role != Some(FolderRole::Drafts) {
            return Err(Error::invalid("This message isn't a draft."));
        }
        let raw = self.inner.raw_message(&location).await?;
        let parsed = mime::parse(&raw);
        let parts = mime::draft_parts(&raw);
        let in_reply_to = match &parsed.in_reply_to {
            Some(parent) => self.inner.store.message_by_header_id(&location.account_id, parent)?,
            None => None,
        };
        let html =
            parsed.html.clone().unwrap_or_else(|| mime::text_to_html(parsed.text.as_deref().unwrap_or_default()));
        Ok(DraftContent {
            from_email: parsed.from.as_ref().map(|from| from.email.clone()),
            account_id: location.account_id,
            draft_key: parsed.message_id.filter(|id| smtp::is_draft_key(id)),
            to: parsed.to,
            cc: parsed.cc,
            bcc: parts.bcc,
            subject: parsed.subject,
            html,
            in_reply_to,
            attachments: parts.attachments,
        })
    }

    /// The files of a message as attachments for a new one, e.g. when forwarding it.
    pub async fn message_attachments(&self, message_id: &str) -> Result<Vec<OutgoingAttachment>> {
        let location = self
            .inner
            .store
            .locations(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let raw = self.inner.raw_message(&location).await?;
        Ok(mime::forward_attachments(&raw))
    }

    // ------------------------------------------------------------- OpenPGP keys

    /// Import an armored public key after parsing it. Returns the stored key.
    pub fn pgp_import_key(&self, armor: &str) -> Result<crate::pgp::PgpKey> {
        let key = crate::pgp::parse_public_key(armor).map_err(Error::invalid)?;
        self.inner.store.add_pgp_key(&key)?;
        Ok(key)
    }

    /// The public keys the user has imported on this device.
    pub fn pgp_keys(&self) -> Result<Vec<crate::pgp::PgpKey>> {
        self.inner.store.pgp_keys()
    }

    pub fn pgp_remove_key(&self, fingerprint: &str) -> Result<()> {
        self.inner.store.remove_pgp_key(fingerprint)
    }

    /// Verify a message's inline PGP signature against the imported keys.
    /// The armor is read from the original raw message (the stored body is the cleaned text).
    pub async fn pgp_verify(&self, message_id: &str) -> Result<crate::pgp::PgpVerifyStatus> {
        let location = self
            .inner
            .store
            .locations(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let raw = self.inner.raw_message(&location).await?;
        let keys = self.inner.store.pgp_keys()?;
        // PGP/MIME (multipart/signed) vs inline cleartext armor.
        if crate::pgp::mime_signed_payload(&raw).is_some() {
            return Ok(crate::pgp::verify_mime(&raw, &keys));
        }
        let Some(armored) = crate::pgp::armored_from_raw(&raw) else {
            return Ok(crate::pgp::PgpVerifyStatus::NotSigned);
        };
        Ok(crate::pgp::verify(&armored, &keys))
    }

    /// Sends after `delay_seconds`, unless [`Engine::cancel_send`] comes first. The message
    /// waits in the database, so closing the window or even UUMail doesn't lose it.
    pub fn queue_send(&self, outgoing: OutgoingMessage, delay_seconds: u64) -> Result<QueuedSend> {
        let account = self.inner.store.account(&outgoing.account_id)?;
        // Mistakes like a broken address show now, not after the wait.
        let from = self.sender_for(&account, outgoing.from_email.as_deref())?;
        smtp::build(&smtp::Mail {
            from: &from,
            to: &outgoing.to,
            cc: &outgoing.cc,
            bcc: &outgoing.bcc,
            subject: &outgoing.subject,
            text: &outgoing.text,
            html: &outgoing.html,
            threading: None,
            attachments: &outgoing.attachments,
            message_id: None,
            draft: false,
        })?;
        let id = uuid::Uuid::new_v4().to_string();
        let delay = i64::try_from(delay_seconds.min(MAX_SEND_DELAY)).unwrap_or(0) * 1000;
        let send_at = now_millis() + delay;
        self.inner.store.insert_outbox(&id, &account.id, &serde_json::to_string(&outgoing)?, send_at)?;
        self.run_outbox();
        Ok(QueuedSend { id, send_at: mime::iso8601(send_at / 1000) })
    }

    /// Takes a queued message back before it goes out.
    pub fn cancel_send(&self, send_id: &str) -> Result<OutgoingMessage> {
        match self.inner.store.take_outbox(send_id)? {
            Some((_, json)) => Ok(serde_json::from_str(&json)?),
            None => Err(Error::invalid("This mail is already on its way.")),
        }
    }

    pub async fn send(&self, outgoing: OutgoingMessage) -> Result<()> {
        let account = self.inner.store.account(&outgoing.account_id)?;
        let threading = self.threading_for(outgoing.in_reply_to.as_deref())?;
        let from = self.sender_for(&account, outgoing.from_email.as_deref())?;
        let message = smtp::build(&smtp::Mail {
            from: &from,
            to: &outgoing.to,
            cc: &outgoing.cc,
            bcc: &outgoing.bcc,
            subject: &outgoing.subject,
            text: &outgoing.text,
            html: &outgoing.html,
            threading: threading.as_ref(),
            attachments: &outgoing.attachments,
            message_id: None,
            draft: false,
        })?;

        let recipients: Vec<Address> = outgoing.to.iter().chain(&outgoing.cc).chain(&outgoing.bcc).cloned().collect();
        if account.protocol == Protocol::Jmap {
            // A mailbox its server lets send only to its own domains: nothing goes out to the
            // others, and the outbox keeps the mail as a draft instead of trying again.
            let client = self.current_jmap_client(&account.id).await?;
            internal_only::check(
                client.session.internal_domains.as_deref(),
                recipients.iter().map(|a| a.email.as_str()),
            )?;
            let envelope: Vec<String> = recipients.iter().map(|a| a.email.clone()).collect();
            self.inner.jmap_send(&account.id, message.formatted(), &from.email, &envelope).await?;
        } else {
            let auth = match self.inner.credential(&account).await? {
                Credential::Password(password) => SmtpAuth::Password(password),
                Credential::Token(token) => SmtpAuth::OAuth(token),
            };
            let username = match &auth {
                SmtpAuth::Password(_) => account.username.clone(),
                SmtpAuth::OAuth(_) => oauth_mailbox(&account.username, &account.email).to_string(),
            };
            smtp::send(&account.smtp, &username, auth, &message).await?;

            // Gmail and Microsoft file sent mail themselves.
            let provider_saves_sent = account.auth != AuthKind::Password
                || ["gmail.com", "googlemail.com", "office365.com", "outlook.com"]
                    .iter()
                    .any(|h| account.smtp.host.ends_with(h));
            if !provider_saves_sent
                && let Some(sent) = self.inner.store.folder_by_role(&account.id, FolderRole::Sent)?
            {
                let raw = message.formatted();
                if let Err(error) = with_session!(self.inner, &account.id, |session| imap::append(
                    session,
                    &sent.path,
                    &raw,
                    Some("(\\Seen)")
                )) {
                    tracing::warn!("Couldn't store the sent message: {error}");
                }
            }
        }

        if let Some(key) = &outgoing.draft_key
            && let Err(error) = self.delete_draft(&account.id, key).await
        {
            tracing::warn!("Couldn't remove the draft of a sent message: {error}");
        }

        if let Some(original) = &outgoing.in_reply_to {
            let locations = self.inner.store.locations(std::slice::from_ref(original))?;
            for (account_id, remote_ids) in group_remote(&locations) {
                if let Ok(client) = self.inner.jmap_client(&account_id).await {
                    let _ = jmap_sync::set_keywords(&client, &remote_ids, &[("$answered", true)]).await;
                }
            }
            for ((account_id, path), uids) in group_by_folder(&locations) {
                if crate::local::is_local(&account_id) {
                    continue;
                }
                let _ = with_session!(self.inner, &account_id, |session| imap::store_flags(
                    session,
                    &path,
                    &uids,
                    "+FLAGS.SILENT (\\Answered)"
                ));
            }
        }

        self.inner.store.remember_contacts(&recipients)?;
        self.inner.wake(&account.id);
        Ok(())
    }

    /// The file of an attachment, downloaded from the server on first use.
    pub async fn attachment(&self, attachment_id: &str) -> Result<AttachmentFile> {
        let (message_id, index) = attachments::parse_id(attachment_id)?;
        let message = self
            .inner
            .store
            .messages_by_ids(std::slice::from_ref(&message_id))?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let known =
            message.attachments.get(index).ok_or_else(|| Error::not_found("This attachment no longer exists."))?;
        if let Some(path) = self.inner.attachments.cached(&message_id, index) {
            // Files cached by older versions don't carry the mark yet.
            attachments::mark_from_internet(&path);
            // The name on disk is what the system goes by when the file is opened.
            let on_disk = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            return Ok(AttachmentFile {
                dangerous: attachments::is_dangerous(&known.filename) || attachments::is_dangerous(&on_disk),
                path,
                filename: known.filename.clone(),
                mime_type: known.mime_type.clone(),
                size: known.size,
            });
        }
        let location = self
            .inner
            .store
            .locations(std::slice::from_ref(&message_id))?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let raw = self.inner.raw_message(&location).await?;
        let file = self.inner.attachments.store_from_raw(&message_id, index, &raw)?;
        // A mail's other embedded images are asked for right after; one download for all of them.
        for (other, attachment) in message.attachments.iter().enumerate() {
            if other != index && attachment.inline && self.inner.attachments.cached(&message_id, other).is_none() {
                let _ = self.inner.attachments.store_from_raw(&message_id, other, &raw);
            }
        }
        Ok(file)
    }

    /// The complete message as an `.eml` file, named after its subject.
    pub async fn message_file(&self, message_id: &str) -> Result<AttachmentFile> {
        let message = self
            .inner
            .store
            .messages_by_ids(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let location = self
            .inner
            .store
            .locations(&[message_id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("This message no longer exists."))?;
        let raw = self.inner.raw_message(&location).await?;
        let subject = message.subject.trim();
        let filename = format!("{}.eml", if subject.is_empty() { "Mail" } else { subject });
        let path = self.inner.attachments.store_message(message_id, &filename, &raw)?;
        Ok(AttachmentFile {
            path,
            filename: attachments::safe_filename(&filename),
            mime_type: "message/rfc822".into(),
            size: raw.len() as u64,
            dangerous: false,
        })
    }

    /// Copies an attachment to a place the user picked.
    pub async fn save_attachment(&self, attachment_id: &str, destination: &std::path::Path) -> Result<()> {
        let file = self.attachment(attachment_id).await?;
        std::fs::copy(&file.path, destination)
            .map(|_| ())
            .map_err(|e| Error::invalid(format!("Couldn't save to {}: {e}", destination.display())))
    }

    /// Where attachment files are cached, for the webview's file access scope.
    pub fn attachment_dir(&self) -> std::path::PathBuf {
        self.inner.attachments.dir().to_path_buf()
    }

    /// The picture for an address. With a UUMail server among the accounts, that server looks it
    /// up per address, whichever account the mail came to: a contact's photo or the person's own
    /// picture first, then a company's logo, and the sender never sees this device. Otherwise the
    /// brand logo or website icon of a company address, fetched once per domain from here.
    pub async fn sender_picture(&self, email: &str, lookup: PictureLookup) -> Result<Option<SenderPicture>> {
        if crate::pictures::picture_address(email).is_none() {
            return Ok(None);
        }
        let server = self.inner.picture_server().await.map(|server| server as Arc<dyn PictureServer>);
        self.inner.pictures.get(email, server, lookup).await
    }

    /// A remote picture of a mail, with its type. A UUMail server fetches it for its own accounts;
    /// every other one fetches it from here, through the privacy proxy when one is set. `None` when it
    /// can't be had.
    pub async fn mail_image(&self, account_id: Option<&str>, url: &str) -> Option<(String, Vec<u8>)> {
        if let Some(account_id) = account_id
            && let Ok(account) = self.inner.store.account(account_id)
            && let Some(client) = self.inner.picture_server_for(&account).await
        {
            return client.remote_image(url).await.ok().flatten();
        }
        let bytes = self.inner.mail_images.get(url).await?;
        let media_type =
            crate::pictures::sniff_image(&bytes).map_or("application/octet-stream", |format| match format {
                "svg" => "image/svg+xml",
                "jpg" => "image/jpeg",
                "png" => "image/png",
                "gif" => "image/gif",
                "webp" => "image/webp",
                _ => "application/octet-stream",
            });
        Some((media_type.to_string(), Arc::unwrap_or_clone(bytes)))
    }

    /// The sizes of a mail's remote pictures before they load, each passed to `on_size` as soon as
    /// it is known. A UUMail server tells them for its own accounts (`imageSizesUrl`); for every
    /// other account they are read from the pictures fetched here, which then wait in memory for
    /// the reader. An error when the account's server fetches its pictures but tells no sizes: the
    /// reader then loads them without.
    pub async fn image_sizes(
        &self,
        account_id: &str,
        urls: &[String],
        on_size: impl FnMut(crate::mail_images::RemoteImageSize),
    ) -> Result<()> {
        let account = self.inner.store.account(account_id)?;
        if let Some(client) = self.inner.picture_server_for(&account).await {
            // Its pictures come through the server, never from here.
            return client.image_sizes(urls, on_size).await;
        }
        self.inner.mail_images.probe(urls, on_size).await;
        Ok(())
    }

    /// The proxy for requests that tell a sender something about the reader: remote pictures, sender
    /// pictures and one-click unsubscribes. Empty for none.
    pub fn set_privacy_proxy(&self, proxy: &str) -> Result<()> {
        crate::tls::set_privacy_proxy(proxy)
    }

    pub fn clear_sender_pictures(&self) -> Result<()> {
        self.inner.pictures.clear()
    }

    /// Where sender pictures are cached, for the webview's file access scope.
    pub fn picture_dir(&self) -> std::path::PathBuf {
        self.inner.pictures.dir().to_path_buf()
    }

    /// Messages by id, e.g. to describe new mail in a notification.
    pub fn messages(&self, message_ids: &[String]) -> Result<Vec<Message>> {
        self.inner.store.messages_by_ids(message_ids)
    }

    pub fn search_contacts(&self, query: &str) -> Result<Vec<Contact>> {
        let own: Vec<String> = self.inner.store.accounts()?.into_iter().map(|a| a.email).collect();
        self.inner.store.search_contacts(query, &own)
    }
}

/// The mailbox an OAuth login opens, which is not always the account that signed
/// in: a shared mailbox in Microsoft 365 is opened with its own address and the
/// token of the person who has access to it. The username carries that address;
/// older accounts whose username is a bare login name keep using their own.
fn oauth_mailbox<'a>(username: &'a str, email: &'a str) -> &'a str {
    if username.contains('@') { username } else { email }
}

/// The JMAP address that may get a password mailbox's password: the one it signs in with, or for
/// an IMAP mailbox one on the site of its mail servers. Mailboxes added before audit CC-7 may keep
/// one that only the domain's website named; that one is never used (audit CC-9).
fn trusted_jmap_url(account: &AccountRecord) -> Option<&str> {
    let url = account.jmap_url.as_deref()?;
    let mail_hosts = [account.imap.host.as_str(), account.smtp.host.as_str()];
    (account.protocol == Protocol::Jmap || crate::jmap::on_mail_site(url, &mail_hosts)).then_some(url)
}

fn sender(account: &AccountRecord) -> Address {
    Address { name: Some(account.display_name.clone()).filter(|n| !n.is_empty()), email: account.email.clone() }
}

enum MoveTarget {
    /// The account's folder for a role, created when missing.
    Role(FolderRole),
    /// A folder by its local id.
    Folder(String),
}

/// Whether mail from `email` is blocked by an address or `@domain` entry (subdomains included).
pub fn is_blocked(entries: &[String], email: &str) -> bool {
    let email = email.trim().to_lowercase();
    let domain = email.rsplit_once('@').map(|(_, d)| d).unwrap_or_default();
    entries.iter().any(|entry| match entry.strip_prefix('@') {
        Some(blocked) => domain == blocked || domain.ends_with(&format!(".{blocked}")),
        None => *entry == email,
    })
}

/// Messages by account.
fn by_account(locations: &[MessageLocation]) -> HashMap<String, Vec<MessageLocation>> {
    let mut groups: HashMap<String, Vec<MessageLocation>> = HashMap::new();
    for location in locations {
        groups.entry(location.account_id.clone()).or_default().push(location.clone());
    }
    groups
}

fn local_ids(locations: &[MessageLocation]) -> Vec<String> {
    locations.iter().map(|location| location.id.clone()).collect()
}

fn remote_ids(locations: &[MessageLocation]) -> Vec<String> {
    locations.iter().filter_map(|location| location.remote_id.clone()).collect()
}

/// JMAP email ids by account.
fn group_remote(locations: &[MessageLocation]) -> HashMap<String, Vec<String>> {
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for location in locations {
        if let Some(remote_id) = &location.remote_id {
            groups.entry(location.account_id.clone()).or_default().push(remote_id.clone());
        }
    }
    groups
}

/// IMAP uids by account and folder.
fn group_by_folder(locations: &[MessageLocation]) -> HashMap<(String, String), Vec<u32>> {
    let mut groups: HashMap<(String, String), Vec<u32>> = HashMap::new();
    for location in locations.iter().filter(|l| l.remote_id.is_none()) {
        if let Ok(uid) = u32::try_from(location.uid)
            && uid > 0
        {
            groups.entry((location.account_id.clone(), location.folder_path.clone())).or_default().push(uid);
        }
    }
    groups
}

impl Inner {
    /// Gives IMAP mail moved here before this folder synced (a placeholder uid) its server uid,
    /// found by Message-ID. Mail without one keeps its placeholder.
    // shortcut: one SEARCH per placeholder, batch them into one OR search if undoing large selections gets slow.
    async fn resolve_placeholders(&self, locations: &mut [MessageLocation]) -> Result<()> {
        // Copies with the same Message-ID moved together each take their own uid.
        let mut taken = HashSet::new();
        for location in locations.iter_mut().filter(|l| l.remote_id.is_none() && l.uid <= 0) {
            let Some(message_id) = location.message_id.clone() else { continue };
            let found = with_session!(self, &location.account_id, |session| imap::uids_with_message_id(
                session,
                &location.folder_path,
                &message_id
            ))?;
            let free = found
                .iter()
                .rev()
                .find(|uid| !taken.contains(&(location.account_id.clone(), location.folder_path.clone(), **uid)));
            if let Some(&uid) = free {
                taken.insert((location.account_id.clone(), location.folder_path.clone(), uid));
                location.uid = i64::from(uid);
            }
        }
        Ok(())
    }

    /// The complete message from the server, or from the encrypted vault for local mail.
    async fn raw_message(&self, location: &MessageLocation) -> Result<Vec<u8>> {
        if crate::local::is_local(&location.account_id) {
            if self.local_plain.load(Ordering::Relaxed) {
                let path = self.local_mail_dir.join(&location.folder_id).join(format!("{}.eml", location.uid));
                return std::fs::read(&path).map_err(|e| Error::new(ErrorCode::NotFound, e.to_string()));
            }
            let guard = self.local_vault.lock().unwrap_or_else(|e| e.into_inner());
            let store = guard.as_ref().ok_or_else(|| Error::auth("The local vault is locked."))?;
            return store.get_raw(location.uid as u64).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()));
        }
        if let Some(blob) = &location.blob_id {
            let client = self.jmap_client(&location.account_id).await?;
            return client.download(blob, "message.eml", "message/rfc822").await;
        }
        let uid = u32::try_from(location.uid)
            .ok()
            .filter(|uid| *uid > 0)
            .ok_or_else(|| Error::connection("The message is still being moved. Try again in a moment."))?;
        with_session!(self, &location.account_id, |session| imap::fetch_body(session, &location.folder_path, uid))
    }

    /// Mail received before this (Unix seconds) is kept as a preview.
    fn full_after(&self) -> Option<i64> {
        let days = self.offline_days.load(Ordering::Relaxed);
        (days > 0).then(|| crate::mime::now() - i64::from(days) * 24 * 60 * 60)
    }

    fn emit(&self, event: EngineEvent) {
        let _ = self.events.send(event);
    }

    fn emit_changed(&self, locations: &[MessageLocation]) {
        let accounts: HashSet<&str> = locations.iter().map(|l| l.account_id.as_str()).collect();
        for account_id in accounts {
            self.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        }
    }

    fn set_status(&self, account_id: &str, status: AccountStatus) {
        if let Some(runtime) = self.accounts.lock().unwrap().get_mut(account_id) {
            if runtime.status == status {
                return;
            }
            runtime.status = status.clone();
        }
        self.emit(EngineEvent::AccountStatus { account_id: account_id.to_string(), status });
    }

    fn wake(&self, account_id: &str) {
        if let Some(runtime) = self.accounts.lock().unwrap().get(account_id) {
            runtime.wake.notify_one();
        }
    }

    fn spawn_sync(self: &Arc<Self>, account_id: &str) {
        if !self.background_sync.load(Ordering::Relaxed) {
            return;
        }
        let mut accounts = self.accounts.lock().unwrap();
        let runtime = accounts.entry(account_id.to_string()).or_insert_with(Runtime::new);
        if runtime.task.is_some() {
            return;
        }
        let inner = Arc::clone(self);
        let id = account_id.to_string();
        let wake = runtime.wake.clone();
        runtime.task = Some(self.runtime.spawn(async move { sync_loop(inner, id, wake).await }));
    }

    async fn credential(&self, account: &AccountRecord) -> Result<Credential> {
        // A shared mailbox opens with the sign-in of the account it is nested under.
        let holder = self.secret_holder(&account.id);
        match self.secrets.get(&holder)? {
            Secret::Password { password } => Ok(Credential::Password(password)),
            Secret::OAuth { .. } => {
                let provider =
                    if account.auth == AuthKind::Microsoft { OAuthProvider::Microsoft } else { OAuthProvider::Google };
                // Every token goes to these two servers; an account saved before this check must not
                // keep sending them elsewhere.
                autoconfig::check_oauth_servers(provider, &[&account.imap, &account.smtp])?;
                let mut tokens = self.tokens.lock().await;
                if let Some((token, expires)) = tokens.get(&holder)
                    && *expires > Instant::now() + Duration::from_secs(60)
                {
                    return Ok(Credential::Token(token.clone()));
                }
                // Read under the lock: a refresh that finished while this waited (mail of a shared
                // mailbox, a Graph token) may have replaced the refresh token, and Microsoft may
                // refuse the old one.
                let Secret::OAuth { refresh_token, microsoft_app } = self.secrets.get(&holder)? else {
                    return Err(Error::auth("No saved sign-in for this mailbox."));
                };
                // Only the app the refresh token was issued to redeems it (the holder's for a
                // shared mailbox); secrets from before there were two apps are the personal one's.
                let endpoint =
                    self.cloud.endpoints.lock().unwrap().token_endpoint(provider, microsoft_app.unwrap_or_default())?;
                let fresh = oauth::refresh_at(&endpoint, &refresh_token, oauth::mail_scopes(provider), false).await?;
                if let Some(rotated) = &fresh.refresh_token
                    && *rotated != refresh_token
                {
                    self.secrets.set(&holder, &Secret::OAuth { refresh_token: rotated.clone(), microsoft_app })?;
                }
                tokens.insert(holder.clone(), (fresh.access_token.clone(), Instant::now() + fresh.expires_in));
                if provider == OAuthProvider::Microsoft && holder == account.id {
                    for nested in self.note_sign_in(account, &fresh.access_token) {
                        tokens.remove(&nested);
                    }
                }
                Ok(Credential::Token(fresh.access_token))
            }
            Secret::ApiKey { .. } => Err(Error::auth("No saved password for this mailbox.")),
        }
    }

    async fn login(&self, account: &AccountRecord) -> Result<ImapSession> {
        match self.credential(account).await? {
            Credential::Password(password) => {
                imap::login(&account.imap, Login::Password { username: &account.username, password: &password }).await
            }
            Credential::Token(token) => {
                let mailbox = oauth_mailbox(&account.username, &account.email);
                imap::login(&account.imap, Login::OAuth { username: mailbox, access_token: &token }).await
            }
        }
    }

    /// A signed-in UUMail server that looks up sender pictures, if one of the accounts is on one.
    async fn picture_server(&self) -> Option<Arc<JmapClient>> {
        for account in self.store.accounts().ok()? {
            if let Some(client) = self.picture_server_for(&account).await
                && client.session.picture_url.is_some()
            {
                return Some(client);
            }
        }
        None
    }

    /// The UUMail server that fetches an account's pictures: the JMAP connection of a JMAP account,
    /// or for an IMAP account on a UUMail server a JMAP sign-in made only for that. `None` for
    /// every other server.
    async fn picture_server_for(&self, account: &AccountRecord) -> Option<Arc<JmapClient>> {
        if account.protocol == Protocol::Jmap {
            return self.jmap_client(&account.id).await.ok().filter(|client| client.session.image_url.is_some());
        }
        // Only a server that said it is one is asked; any other provider never sees a JMAP sign-in.
        if !crate::imap::is_uumail(&account.imap).await {
            return None;
        }
        let mut logins = self.picture_logins.lock().await;
        if let Some(known) = logins.get(&account.id) {
            return known.clone();
        }
        let client = match self.secrets.get(&account.id) {
            Ok(Secret::Password { password }) => {
                let url = trusted_jmap_url(account)
                    .map(String::from)
                    .unwrap_or_else(|| format!("https://{}/.well-known/jmap", account.imap.host));
                match JmapClient::connect(&self.http, &url, &account.username, &password).await {
                    Ok(client) => Some(Arc::new(client)).filter(|client| client.session.image_url.is_some()),
                    Err(error) => {
                        tracing::info!("No pictures through the UUMail server of {}: {error}", account.id);
                        None
                    }
                }
            }
            _ => None,
        };
        logins.insert(account.id.clone(), client.clone());
        client
    }

    /// The signed-in JMAP connection of an account, connecting if needed.
    async fn jmap_client(&self, account_id: &str) -> Result<Arc<JmapClient>> {
        if let Some(share) = self.jmap_share_of(account_id) {
            return self.shared_jmap_client(account_id, share).await;
        }
        let mut clients = self.jmap.lock().await;
        if let Some(client) = clients.get(account_id) {
            return Ok(Arc::clone(client));
        }
        let account = self.store.account(account_id)?;
        let url = account.jmap_url.as_deref().ok_or_else(|| Error::invalid("This mailbox has no JMAP address."))?;
        let Secret::Password { password } = self.secrets.get(account_id)? else {
            return Err(Error::not_supported("JMAP needs a password or app token."));
        };
        let client = Arc::new(JmapClient::connect(&self.http, url, &account.username, &password).await?);
        clients.insert(account_id.to_string(), Arc::clone(&client));
        Ok(client)
    }

    /// Moves mail over IMAP or JMAP. Mail already in the target folder stays where it is.
    async fn move_to(&self, message_ids: &[String], target: MoveTarget) -> Result<Vec<MovedMessage>> {
        let locations = self.store.locations(message_ids)?;
        self.refuse_read_only(&locations)?;
        let mut moved = Vec::new();
        for (account_id, messages) in by_account(&locations) {
            if crate::local::is_local(&account_id) {
                // Local mail has no server: "delete" moves it to the local trash folder,
                // so only emptying that trash removes anything for good.
                let folder = match &target {
                    MoveTarget::Role(role) => match self.store.folder_by_role(&account_id, *role)? {
                        Some(found) => found,
                        None => {
                            let name = role.as_str();
                            let mut name = name.to_string();
                            if let Some(first) = name.get_mut(0..1) {
                                first.make_ascii_uppercase();
                            }
                            let id = self.store.upsert_folder(
                                &account_id,
                                &FolderInfo {
                                    path: &name,
                                    name: &name,
                                    role: Some(*role),
                                    delimiter: None,
                                    selectable: true,
                                    parent_ref: None,
                                },
                            )?;
                            self.store.folder(&id)?
                        }
                    },
                    MoveTarget::Folder(id) => {
                        let folder = self.store.folder(id)?;
                        if folder.account_id != account_id {
                            return Err(Error::invalid("Mail can only move to folders of its own mailbox."));
                        }
                        folder
                    }
                };
                for message in messages.iter().filter(|m| m.folder_id != folder.id) {
                    self.relocate_local(message, &folder.id)?;
                    moved.push(MovedMessage { id: message.id.clone(), from_folder_id: message.folder_id.clone() });
                }
                self.wake(&account_id);
                continue;
            }
            let jmap = self.store.account(&account_id)?.protocol == Protocol::Jmap;
            let folder = match &target {
                MoveTarget::Role(role) if jmap => {
                    let client = self.jmap_client(&account_id).await?;
                    let folder = jmap_sync::ensure_mailbox(&client, &self.store, &account_id, *role).await?;
                    self.created_folders
                        .lock()
                        .unwrap()
                        .insert((account_id.clone(), folder.path.clone()), Instant::now());
                    folder
                }
                MoveTarget::Role(role) => self.ensure_folder(&account_id, *role).await?,
                MoveTarget::Folder(id) => {
                    let folder = self.store.folder(id)?;
                    if folder.account_id != account_id {
                        return Err(Error::invalid("Mail can only move to folders of its own mailbox."));
                    }
                    if !folder.selectable {
                        return Err(Error::invalid("This folder can't hold mail."));
                    }
                    folder
                }
            };
            let mut to_move: Vec<MessageLocation> = messages.into_iter().filter(|m| m.folder_id != folder.id).collect();
            moved
                .extend(to_move.iter().map(|m| MovedMessage { id: m.id.clone(), from_folder_id: m.folder_id.clone() }));
            if jmap {
                self.move_jmap(&account_id, &to_move, &folder).await?;
                continue;
            }

            // Moved before and the old target hasn't synced: the server needs its real uid.
            self.resolve_placeholders(&mut to_move).await?;
            if to_move.iter().any(|m| m.uid <= 0) {
                return Err(Error::connection("The message is still being moved. Try again in a moment."));
            }
            self.store.move_local(&local_ids(&to_move), &folder.id)?;
            let mut done: HashSet<String> = HashSet::new();
            for ((account, path), uids) in group_by_folder(&to_move) {
                let result =
                    with_session!(self, &account, |session| imap::move_messages(session, &path, &uids, &folder.path));
                if let Err(error) = result {
                    // Put back what the server still has where it was, so sync keeps showing it there.
                    let back: Vec<MessageLocation> =
                        to_move.iter().filter(|m| !done.contains(&m.folder_path)).cloned().collect();
                    self.store.restore_locations(&back)?;
                    self.emit_changed(&locations);
                    return Err(error);
                }
                done.insert(path);
            }
            self.wake(&account_id);
        }
        self.emit_changed(&locations);
        Ok(moved)
    }

    /// New inbox mail from senders the app blocks goes straight into junk; returns the rest.
    async fn drop_blocked(&self, messages: Vec<Message>) -> Vec<Message> {
        let blocked = match self.store.blocked_senders() {
            Ok(blocked) if !blocked.is_empty() => blocked,
            _ => return messages,
        };
        let (dropped, kept): (Vec<_>, Vec<_>) =
            messages.into_iter().partition(|message| is_blocked(&blocked, &message.from.email));
        if !dropped.is_empty() {
            let ids: Vec<String> = dropped.into_iter().map(|message| message.id).collect();
            if let Err(error) = Box::pin(self.move_to(&ids, MoveTarget::Role(FolderRole::Junk))).await {
                tracing::warn!("Couldn't move mail from blocked senders into junk: {error}");
            }
        }
        kept
    }

    async fn move_jmap(&self, account_id: &str, to_move: &[MessageLocation], target: &FolderRecord) -> Result<()> {
        if !to_move.is_empty() {
            let client = self.jmap_client(account_id).await?;
            jmap_sync::move_emails(&client, &remote_ids(to_move), &target.path).await?;
            let ids = local_ids(to_move);
            if let Err(error) = self.store.set_folder(&ids, &target.id) {
                // The server has moved the mail; only our copy still says the old folder. A row
                // that keeps the old folder would make the next move skip this mail (`move_to`
                // filters by `folder_id`) and stay wrong for good. Drop it and let the next sync
                // put it back where the server has it.
                if let Err(drop_error) = self.store.delete_messages(&ids) {
                    tracing::warn!("Couldn't update or drop moved mail after a JMAP move: {drop_error}");
                }
                return Err(error);
            }
        }
        self.wake(account_id);
        Ok(())
    }

    /// Puts a local message into another local folder: the raw file follows it and takes
    /// the target folder's next uid, since local uids are per folder (and the file is
    /// named after it). In the vault the uid is the block id, so only the row moves.
    pub(super) fn relocate_local(&self, message: &MessageLocation, to_folder: &str) -> Result<u32> {
        if !self.local_plain.load(Ordering::Relaxed) {
            self.store.set_folder(std::slice::from_ref(&message.id), to_folder)?;
            return Ok(0);
        }
        let next = self.store.max_uid(to_folder)? + 1;
        let from = self.local_mail_dir.join(&message.folder_id).join(format!("{}.eml", message.uid));
        let to = self.local_mail_dir.join(to_folder).join(format!("{next}.eml"));
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if from.exists() {
            std::fs::rename(&from, &to)?;
        }
        self.store.move_local_message(&message.id, to_folder, next)?;
        Ok(next)
    }

    /// Removes mail from where it is for good, with no copy in the trash: what moving
    /// mail into the local folders leaves behind (Thunderbird does the same). Only the
    /// caller that already wrote the mail elsewhere may use it.
    pub(super) async fn destroy_in_place(&self, locations: &[MessageLocation]) -> Result<()> {
        for (account_id, messages) in by_account(locations) {
            if crate::local::is_local(&account_id) {
                for message in &messages {
                    if self.local_plain.load(Ordering::Relaxed) {
                        let _ = std::fs::remove_file(
                            self.local_mail_dir.join(&message.folder_id).join(format!("{}.eml", message.uid)),
                        );
                    } else {
                        let mut guard = self.local_vault.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(store) = guard.as_mut() {
                            let _ = store.remove_raw(message.uid as u64);
                        }
                    }
                }
            } else if self.store.account(&account_id)?.protocol == Protocol::Jmap {
                let client = self.jmap_client(&account_id).await?;
                jmap_sync::destroy_emails(&client, &remote_ids(&messages)).await?;
            } else {
                for ((_, path), uids) in group_by_folder(&messages) {
                    with_session!(self, &account_id, |session| imap::delete_permanently(session, &path, &uids))?;
                }
            }
            for message in &messages {
                self.attachments.remove_message(&message.id);
            }
            self.store.delete_messages(&local_ids(&messages))?;
            self.wake(&account_id);
        }
        self.emit_changed(locations);
        Ok(())
    }

    /// Deletes mail in the trash for good, first on the server, then here. Mail
    /// elsewhere stays, so an outdated view can never delete it by accident.
    async fn delete_forever(&self, message_ids: &[String]) -> Result<usize> {
        let locations = self.store.locations(message_ids)?;
        self.refuse_read_only(&locations)?;
        let mut deleted = 0;
        for (account_id, messages) in by_account(&locations) {
            if crate::local::is_local(&account_id) {
                // Local mail has no server: drop the file/vault block and the row.
                for message in &messages {
                    if self.local_plain.load(Ordering::Relaxed) {
                        let path = self.local_mail_dir.join(&message.folder_id).join(format!("{}.eml", message.uid));
                        let _ = std::fs::remove_file(path);
                    } else {
                        let mut guard = self.local_vault.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(store) = guard.as_mut() {
                            let _ = store.remove_raw(message.uid as u64);
                        }
                    }
                }
                self.store.delete_messages(&local_ids(&messages))?;
                deleted += messages.len();
                continue;
            }
            let is_jmap = self.store.account(&account_id)?.protocol == Protocol::Jmap;
            let trash = self.store.folder_by_role(&account_id, FolderRole::Trash)?;
            if trash.is_none() {
                continue;
            }
            let trash = trash.as_ref().expect("checked above");
            let (doomed, elsewhere): (Vec<MessageLocation>, Vec<MessageLocation>) =
                messages.into_iter().partition(|m| m.folder_id == trash.id);
            // JMAP only: a mail the server no longer has (deleted elsewhere, so a row was left
            // behind) may go too — it cannot be moved to the trash, so nothing else would ever
            // clear it. Mail the server still has outside the trash stays: an outdated view
            // deletes nothing by accident.
            let mut vanished: Vec<MessageLocation> = Vec::new();
            if is_jmap
                && !elsewhere.is_empty()
                && let Ok(client) = self.jmap_client(&account_id).await
            {
                let gone: std::collections::HashSet<String> =
                    jmap_sync::missing_emails(&client, &remote_ids(&elsewhere))
                        .await
                        .unwrap_or_default()
                        .into_iter()
                        .collect();
                vanished = elsewhere
                    .into_iter()
                    .filter(|m| m.remote_id.as_ref().is_some_and(|id| gone.contains(id)))
                    .collect();
            }
            if !vanished.is_empty() {
                self.store.delete_messages(&local_ids(&vanished))?;
                deleted += vanished.len();
                self.wake(&account_id);
            }
            if doomed.is_empty() {
                continue;
            }
            if is_jmap {
                let client = self.jmap_client(&account_id).await?;
                jmap_sync::destroy_emails(&client, &remote_ids(&doomed)).await?;
            } else {
                let mut uids: Vec<u32> = Vec::new();
                for message in &doomed {
                    match u32::try_from(message.uid).ok().filter(|uid| *uid > 0) {
                        Some(uid) => uids.push(uid),
                        // Just moved here: the trash hasn't synced yet, so the server's uid is unknown.
                        None => {
                            let moving =
                                || Error::connection("The message is still being moved. Try again in a moment.");
                            let message_id = message.message_id.as_deref().ok_or_else(moving)?;
                            let found = with_session!(self, &account_id, |session| imap::uids_with_message_id(
                                session,
                                &trash.path,
                                message_id
                            ))?;
                            // More than one copy: which is this one isn't known, so delete none.
                            let [uid] = found[..] else { return Err(moving()) };
                            uids.push(uid);
                        }
                    }
                }
                with_session!(self, &account_id, |session| imap::delete_permanently(session, &trash.path, &uids))?;
            }
            self.store.delete_messages(&local_ids(&doomed))?;
            deleted += doomed.len();
            self.wake(&account_id);
        }
        self.emit_changed(&locations);
        Ok(deleted)
    }

    async fn command_session(&self, account_id: &str) -> Result<OwnedMutexGuard<Option<ImapSession>>> {
        let commands = {
            let mut accounts = self.accounts.lock().unwrap();
            accounts.entry(account_id.to_string()).or_insert_with(Runtime::new).commands.clone()
        };
        let mut guard = commands.lock_owned().await;
        if guard.is_none() {
            let account = self.store.account(account_id)?;
            *guard = Some(self.login(&account).await?);
        }
        Ok(guard)
    }

    /// Finds the folder for a role, creating it on the server if needed.
    async fn ensure_folder(&self, account_id: &str, role: FolderRole) -> Result<FolderRecord> {
        if let Some(folder) = self.store.folder_by_role(account_id, role)? {
            return Ok(folder);
        }
        let name = match role {
            FolderRole::Archive => "Archive",
            FolderRole::Trash => "Trash",
            FolderRole::Sent => "Sent",
            FolderRole::Drafts => "Drafts",
            FolderRole::Junk => "Junk",
            FolderRole::Inbox => "INBOX",
        };
        // Servers that keep every folder below INBOX need the new one there too.
        let existing = self.store.folder_records(account_id)?;
        let namespace = folders::inbox_namespace(existing.iter().map(|f| (f.path.as_str(), f.delimiter.as_deref())));
        let path = match &namespace {
            Some(delimiter) => format!("INBOX{delimiter}{name}"),
            None => name.to_string(),
        };
        with_session!(self, account_id, |session| async { session.create(&path).await.map_err(Error::from) })
            .or_else(|error| if error.message.to_lowercase().contains("exist") { Ok(()) } else { Err(error) })?;
        self.created_folders.lock().unwrap().insert((account_id.to_string(), path.clone()), Instant::now());
        let id = self.store.upsert_folder(
            account_id,
            &FolderInfo {
                path: &path,
                name,
                role: Some(role),
                delimiter: namespace.as_deref(),
                selectable: true,
                parent_ref: None,
            },
        )?;
        self.store.folder(&id)
    }

    /// A folder UUMail just created may be missing from a listing that started
    /// before; sync keeps these paths (and the mail just moved into them).
    fn recently_created(&self, account_id: &str) -> HashSet<String> {
        let mut created = self.created_folders.lock().unwrap();
        created.retain(|_, at| at.elapsed() < Duration::from_secs(120));
        created.keys().filter(|(id, _)| id == account_id).map(|(_, path)| path.clone()).collect()
    }

    async fn sync_jmap(&self, client: &JmapClient, account_id: &str) -> Result<()> {
        let lock = Arc::clone(self.sync_locks.lock().unwrap().entry(account_id.to_string()).or_default());
        let _syncing = lock.lock().await;
        let identities_due = {
            let mut checked = self.identities_checked.lock().unwrap();
            let due = checked.get(account_id).is_none_or(|at| at.elapsed() >= IDENTITIES_EVERY);
            if due {
                checked.insert(account_id.to_string(), Instant::now());
            }
            due
        };
        if identities_due {
            match self.jmap_identities(client, account_id).await {
                Ok(found) => {
                    self.store.replace_server_identities(account_id, &found)?;
                }
                Err(error) => tracing::warn!("Couldn't load the sending identities: {error}"),
            }
        }
        let keep = self.recently_created(account_id);
        let folders_changed = jmap_sync::sync_mailboxes(client, &self.store, account_id, &keep).await?;
        let result = jmap_sync::sync_emails(client, &self.store, account_id, self.full_after()).await?;
        // Before new mail is announced, so its notification can show the code.
        let mail_changed = result.changed || !result.new_message_ids.is_empty();
        self.refresh_verification_codes(client, account_id, mail_changed).await;
        if !result.new_message_ids.is_empty() {
            let inbox = self.store.folder_by_role(account_id, FolderRole::Inbox)?.map(|f| f.id);
            let arrived: Vec<Message> = self
                .store
                .messages_by_ids(&result.new_message_ids)?
                .into_iter()
                .filter(|m| Some(&m.folder_id) == inbox.as_ref())
                .collect();
            let arrived = self.drop_blocked(arrived).await;
            if result.had_messages {
                let ids: Vec<String> = arrived.iter().map(|m| m.id.clone()).collect();
                self.queue_auto_labels(account_id, &ids);
            }
            let unseen: Vec<String> =
                arrived.into_iter().filter(|m| !m.flags.seen && result.had_messages).map(|m| m.id).collect();
            if !unseen.is_empty() {
                self.emit(EngineEvent::MailReceived { account_id: account_id.to_string(), message_ids: unseen });
            }
        }
        if folders_changed || result.changed {
            self.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        }
        if client.session.shipments && self.shipments_checked.lock().unwrap().insert(account_id.to_string()) {
            self.check_server_shipments(client, account_id).await;
        }
        self.set_status(account_id, AccountStatus::Idle);
        self.emit(EngineEvent::SyncFinished { account_id: account_id.to_string() });
        self.check_push(client, account_id).await;
        Ok(())
    }

    /// Passes on what a push says changed besides mail (settings, calendars, contacts), and says
    /// whether the mail may have changed.
    fn apply_state_change(&self, client: &JmapClient, account_id: &str, change: &StateChange) -> bool {
        if client.session.user_settings && change.may_have_changed(USER_SETTINGS) {
            let state = change.state_of(USER_SETTINGS).map(String::from);
            self.emit(EngineEvent::SettingsChanged { account_id: account_id.to_string(), state });
        }
        // Only what a push names: a quiet minute or a wake-up isn't a calendar change.
        if change.state_of("Calendar").is_some() || change.state_of("CalendarEvent").is_some() {
            if change.state_of("Calendar").is_some() {
                self.calendar_lists.lock().unwrap().remove(account_id);
            }
            self.emit(EngineEvent::CalendarChanged {});
        }
        if change.state_of("AddressBook").is_some() || change.state_of("ContactCard").is_some() {
            self.forget_contacts(account_id);
            self.emit(EngineEvent::ContactsChanged {});
        }
        if client.session.shipments && change.state_of("Shipment").is_some() {
            // The next sync (this one, as "Shipment" isn't in NOT_MAIL) looks for notifications.
            self.shipments_checked.lock().unwrap().remove(account_id);
            self.emit(EngineEvent::ShipmentsChanged { notices: Vec::new() });
        }
        // Settings, calendars and rules alone are nothing for the mail.
        !change.only(&NOT_MAIL)
    }

    async fn sync_folders(&self, session: &mut ImapSession, account: &AccountRecord) -> Result<Vec<FolderRecord>> {
        let remote = imap::list_folders(session).await?;
        let mut paths = HashSet::new();
        for folder in remote.iter().filter(|f| !f.skip_sync) {
            self.store.upsert_folder(
                &account.id,
                &FolderInfo {
                    path: &folder.path,
                    name: &folder.name,
                    role: folder.role,
                    delimiter: folder.delimiter.as_deref(),
                    selectable: folder.selectable,
                    parent_ref: None,
                },
            )?;
            paths.insert(folder.path.clone());
        }
        paths.extend(self.recently_created(&account.id));
        self.store.retain_folders(&account.id, &paths)?;
        let mut folders: Vec<FolderRecord> =
            self.store.folder_records(&account.id)?.into_iter().filter(|f| f.selectable).collect();
        folders.sort_by_key(|f| match f.role {
            Some(FolderRole::Inbox) => 0,
            Some(FolderRole::Sent) => 1,
            Some(FolderRole::Drafts) => 2,
            Some(FolderRole::Archive) => 3,
            None => 4,
            Some(FolderRole::Junk) => 5,
            Some(FolderRole::Trash) => 6,
        });
        Ok(folders)
    }

    async fn sync_one(&self, session: &mut ImapSession, folder: &FolderRecord) -> Result<bool> {
        let result = imap::sync_folder(session, &self.store, folder, self.full_after()).await?;
        if folder.role == Some(FolderRole::Inbox) && !result.new_message_ids.is_empty() {
            let arrived = self.drop_blocked(self.store.messages_by_ids(&result.new_message_ids)?).await;
            if result.had_messages {
                let ids: Vec<String> = arrived.iter().map(|m| m.id.clone()).collect();
                self.queue_auto_labels(&folder.account_id, &ids);
            }
            let unseen: Vec<String> =
                arrived.into_iter().filter(|m| !m.flags.seen && result.had_messages).map(|m| m.id).collect();
            if !unseen.is_empty() {
                self.emit(EngineEvent::MailReceived { account_id: folder.account_id.clone(), message_ids: unseen });
            }
        }
        Ok(result.changed)
    }

    async fn full_sync(&self, session: &mut ImapSession, account: &AccountRecord) -> Result<()> {
        let folders = self.sync_folders(session, account).await?;
        let total = folders.len().max(1) as f32;
        for (index, folder) in folders.iter().enumerate() {
            self.set_status(&account.id, AccountStatus::Syncing { progress: Some(index as f32 / total) });
            if self.sync_one(session, folder).await? {
                self.emit(EngineEvent::MailChanged { account_id: account.id.clone() });
            }
        }
        self.set_status(&account.id, AccountStatus::Idle);
        self.emit(EngineEvent::SyncFinished { account_id: account.id.clone() });
        Ok(())
    }
}

async fn sync_loop(inner: Arc<Inner>, account_id: String, wake: Arc<Notify>) {
    let mut failures: u32 = 0;
    loop {
        match run_account(&inner, &account_id, &wake).await {
            Ok(()) => return,
            Err(error) => {
                if inner.store.account(&account_id).is_err() {
                    return;
                }
                failures = failures.saturating_add(1);
                tracing::warn!("Sync of {account_id} failed: {error}");
                // Sign in to JMAP again next time, in case the session changed.
                inner.jmap.lock().await.remove(&account_id);
                let status = match error.code {
                    ErrorCode::ConnectionFailed => AccountStatus::Offline,
                    ErrorCode::AuthFailed => AccountStatus::AuthFailed { message: error.message.clone() },
                    _ => AccountStatus::Error { message: error.message.clone() },
                };
                inner.set_status(&account_id, status);
                let delay = Duration::from_secs((5u64 << failures.min(6)).min(300));
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = wake.notified() => {}
                }
            }
        }
    }
}

/// JMAP: sync, then wait for a push, a wake-up or the next regular check.
async fn run_jmap_account(inner: &Arc<Inner>, account_id: &str, wake: &Notify) -> Result<()> {
    inner.set_status(account_id, AccountStatus::Syncing { progress: None });
    let client = inner.jmap_client(account_id).await?;
    inner.sync_jmap(&client, account_id).await?;
    jmap_shared_ops::check_shares(inner, &client, account_id).await;
    let mut push = None;
    loop {
        if push.is_none() {
            push = client.push().await.unwrap_or_else(|error| {
                tracing::warn!("No push for {account_id}, checking every minute: {error}");
                None
            });
            // Catch what changed while the push connection was being opened.
            if push.is_some() {
                inner.sync_jmap(&client, account_id).await?;
                // The page reads the shared settings again too: it may have changes waiting.
                if client.session.user_settings {
                    inner.emit(EngineEvent::SettingsChanged { account_id: account_id.to_string(), state: None });
                }
            }
        }
        let outcome = tokio::select! {
            changed = async {
                match push.as_mut() {
                    Some(stream) => stream.changed().await,
                    None => {
                        tokio::time::sleep(JMAP_POLL_EVERY).await;
                        Ok(StateChange::default())
                    }
                }
            } => changed,
            _ = wake.notified() => Ok(StateChange::default()),
            _ = tokio::time::sleep(FULL_SYNC_EVERY) => Ok(StateChange::default()),
        };
        match outcome {
            Ok(change) => {
                if !inner.apply_state_change(&client, account_id, &change) {
                    continue;
                }
            }
            Err(error) => {
                tracing::debug!("Push for {account_id} ended: {error}");
                push = None;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    _ = wake.notified() => {}
                }
            }
        }
        inner.sync_jmap(&client, account_id).await?;
        jmap_shared_ops::check_shares(inner, &client, account_id).await;
    }
}

async fn run_account(inner: &Arc<Inner>, account_id: &str, wake: &Notify) -> Result<()> {
    let Ok(account) = inner.store.account(account_id) else { return Ok(()) };
    if account.protocol == Protocol::Jmap {
        return run_jmap_account(inner, account_id, wake).await;
    }
    inner.set_status(account_id, AccountStatus::Syncing { progress: None });
    let mut session = inner.login(&account).await?;
    inner.full_sync(&mut session, &account).await?;
    let mut last_full = Instant::now();

    loop {
        let Some(inbox) = inner.store.folder_by_role(account_id, FolderRole::Inbox)? else {
            tokio::select! {
                _ = tokio::time::sleep(FULL_SYNC_EVERY) => {}
                _ = wake.notified() => {}
            }
            inner.full_sync(&mut session, &account).await?;
            continue;
        };

        session.select(&inbox.path).await?;
        let mut idle = session.idle();
        idle.init().await?;
        let next_full = tokio::time::Instant::from_std(last_full + FULL_SYNC_EVERY);
        let full = {
            let (wait, stop) = idle.wait_with_timeout(IDLE_TIMEOUT);
            tokio::pin!(wait);
            let full = tokio::select! {
                response = &mut wait => {
                    response?;
                    false
                }
                _ = wake.notified() => true,
                _ = tokio::time::sleep_until(next_full) => true,
            };
            if full {
                // Interrupt IDLE cleanly before sending DONE.
                drop(stop);
                let _ = wait.await;
            }
            full
        };
        session = idle.done().await?;

        if full || last_full.elapsed() >= FULL_SYNC_EVERY {
            inner.full_sync(&mut session, &account).await?;
            last_full = Instant::now();
        } else if inner.sync_one(&mut session, &inbox).await? {
            inner.emit(EngineEvent::MailChanged { account_id: account_id.to_string() });
        }
    }
}

/// The longest host a one-click failure names.
const ONE_CLICK_HOST_LIMIT: usize = 100;

/// Sends the RFC 8058 one-click request. A refusal comes back as a short reason that is safe to
/// show: the host and what it answered, never the error's own text (which can carry the whole
/// link, tokens and all) nor anything the server wrote.
async fn one_click_post(client: &reqwest::Client, url: url::Url) -> std::result::Result<(), String> {
    let host: String = url
        .host_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_graphic())
        .take(ONE_CLICK_HOST_LIMIT)
        .collect();
    let host = if host.is_empty() { "The sender's server".to_string() } else { host };
    let answer = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body("List-Unsubscribe=One-Click")
        .send()
        .await;
    match answer {
        Ok(response) if response.status().is_success() => Ok(()),
        Ok(response) if response.status().is_redirection() => {
            Err(format!("{host} sent a redirect instead of taking it."))
        }
        Ok(response) => Err(format!("{host} answered {}.", response.status().as_u16())),
        Err(error) if error.is_timeout() => Err(format!("{host} didn't answer in time.")),
        Err(_) => Err(format!("{host} couldn't be reached.")),
    }
}

/// The way that is left besides the one click: a mail where the header has a usable address,
/// else the sender's page.
fn unsubscribe_fallback(options: &Unsubscribe) -> Option<UnsubscribeFallback> {
    if options.mailto.as_deref().and_then(unsubscribe_mail).is_some() {
        Some(UnsubscribeFallback::Mail)
    } else if options.url.is_some() {
        Some(UnsubscribeFallback::Page)
    } else {
        None
    }
}

/// What unsubscribing by mail sends.
#[derive(Debug, PartialEq, Eq)]
struct UnsubscribeMail {
    address: String,
    subject: String,
}

const UNSUBSCRIBE_SUBJECT_LIMIT: usize = 200;

/// Reads the `mailto:` form of `List-Unsubscribe`.
///
/// Every part of that header was written by whoever sent the mail, and what comes out of it is a
/// message sent from the reader's own account. So only two pieces are taken, and both are held to
/// something: one address that really is a single address, and a subject on one line (list
/// managers match on it). The body is never taken. The web app's `unsubscribeMail` follows the
/// same rules, and so does the dialog that names the address before anything is sent.
fn unsubscribe_mail(mailto: &str) -> Option<UnsubscribeMail> {
    let target = url::Url::parse(mailto).ok()?;
    if target.scheme() != "mailto" {
        return None;
    }
    let address = percent_encoding::percent_decode_str(target.path()).decode_utf8().ok()?.trim().to_string();
    // One recipient, and nothing in it that could turn into a second one or into a header of its own.
    if address
        .contains(|c: char| c == ',' || c.is_whitespace() || c.is_control() || is_format_char(c) || "<>;\"".contains(c))
        || address.parse::<lettre::Address>().is_err()
    {
        return None;
    }
    // A domain name with a dot, like the dialog wants before it names the address: never an IP
    // address or a bare host name, which the dialog wouldn't show.
    let domain = address.rsplit_once('@').map(|(_, domain)| domain).unwrap_or_default();
    if domain.starts_with('[') || domain.split('.').count() < 2 || domain.split('.').any(str::is_empty) {
        return None;
    }
    let subject = target
        .query_pairs()
        .find(|(key, _)| key.eq_ignore_ascii_case("subject"))
        .map(|(_, value)| value.split_whitespace().collect::<Vec<_>>().join(" "))
        .map(|subject| subject.chars().take(UNSUBSCRIBE_SUBJECT_LIMIT).collect::<String>())
        .filter(|subject| !subject.is_empty())
        .unwrap_or_else(|| "unsubscribe".to_string());
    Some(UnsubscribeMail { address, subject })
}

/// Unicode format characters (category Cf): they show nothing, and in an address the dialog names
/// before the mail goes, direction or zero-width characters would make it read as another one
/// (webmail security-audit W-30).
fn is_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

/// A winmail.dat as a stored attachment: mail stored before winmail.dat was read.
fn is_tnef_file(attachment: &Attachment) -> bool {
    let kind = attachment.mime_type.to_ascii_lowercase();
    kind == "application/ms-tnef"
        || kind == "application/vnd.ms-tnef"
        || attachment.filename.trim().eq_ignore_ascii_case("winmail.dat")
}

/// Mails read once more this run for their winmail.dat; one that still has it (a damaged one)
/// isn't asked for again.
fn reread_tnef() -> &'static Mutex<HashSet<String>> {
    static READ: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    READ.get_or_init(|| Mutex::new(HashSet::new()))
}

#[cfg(test)]
mod tests {

    #[test]
    fn unsubscribing_by_mail_takes_one_address_and_a_subject() {
        let mail = |address: &str, subject: &str| {
            Some(UnsubscribeMail { address: address.to_string(), subject: subject.to_string() })
        };
        assert_eq!(unsubscribe_mail("mailto:leave@list.example"), mail("leave@list.example", "unsubscribe"));
        assert_eq!(
            unsubscribe_mail("mailto:leave@list.example?subject=unsubscribe%20a1b2"),
            mail("leave@list.example", "unsubscribe a1b2")
        );
        // Never text somebody else wrote.
        let target = unsubscribe_mail("mailto:leave@list.example?subject=bye&body=I%20quit%2C%20and%20here%20is%20why");
        assert_eq!(target, mail("leave@list.example", "bye"));
    }

    #[test]
    fn unsubscribing_by_mail_keeps_the_subject_to_one_short_line() {
        let subject = |mailto: &str| unsubscribe_mail(mailto).unwrap().subject;
        assert_eq!(subject("mailto:leave@list.example?subject=one%0D%0Atwo"), "one two");
        assert_eq!(subject(&format!("mailto:leave@list.example?subject={}", "x".repeat(500))).chars().count(), 200);
        assert_eq!(subject(&format!("mailto:leave@list.example?subject={}", "ü".repeat(300))), "ü".repeat(200));
        assert_eq!(subject("mailto:leave@list.example?subject=%20%20"), "unsubscribe");
    }

    #[test]
    fn unsubscribing_by_mail_refuses_anything_but_one_plain_address() {
        for mailto in [
            // A second recipient smuggled into the header.
            "mailto:leave@list.example,boss@work.example",
            "mailto:leave@list.example%2Cboss@work.example",
            // A line break, which would become a header of its own further down the line.
            "mailto:leave@list.example%0D%0Abcc:boss@work.example",
            "mailto:Name%20%3Cleave@list.example%3E",
            // A domain without a dot or an IP address: the dialog, which names the address first,
            // wouldn't show it, so nothing may be sent there either.
            "mailto:leave@intranet",
            "mailto:leave@[192.0.2.1]",
            "mailto:leave@list.example.",
            "mailto:not-an-address",
            // Invisible characters that would make the named address read as another one (W-30).
            "mailto:leave%E2%80%AE@list.example",
            "mailto:le%E2%80%8Bave@list.example",
            "mailto:leave@list%C2%AD.example",
            "mailto:",
            "https://list.example/leave",
            "javascript:alert(1)",
            "not a url at all",
            // Invisible characters would make the dialog name another address (W-30).
            "mailto:leave%E2%80%AE@list.example",
            "mailto:le%E2%80%8Bave@list.example",
            "mailto:leave@list%C2%AD.example",
            "mailto:leave@list%E2%80%8D.example",
        ] {
            assert_eq!(unsubscribe_mail(mailto), None, "{mailto}");
        }
    }

    /// A sender's server for one request: answers with `status` (or never, for `None`) and hands
    /// back what it was sent.
    async fn one_click_server(status: Option<&'static str>) -> (url::Url, tokio::sync::oneshot::Receiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = url::Url::parse(&format!("http://{}/u?token=secret123", listener.local_addr().unwrap())).unwrap();
        let (sent, received) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(str::to_string))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break;
                    }
                }
                let n = socket.read(&mut buffer).await.unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..n]);
            }
            let _ = sent.send(String::from_utf8_lossy(&request).to_string());
            match status {
                Some(status) => {
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                    );
                    socket.write_all(answer.as_bytes()).await.unwrap();
                }
                // Holds the line open and says nothing until the client gives up.
                None => {
                    let _ = socket.read(&mut buffer).await;
                }
            }
        });
        (url, received)
    }

    fn one_click_client(timeout: Duration) -> reqwest::Client {
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(timeout).build().unwrap()
    }

    #[tokio::test]
    async fn one_click_posts_the_rfc_8058_body_and_takes_a_2xx() {
        let (url, received) = one_click_server(Some("200 OK")).await;
        assert_eq!(one_click_post(&one_click_client(Duration::from_secs(10)), url).await, Ok(()));
        let request = received.await.unwrap();
        assert!(request.starts_with("POST /u?token=secret123 "), "{request}");
        assert!(request.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"));
        assert!(request.ends_with("\r\n\r\nList-Unsubscribe=One-Click"), "{request}");
    }

    #[tokio::test]
    async fn a_refused_one_click_says_who_and_what_but_never_the_link() {
        for (status, said) in [("503 Service Unavailable", "answered 503."), ("404 Not Found", "answered 404.")] {
            let (url, _) = one_click_server(Some(status)).await;
            let reason = one_click_post(&one_click_client(Duration::from_secs(10)), url).await.unwrap_err();
            assert_eq!(reason, format!("127.0.0.1 {said}"));
        }
        // A redirect is not followed, so the request can't be sent on into the local network.
        let (url, _) = one_click_server(Some("302 Found")).await;
        let reason = one_click_post(&one_click_client(Duration::from_secs(10)), url).await.unwrap_err();
        assert_eq!(reason, "127.0.0.1 sent a redirect instead of taking it.");
        assert!(!reason.contains("secret123"));
    }

    #[tokio::test]
    async fn a_one_click_nobody_answers_says_so() {
        let (url, _) = one_click_server(None).await;
        let reason = one_click_post(&one_click_client(Duration::from_millis(300)), url).await.unwrap_err();
        assert_eq!(reason, "127.0.0.1 didn't answer in time.");

        // Nobody listening at all.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = url::Url::parse(&format!("http://{}/u?token=secret123", listener.local_addr().unwrap())).unwrap();
        drop(listener);
        let reason = one_click_post(&one_click_client(Duration::from_secs(10)), url).await.unwrap_err();
        assert_eq!(reason, "127.0.0.1 couldn't be reached.");
    }

    #[test]
    fn a_refused_one_click_offers_the_mail_then_the_page() {
        let options = |url: Option<&str>, mailto: Option<&str>| Unsubscribe {
            one_click: true,
            url: url.map(str::to_string),
            mailto: mailto.map(str::to_string),
        };
        let page = Some("https://list.example/u");
        assert_eq!(
            unsubscribe_fallback(&options(page, Some("mailto:leave@list.example"))),
            Some(UnsubscribeFallback::Mail)
        );
        // An address the mail would never go to is no way at all.
        assert_eq!(
            unsubscribe_fallback(&options(page, Some("mailto:le%E2%80%8Bave@list.example"))),
            Some(UnsubscribeFallback::Page)
        );
        assert_eq!(unsubscribe_fallback(&options(None, Some("mailto:a@b,c@list.example"))), None);
        assert_eq!(unsubscribe_fallback(&options(None, None)), None);
    }

    #[test]
    fn a_refused_one_click_reads_as_such() {
        let outcome = UnsubscribeOutcome::OneClickFailed {
            reason: "list.example answered 503.".into(),
            fallback: Some(UnsubscribeFallback::Mail),
        };
        assert_eq!(
            serde_json::to_value(&outcome).unwrap(),
            serde_json::json!({ "kind": "oneClickFailed", "reason": "list.example answered 503.", "fallback": "mail" })
        );
        let outcome = UnsubscribeOutcome::OneClickFailed { reason: String::new(), fallback: None };
        assert_eq!(serde_json::to_value(&outcome).unwrap()["fallback"], serde_json::Value::Null);
    }

    #[test]
    fn shared_mailboxes_sign_in_under_their_own_address() {
        // A shared mailbox in Microsoft 365: opened with its address, someone else"s token.
        assert_eq!(oauth_mailbox("team@example-company.de", "alex@example-company.de"), "team@example-company.de");
        // Accounts whose username is a bare login name keep using their own address,
        // because XOAUTH2 needs an address there.
        assert_eq!(oauth_mailbox("alex", "alex@example-company.de"), "alex@example-company.de");
    }
    use super::*;

    #[tokio::test]
    async fn app_link_sign_in_only_takes_its_own_link() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        assert!(!engine.finish_sign_in("app.uumail://oauth?code=1&state=2"), "no app link set up");
        engine.use_oauth_app_link("app.uumail://oauth");
        let (sender, mut receiver) = tokio::sync::mpsc::channel(SIGN_IN_LINK_QUEUE);
        *engine.inner.pending_sign_in.lock().unwrap() = Some(sender);
        assert!(!engine.finish_sign_in("https://evil.example/?code=1"));
        assert!(!engine.finish_sign_in("app.uumail://oauthx?code=1"));
        // A forged link doesn't use up the slot: the real one still gets through afterwards.
        assert!(engine.finish_sign_in("app.uumail://oauth?code=evil&state=guess"));
        assert!(engine.finish_sign_in("app.uumail://oauth?code=1&state=2"));
        assert_eq!(receiver.recv().await.unwrap(), "app.uumail://oauth?code=evil&state=guess");
        assert_eq!(receiver.recv().await.unwrap(), "app.uumail://oauth?code=1&state=2");
        // Flooding only fills the small queue.
        let flood = (0..100).filter(|_| engine.finish_sign_in("app.uumail://oauth?state=x")).count();
        assert_eq!(flood, SIGN_IN_LINK_QUEUE);
    }

    #[tokio::test]
    async fn a_blank_new_password_is_refused_without_touching_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Arc::new(crate::secrets::MemorySecrets::default());
        secrets.set("m", &Secret::Password { password: "old".into() }).unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: secrets.clone(),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        let server = ServerSettings { host: "mail.example.org".into(), port: 993, security: Security::Tls };
        engine
            .inner
            .store
            .insert_account(&AccountRecord {
                id: "m".into(),
                name: "Work".into(),
                email: "alex@example.org".into(),
                display_name: "Alex".into(),
                color: AccountColor::Sky,
                auth: AuthKind::Password,
                username: "alex@example.org".into(),
                imap: server.clone(),
                smtp: server,
                protocol: Protocol::Imap,
                jmap_url: None,
            })
            .unwrap();
        assert!(engine.set_account_password("m", "   ").await.unwrap_err().code == ErrorCode::InvalidInput);
        assert_eq!(secrets.get("m").unwrap(), Secret::Password { password: "old".into() });
        // An unknown account cannot have its password changed either, and nothing is written.
        assert!(engine.set_account_password("missing", "new").await.is_err());
        assert_eq!(secrets.get("m").unwrap(), Secret::Password { password: "old".into() });
    }

    #[test]
    fn an_auth_failure_is_its_own_status() {
        // The client shows the password question for this state, not for a network error.
        let status = AccountStatus::AuthFailed { message: "Authentication failed".into() };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["state"], "authFailed");
        assert_eq!(json["message"], "Authentication failed");
        assert_ne!(
            json,
            serde_json::to_value(AccountStatus::Error { message: "Authentication failed".into() }).unwrap()
        );
    }

    #[tokio::test]
    async fn device_signatures_for_a_domain_or_every_domain() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        let server = ServerSettings { host: "mail.example.org".into(), port: 993, security: Security::Tls };
        engine
            .inner
            .store
            .insert_account(&AccountRecord {
                id: "m".into(),
                name: "Work".into(),
                email: "alex@Example.org".into(),
                display_name: "Alex".into(),
                color: AccountColor::Sky,
                auth: AuthKind::Password,
                username: "alex@example.org".into(),
                imap: server.clone(),
                smtp: server,
                protocol: Protocol::Imap,
                jmap_url: None,
            })
            .unwrap();
        let signature = |email: &str| Signature {
            id: String::new(),
            email: email.into(),
            name: String::new(),
            html: "<p>{name}</p>".into(),
            for_new: true,
            for_replies: true,
        };
        assert_eq!(engine.save_signature(signature(" @EXAMPLE.org ")).unwrap().email, "@example.org");
        assert_eq!(engine.save_signature(signature("*")).unwrap().email, "*");
        assert_eq!(engine.save_signature(signature("ALEX@example.org")).unwrap().email, "alex@Example.org");
        for unknown in ["@other.example", "@", "other@example.org", "**"] {
            assert!(engine.save_signature(signature(unknown)).is_err(), "{unknown}");
        }
        assert_eq!(engine.list_signatures().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn oauth_tokens_only_go_to_the_providers_servers() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Arc::new(crate::secrets::MemorySecrets::default());
        let opened = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = opened.clone();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: secrets.clone(),
            open_url: Arc::new(move |url| seen.lock().unwrap().push(url.to_string())),
            recognizer: None,
        })
        .unwrap();
        let lookalike = ServerSettings { host: "outlook.example.org".into(), port: 993, security: Security::Tls };
        let microsoft_smtp =
            ServerSettings { host: "smtp.office365.com".into(), port: 587, security: Security::Starttls };

        // What a discovery answer from someone other than Microsoft could suggest.
        let new = NewAccount {
            display_name: "Alex".into(),
            email: "alex@example.org".into(),
            auth: AuthKind::Microsoft,
            password: None,
            imap: lookalike.clone(),
            smtp: microsoft_smtp.clone(),
            username: "alex@example.org".into(),
            color: AccountColor::Sky,
            protocol: Protocol::Imap,
            jmap_url: None,
            sign_in_as: None,
            account_name: None,
            app_password_name: None,
        };
        let error = engine.add_account(new).await.unwrap_err();
        assert_eq!(error.code, crate::error::ErrorCode::InvalidInput, "{error:?}");
        assert!(opened.lock().unwrap().is_empty(), "the sign-in page never opened");

        // A mailbox saved that way earlier doesn't get a token either, not even a fresh one.
        let record = AccountRecord {
            id: "m".into(),
            name: "Work".into(),
            email: "alex@example.org".into(),
            display_name: "Alex".into(),
            color: AccountColor::Sky,
            auth: AuthKind::Microsoft,
            username: "alex@example.org".into(),
            imap: lookalike,
            smtp: microsoft_smtp,
            protocol: Protocol::Imap,
            jmap_url: None,
        };
        engine.inner.store.insert_account(&record).unwrap();
        secrets.set("m", &Secret::oauth("r", None)).unwrap();
        engine
            .inner
            .tokens
            .lock()
            .await
            .insert("m".into(), ("cached".into(), Instant::now() + Duration::from_secs(3600)));
        let error = engine.inner.credential(&record).await.err().unwrap();
        assert_eq!(error.code, crate::error::ErrorCode::InvalidInput, "{error:?}");
    }

    #[test]
    fn blocks_addresses_and_whole_domains() {
        let blocked = vec!["spam@shop.example".to_string(), "@werbung.example".to_string()];
        assert!(is_blocked(&blocked, "Spam@Shop.example"));
        assert!(!is_blocked(&blocked, "hilfe@shop.example"));
        assert!(is_blocked(&blocked, "news@werbung.example"));
        assert!(is_blocked(&blocked, "news@mail.werbung.example"), "subdomains too");
        assert!(!is_blocked(&blocked, "leni@keinewerbung.example"));
    }

    #[test]
    fn only_a_jmap_address_on_the_mail_servers_site_gets_the_password() {
        let record = |protocol, jmap_url: &str| AccountRecord {
            id: "m".into(),
            name: "Work".into(),
            email: "mini@mailhost.example".into(),
            display_name: "Mini".into(),
            color: AccountColor::Sky,
            auth: AuthKind::Password,
            username: "mini@mailhost.example".into(),
            imap: ServerSettings { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls },
            smtp: ServerSettings { host: "smtp.mailhost.example".into(), port: 465, security: Security::Tls },
            protocol,
            jmap_url: Some(jmap_url.into()),
        };
        let own = record(Protocol::Imap, "https://jmap.mailhost.example/.well-known/jmap");
        assert_eq!(trusted_jmap_url(&own), Some("https://jmap.mailhost.example/.well-known/jmap"));
        // What only the domain's website named before CC-7: never switched to, never used for pictures.
        let elsewhere = record(Protocol::Imap, "https://collector.example.net/.well-known/jmap");
        assert_eq!(trusted_jmap_url(&elsewhere), None);
        // The address a JMAP mailbox signs in with is its own choice.
        let chosen = record(Protocol::Jmap, "https://collector.example.net/.well-known/jmap");
        assert!(trusted_jmap_url(&chosen).is_some());
    }

    #[tokio::test]
    async fn local_vault_lifecycle() {
        use ed25519_dalek::SigningKey;
        use uumail_license::{self, Payload};
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        let seed = [55u8; 32];
        let signing = SigningKey::from_bytes(&seed);
        let public = signing.verifying_key().to_bytes();
        let payload = Payload {
            v: 1,
            id: "T".into(),
            customer: "C".into(),
            edition: "pro".into(),
            features: vec![uumail_license::FEATURE_LOCAL_VAULT.into()],
            issued_at: 1000,
            expires_at: 2000,
            machine: String::new(),
        };
        let license = uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap();
        assert!(!engine.local_vault_ready());
        engine.setup_local_vault(b"pw", &license, &public, None, 1500).unwrap();
        assert!(engine.local_vault_ready());
        // The local account is hidden from normal account loops but the folders exist.
        assert!(engine.inner.store.accounts().unwrap().is_empty());
        assert_eq!(engine.list_local_folders().unwrap().len(), 4);
        engine.lock_local_vault();
        assert!(!engine.local_vault_ready());
        engine.unlock_local_vault(b"pw").unwrap();
        assert!(engine.local_vault_ready());
        engine.lock_local_vault();
        engine.unlock_local_vault(b"wrong").unwrap_err();
        assert!(!engine.local_vault_ready());
    }

    #[tokio::test]
    async fn copy_to_local_requires_unlocked_vault_and_local_folder() {
        use ed25519_dalek::SigningKey;
        use uumail_license::{self, Payload};
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        // Locked: refuse before touching anything.
        assert!(engine.copy_to_local(&["x".into()], "f").await.is_err());
        let seed = [66u8; 32];
        let signing = SigningKey::from_bytes(&seed);
        let public = signing.verifying_key().to_bytes();
        let payload = Payload {
            v: 1,
            id: "T".into(),
            customer: "C".into(),
            edition: "pro".into(),
            features: vec![uumail_license::FEATURE_LOCAL_VAULT.into()],
            issued_at: 1000,
            expires_at: 2000,
            machine: String::new(),
        };
        let license = uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap();
        engine.setup_local_vault(b"pw", &license, &public, None, 1500).unwrap();
        // A non-local folder id is refused.
        assert!(engine.copy_to_local(&["x".into()], "not-local").await.is_err());
    }

    #[tokio::test]
    async fn migration_manifest_mirrors_into_main_store() {
        use ed25519_dalek::SigningKey;
        use uumail_license::{self, Payload};
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        let seed = [77u8; 32];
        let signing = SigningKey::from_bytes(&seed);
        let public = signing.verifying_key().to_bytes();
        let payload = Payload {
            v: 1,
            id: "T".into(),
            customer: "C".into(),
            edition: "pro".into(),
            features: vec![uumail_license::FEATURE_LOCAL_VAULT.into()],
            issued_at: 1000,
            expires_at: 2000,
            machine: String::new(),
        };
        let license = uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap();
        engine.setup_local_vault(b"pw", &license, &public, None, 1500).unwrap();
        // Put one raw block in the vault and write a manifest line for it.
        let raw = b"From: a@b.c\r\nSubject: Migrated\r\nMessage-ID: <mig@x>\r\nDate: Sat, 27 Jun 2026 07:37:28 +0800\r\n\r\nbody";
        let block = {
            let mut guard = engine.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_mut().unwrap().put_raw(raw).unwrap()
        };
        let manifest = dir.path().join("manifest.jsonl");
        let line = serde_json::json!({
            "local_id": "vault-1", "raw_block": block, "folder": "INBOX",
            "subject": "Migrated", "sender": "a@b.c", "date": 1782512248i64,
            "message_id": "mig@x", "seen": true, "flagged": false, "answered": false
        });
        std::fs::write(&manifest, format!("{line}\n")).unwrap();
        let n = engine.import_migration_manifest(&manifest).unwrap();
        assert_eq!(n, 1);
        // The mirrored message is visible through normal store queries.
        let folders = engine.list_local_folders().unwrap();
        let inbox = folders.iter().find(|f| f.name == "INBOX").unwrap();
        let ids = engine.inner.store.account_message_ids(crate::local::LOCAL_ACCOUNT_ID).unwrap();
        assert_eq!(ids.len(), 1);
        let _ = inbox;
    }

    #[tokio::test]
    async fn plain_local_folders_work_without_license() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        assert!(!engine.local_folders_ready());
        engine.setup_plain_local_folders().unwrap();
        assert!(engine.local_folders_ready());
        assert!(!engine.local_vault_ready()); // no encryption, no license
        let folders = engine.list_local_folders().unwrap();
        let inbox = folders.iter().find(|f| f.name == "INBOX").unwrap();
        // The local account is surfaced in the account list even without a vault.
        assert!(engine.list_accounts().unwrap().iter().any(|a| a.id == crate::local::LOCAL_ACCOUNT_ID));
        // Raw file path follows uid; a missing file reports NotFound rather than panicking.
        let loc = crate::store::MessageLocation {
            id: "x".into(),
            account_id: crate::local::LOCAL_ACCOUNT_ID.into(),
            folder_id: inbox.id.clone(),
            folder_path: "INBOX".into(),
            uid: 42,
            message_id: None,
            remote_id: None,
            blob_id: None,
        };
        assert!(matches!(engine.inner.raw_message(&loc).await, Err(e) if e.code == ErrorCode::NotFound));
        let _ = inbox;
    }

    #[tokio::test]
    async fn plain_local_folder_crud() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        engine.setup_plain_local_folders().unwrap();
        let acc = crate::local::LOCAL_ACCOUNT_ID;
        let id = engine.create_folder(Some(acc), "Projects", None).await.unwrap();
        assert!(engine.list_local_folders().unwrap().iter().any(|f| f.id == id && f.name == "Projects"));
        engine.rename_folder(&id, "Work").await.unwrap();
        assert!(engine.list_local_folders().unwrap().iter().any(|f| f.id == id && f.name == "Work"));
        let child = engine.create_folder(Some(acc), "Client A", Some(&id)).await.unwrap();
        engine.delete_folder(&child).await.unwrap();
        engine.delete_folder(&id).await.unwrap();
        assert!(!engine.list_local_folders().unwrap().iter().any(|f| f.id == id));
    }

    #[tokio::test]
    async fn moving_inside_local_folders_moves_the_row() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        engine.setup_plain_local_folders().unwrap();
        let acc = crate::local::LOCAL_ACCOUNT_ID;
        let inbox = engine.list_local_folders().unwrap().into_iter().find(|f| f.name == "INBOX").unwrap();
        let archive = engine.create_folder(Some(acc), "Archive", None).await.unwrap();

        // A message already in the local inbox (a .eml file and its row).
        let raw = b"From: a@b.c\r\nSubject: Keep me\r\nMessage-ID: <keep@x>\r\n\r\nbody";
        std::fs::create_dir_all(engine.inner.local_mail_dir.join(&inbox.id)).unwrap();
        std::fs::write(engine.inner.local_mail_dir.join(&inbox.id).join("7.eml"), raw).unwrap();
        let parsed = crate::mime::parse(raw);
        let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
        let id = engine
            .inner
            .store
            .insert_message(acc, &inbox.id, 7, flags, raw.len() as u64, None, &parsed)
            .unwrap()
            .unwrap();

        let moved = engine.move_to_local(std::slice::from_ref(&id), &archive).await.unwrap();
        assert_eq!(moved, vec![id.clone()]);
        // One row, now in the new folder, and its raw file moved along under the new uid.
        let found = engine.inner.store.messages_by_ids(std::slice::from_ref(&id)).unwrap();
        assert_eq!(found.len(), 1, "no copy was left in the old folder");
        assert_eq!(found[0].folder_id, archive);
        assert!(!engine.inner.local_mail_dir.join(&inbox.id).join("7.eml").exists());
        // Its new uid is the target folder's next one, and the file is named after it.
        let loc = engine.inner.store.locations(std::slice::from_ref(&id)).unwrap().pop().unwrap();
        let moved_file = engine.local_mail_file(&archive, u32::try_from(loc.uid).unwrap());
        assert!(moved_file.exists(), "{}", moved_file.display());
        assert_eq!(std::fs::read(&moved_file).unwrap(), raw);
    }

    #[tokio::test]
    async fn local_raw_files_never_collide_across_folders() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        engine.setup_plain_local_folders().unwrap();
        let acc = crate::local::LOCAL_ACCOUNT_ID;
        let folders = engine.list_local_folders().unwrap();
        let inbox = folders.iter().find(|f| f.name == "INBOX").unwrap().id.clone();
        let sent = folders.iter().find(|f| f.name == "Sent").unwrap().id.clone();
        // Same uid in two folders: the files must be different ones.
        assert_ne!(engine.local_mail_file(&inbox, 1), engine.local_mail_file(&sent, 1));

        for (folder, subject) in [(&inbox, "In the inbox"), (&sent, "In sent")] {
            let path = engine.local_mail_file(folder, 1);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let raw = format!("From: a@b.c\r\nSubject: {subject}\r\nMessage-ID: <{folder}@x>\r\n\r\nbody");
            std::fs::write(&path, raw.as_bytes()).unwrap();
            let parsed = crate::mime::parse(raw.as_bytes());
            let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
            engine.inner.store.insert_message(acc, folder, 1, flags, raw.len() as u64, None, &parsed).unwrap();
        }
        // Reading each one gives its own mail back.
        for (folder, want) in [(&inbox, "In the inbox"), (&sent, "In sent")] {
            let id = engine.inner.store.id_by_uid(folder, 1).unwrap().unwrap();
            let loc = crate::store::MessageLocation {
                id: id.clone(),
                account_id: acc.into(),
                folder_id: folder.clone(),
                folder_path: String::new(),
                uid: 1,
                message_id: None,
                remote_id: None,
                blob_id: None,
            };
            let raw = engine.inner.raw_message(&loc).await.unwrap();
            let text = String::from_utf8_lossy(&raw);
            assert!(text.contains(want), "{text}");
        }
    }

    #[tokio::test]
    async fn emptying_the_local_trash_leaves_other_local_folders_alone() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        engine.setup_plain_local_folders().unwrap();
        let acc = crate::local::LOCAL_ACCOUNT_ID;
        let folders = engine.list_local_folders().unwrap();
        let inbox = folders.iter().find(|f| f.name == "INBOX").unwrap().id.clone();
        let trash = folders.iter().find(|f| f.name == "Trash").unwrap().id.clone();

        let put = |folder: &str, uid: u32, subject: &str| {
            let path = engine.local_mail_file(folder, uid);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let raw = format!("From: a@b.c\r\nSubject: {subject}\r\nMessage-ID: <{folder}{uid}@x>\r\n\r\nbody");
            std::fs::write(&path, raw.as_bytes()).unwrap();
            let parsed = crate::mime::parse(raw.as_bytes());
            let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
            engine.inner.store.insert_message(acc, folder, uid, flags, raw.len() as u64, None, &parsed).unwrap();
        };
        put(&inbox, 1, "Keep me");
        put(&inbox, 2, "Keep me too");
        put(&trash, 1, "Throw me");

        engine.empty_folder(&trash).await.unwrap();

        // The trash is empty; the inbox still has its two mails and their files.
        assert!(engine.inner.store.folder_message_ids(&trash).unwrap().is_empty());
        assert_eq!(engine.inner.store.folder_message_ids(&inbox).unwrap().len(), 2);
        assert!(engine.local_mail_file(&inbox, 1).exists());
        assert!(!engine.local_mail_file(&trash, 1).exists());
    }

    #[tokio::test]
    async fn deleting_local_mail_moves_it_to_the_local_trash() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        engine.setup_plain_local_folders().unwrap();
        let acc = crate::local::LOCAL_ACCOUNT_ID;
        let folders = engine.list_local_folders().unwrap();
        let inbox = folders.iter().find(|f| f.name == "INBOX").unwrap().id.clone();
        let trash = folders.iter().find(|f| f.name == "Trash").unwrap().id.clone();

        let raw = b"From: a@b.c\r\nSubject: Delete me later\r\nMessage-ID: <del@x>\r\n\r\nbody";
        let path = engine.local_mail_file(&inbox, 1);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, raw).unwrap();
        let parsed = crate::mime::parse(raw);
        let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
        let id =
            engine.inner.store.insert_message(acc, &inbox, 1, flags, raw.len() as u64, None, &parsed).unwrap().unwrap();

        // "Delete" moves it to the local trash, exactly like an account with a server.
        engine.trash(std::slice::from_ref(&id)).await.unwrap();
        assert!(engine.inner.store.folder_message_ids(&inbox).unwrap().is_empty());
        assert_eq!(engine.inner.store.folder_message_ids(&trash).unwrap(), vec![id.clone()]);
        assert!(!path.exists(), "the raw file follows the mail");

        // It still reads, from its new place.
        let loc = engine.inner.store.locations(std::slice::from_ref(&id)).unwrap().pop().unwrap();
        let back = engine.inner.raw_message(&loc).await.unwrap();
        assert_eq!(back, raw);

        // Only emptying the trash removes it for good.
        engine.empty_folder(&trash).await.unwrap();
        assert!(engine.inner.store.folder_message_ids(&trash).unwrap().is_empty());
        let files: Vec<_> = std::fs::read_dir(engine.inner.local_mail_dir.join(&trash)).unwrap().flatten().collect();
        assert!(files.is_empty(), "the raw file goes with it");
    }

    #[tokio::test]
    async fn marking_local_mail_as_spam_creates_a_junk_folder_and_returns_it() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineOptions {
            data_dir: dir.path().to_path_buf(),
            secrets: Arc::new(crate::secrets::MemorySecrets::default()),
            open_url: Arc::new(|_| {}),
            recognizer: None,
        })
        .unwrap();
        engine.setup_plain_local_folders().unwrap();
        let acc = crate::local::LOCAL_ACCOUNT_ID;
        let inbox = engine.list_local_folders().unwrap().into_iter().find(|f| f.name == "INBOX").unwrap().id.clone();
        // The junk folder is there from the start, like the other system folders.
        assert!(engine.list_local_folders().unwrap().iter().any(|f| f.role == Some(FolderRole::Junk)));

        let raw = b"From: a@b.c\r\nSubject: Spam me\r\nMessage-ID: <spam@x>\r\n\r\nbody";
        let path = engine.local_mail_file(&inbox, 1);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, raw).unwrap();
        let parsed = crate::mime::parse(raw);
        let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
        let id =
            engine.inner.store.insert_message(acc, &inbox, 1, flags, raw.len() as u64, None, &parsed).unwrap().unwrap();

        // The mail moves into the junk folder, which the sidebar names "垃圾邮件" (by role).
        engine.mark_spam(std::slice::from_ref(&id), true).await.unwrap();
        let junk = engine.list_local_folders().unwrap().into_iter().find(|f| f.role == Some(FolderRole::Junk)).unwrap();
        assert_eq!(engine.inner.store.folder_message_ids(&junk.id).unwrap(), vec![id.clone()]);
        assert!(engine.inner.store.folder_message_ids(&inbox).unwrap().is_empty());

        // "Not spam" brings it back to the inbox.
        engine.mark_spam(std::slice::from_ref(&id), false).await.unwrap();
        assert_eq!(engine.inner.store.folder_message_ids(&inbox).unwrap(), vec![id]);
    }
}
