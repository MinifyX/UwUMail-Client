//! JMAP (RFC 8620 core, RFC 8621 mail): finding the server, signing in,
//! method calls, blobs and push over EventSource.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::time::timeout;
use url::Url;

use crate::error::{Error, ErrorCode, Result};
use crate::mail_images::RemoteImageSize;

pub const CORE: &str = "urn:ietf:params:jmap:core";
pub const MAIL: &str = "urn:ietf:params:jmap:mail";
pub const SUBMISSION: &str = "urn:ietf:params:jmap:submission";
/// A UwUMail server's allowed and blocked senders (UwUMail-Server docs/jmap-senders.md).
pub const SENDERS: &str = "urn:uwumail:jmap:senders";
/// A UwUMail server's spam rules and settings, only in an admin's session (UwUMail-Server
/// docs/jmap-spam-admin.md).
pub const SPAMADMIN: &str = "urn:uwumail:jmap:spamadmin";
/// A UwUMail server's settings document shared by the webmail and the apps (UwUMail-Server docs/jmap-settings.md).
pub const SETTINGS: &str = "urn:uwumail:jmap:settings";
/// What the UwUMail webmail needs on top of JMAP; for the app, whether the server wrote a mail
/// itself (`uwuSystemNotice`, UwUMail-Server docs/webmail.md). Only a UwUMail server offers it.
pub const WEBMAIL: &str = "urn:uwumail:jmap:webmail";
/// Sieve scripts (RFC 9661): mail rules on a UwUMail server.
pub const SIEVE: &str = "urn:ietf:params:jmap:sieve";
/// Calendars and events (draft-ietf-jmap-calendars).
pub const CALENDARS: &str = "urn:ietf:params:jmap:calendars";
/// A UwUMail server that fetches a mail's remote pictures and sender logos for its readers
/// (UwUMail-Server docs/jmap-remote.md), so their senders never see who reads.
pub const REMOTE: &str = "urn:uwumail:jmap:remote";
/// Address books and contact cards (RFC 9610).
pub const CONTACTS: &str = "urn:ietf:params:jmap:contacts";
/// A UwUMail server that reads the text in a mail's pictures (UwUMail-Server docs/jmap-image-text.md).
pub const IMAGETEXT: &str = "urn:uwumail:jmap:imagetext";
/// A UwUMail server that finds sign-in codes and links in mail (`VerificationCode/query`, the
/// `verification` property of an Email; UwUMail-Server docs/jmap-verification.md).
pub const VERIFICATION: &str = "urn:uwumail:jmap:verification";
/// A UwUMail server that finds shipments in the mail of the login's own account (`Shipment/*`,
/// UwUMail-Server docs/jmap-shipments.md).
pub const SHIPMENTS: &str = "urn:uwumail:jmap:shipments";
/// A UwUMail server that reads feeds for the login's own account (`NewsSource/*`, `NewsItem/*`,
/// UwUMail-Server docs/news.md).
pub const NEWS: &str = "urn:uwumail:jmap:news";
/// A UwUMail server that keeps notes, journal entries and tasks of the login's own account
/// (`SpaceNote/*`, `Journal/*`, `SpaceTask/*`, `Space/capture`; UwUMail-Server docs/jmap-space.md).
pub const SPACE: &str = "urn:uwumail:jmap:space";
/// A UwUMail server that reads payments, invoices and refunds from the mail of the login's own
/// account (`Receipt/*`, UwUMail-Server docs/jmap-receipts.md).
pub const RECEIPTS: &str = "urn:uwumail:jmap:receipts";
/// A UwUMail server that keeps notes, relationships and plans per contact for the login's own
/// account (`ContactEntry/*`, private `uwu*` card properties; UwUMail-Server docs/plans/prm.md).
pub const PRM: &str = "urn:uwumail:jmap:prm";
/// Channels, handles, chats, signals and suggestions on top of `PRM` (UwUMail-Server
/// docs/plans/prm-channels.md); the contacts page speaks them itself (`prm_call`).
pub const PRM_CHANNELS: &str = "urn:uwumail:jmap:prmchannels";
/// Our own: birthday events of other calendars moved into the contacts (`Birthdays/scan`,
/// `Birthdays/import`), from UwUMail-Server 0.18 on. Its birthdays calendar comes with it.
pub const BIRTHDAYS: &str = "urn:uwumail:jmap:birthdays";
/// The key a server signs its Web Push messages with (VAPID, RFC 9749).
/// UwUMail's AI assistant (the server's docs/jmap-assist.md).
pub const ASSIST: &str = "urn:uwumail:jmap:assist";
pub const WEBPUSH_VAPID: &str = "urn:ietf:params:jmap:webpush-vapid";
/// Signatures per domain and company signatures (`SignatureSettings/get`/`set`, UwUMail-Server
/// docs/jmap-signatures.md), from UwUMail-Server 0.22 on.
pub const SIGNATURES: &str = "urn:uwumail:jmap:signatures";
pub const VACATION: &str = "urn:ietf:params:jmap:vacationresponse";
/// Masked addresses (Fastmail's MaskedEmail extension, which UwUMail Server speaks; its
/// docs/jmap-masked-email.md).
pub const MASKED: &str = "https://www.fastmail.com/dev/maskedemail";
/// The own profile picture on a UwUMail server (`ProfilePicture`, its docs/profile-pictures.md).
pub const PROFILE: &str = "urn:uwumail:jmap:profile";
/// The login's own mail in the server's backups (`BackupEmail`, UwUMail-Server docs/jmap-backups.md).
pub const BACKUPS: &str = "urn:uwumail:jmap:backups";
/// The people of the server, to share calendars with (draft-ietf-jmap-sharing).
pub const PRINCIPALS: &str = "urn:ietf:params:jmap:principals";
/// AI assistants over MCP on a UwUMail server: the approvals they wait for (`McpApproval/*`), the
/// `uwuAiDraft` property of drafts they wrote (UwUMail-Server docs/jmap-mcp.md).
pub const MCP: &str = "urn:uwumail:jmap:mcp";
/// Filing mail and attachments in UwUDocs (`UwUDocs/*`, UwUMail-Server docs/jmap-uwudocs.md).
pub const UWUDOCS: &str = "urn:uwumail:jmap:uwudocs";
/// Keywords with a `$` that the app keeps among a mail's own keywords: the "Not for AI" label
/// (`$notforai`) and the mark of a draft an AI assistant wrote (`$aidraft`), both lower case.
pub const NOT_FOR_AI: &str = "$notforai";
pub const AI_DRAFT: &str = "$aidraft";
const KEPT_SYSTEM_KEYWORDS: [&str; 2] = [NOT_FOR_AI, AI_DRAFT];

/// Whether a `$` keyword is one the app keeps as its own (see [`NOT_FOR_AI`]).
pub fn kept_system_keyword(keyword: &str) -> bool {
    KEPT_SYSTEM_KEYWORDS.iter().any(|kept| kept.eq_ignore_ascii_case(keyword))
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// The server tells picture sizes as it fetches the pictures; the reader stops waiting sooner.
const SIZES_TIMEOUT: Duration = Duration::from_secs(30);
/// The most addresses one picture sizes request may ask about; the server refuses more.
pub const MAX_SIZE_URLS: usize = 200;
/// The longest line of the picture sizes answer taken.
const MAX_SIZE_LINE: usize = 16 * 1024;
const BLOB_TIMEOUT: Duration = Duration::from_secs(300);
/// The largest API answer taken; read in pieces, so a server can't fill the memory (audit C-14).
const MAX_ANSWER: usize = 64 * 1024 * 1024;
/// The largest session resource or discovery answer taken.
const MAX_SESSION: usize = 4 * 1024 * 1024;
/// The largest blob downloaded, e.g. a whole message with its attachments.
pub const MAX_BLOB: usize = 256 * 1024 * 1024;
/// The largest picture a server fetched for us, as for pictures fetched here (audit EG-3).
const MAX_PICTURE: usize = 10 * 1024 * 1024;
/// Of an error answer, only the start is read.
const MAX_ERROR_TEXT: usize = 16 * 1024;
/// An EventSource connection lives this long before it's opened again.
const PUSH_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
const PUSH_PING_SECONDS: u64 = 60;
/// Without even a ping for this long, the push connection is considered dead.
const PUSH_SILENCE: Duration = Duration::from_secs(3 * PUSH_PING_SECONDS);

/// Providers that offer JMAP but don't announce it where RFC 8620 looks.
const KNOWN_SESSIONS: &[(&str, &str)] = &[
    ("fastmail.com", "https://api.fastmail.com/jmap/session"),
    ("fastmail.fm", "https://api.fastmail.com/jmap/session"),
    ("messagingengine.com", "https://api.fastmail.com/jmap/session"),
];

#[derive(Debug, Clone)]
pub enum Auth {
    Basic {
        username: String,
        password: String,
    },
    /// API tokens, e.g. from Fastmail.
    Bearer {
        token: String,
    },
}

impl Auth {
    fn header(&self) -> String {
        match self {
            Self::Basic { username, password } => {
                let pair = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
                format!("Basic {pair}")
            }
            Self::Bearer { token } => format!("Bearer {token}"),
        }
    }
}

/// A UwUMail server's rules for tracking pixels: its default, whether the admin enforces it, and the
/// admin's own patterns on top of the built-in ones.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackerPolicy {
    /// On unless the server says otherwise.
    #[serde(default = "blocks_by_default")]
    pub block: bool,
    pub enforced: bool,
    pub extra: Vec<String>,
}

fn blocks_by_default() -> bool {
    true
}

/// More method calls in one request than a page that speaks JMAP itself ever needs.
const MAX_PAGE_CALLS: usize = 16;

/// Whether a page that speaks JMAP itself (News, the spam filter) may call `method`: only the
/// data types of `families` (`"NewsItem/"`, …), one plain method name.
pub fn page_method_allowed(families: &[&str], method: &str) -> bool {
    families.iter().any(|family| {
        method
            .strip_prefix(family)
            .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphabetic()))
    })
}

/// The calls of such a page, checked, with every `accountId` set to the login's own account.
pub fn checked_page_calls(
    calls: Vec<(String, Value)>,
    account_id: &str,
    families: &[&str],
) -> Result<Vec<(String, Value)>> {
    if calls.is_empty() || calls.len() > MAX_PAGE_CALLS {
        return Err(Error::invalid("Between one and 16 calls at a time."));
    }
    calls
        .into_iter()
        .map(|(method, arguments)| {
            if !page_method_allowed(families, &method) {
                return Err(Error::invalid(format!("{method} can't be called from here.")));
            }
            let Value::Object(mut arguments) = arguments else {
                return Err(Error::invalid("The arguments of a call have to be an object."));
            };
            arguments.insert("accountId".into(), Value::String(account_id.to_string()));
            Ok((method, Value::Object(arguments)))
        })
        .collect()
}

/// What the session resource tells us, with every URL made absolute.
#[derive(Debug, Clone)]
pub struct Session {
    pub api_url: String,
    pub download_url: String,
    pub upload_url: String,
    pub event_source_url: Option<String>,
    pub account_id: String,
    pub submission_account_id: Option<String>,
    pub max_objects_in_get: usize,
    pub max_calls_in_request: usize,
    pub username: String,
    /// The server keeps a list of blocked senders for this login (a UwUMail server).
    pub sender_lists: bool,
    /// The login is an admin of its UwUMail server: the server's spam rules and settings (`SPAMADMIN`).
    pub spam_admin: bool,
    /// The server keeps this login's settings for all its devices (a UwUMail server).
    pub user_settings: bool,
    /// The account whose Sieve scripts (mail rules) this login may manage, if the server has them.
    pub sieve_account_id: Option<String>,
    /// The account whose calendars this login sees, if the server has JMAP calendars.
    pub calendar_account_id: Option<String>,
    /// Where the server fetches remote pictures (`{accountId}`, `{url}`) and sender pictures
    /// (`{accountId}`, `{email}`) for us, if it does.
    pub image_url: Option<String>,
    pub picture_url: Option<String>,
    /// Where the server tells the sizes of remote pictures before they load (`{accountId}`), if it does.
    pub image_sizes_url: Option<String>,
    /// What the server's admin says about tracking pixels (`trackers` of `REMOTE`); the reader
    /// leaves them unloaded (features/mail/trackers.ts). None on other and older servers.
    pub trackers: Option<TrackerPolicy>,
    /// The account whose address books this login sees, if the server has JMAP Contacts.
    pub contacts_account_id: Option<String>,
    /// The account whose birthdays the server moves out of calendars into contacts
    /// (`urn:uwumail:jmap:birthdays`); such a server also keeps the birthdays calendar and reminders.
    pub birthdays_account_id: Option<String>,
    /// The server's VAPID public key (base64url, uncompressed P-256), if it signs its Web Push
    /// messages (RFC 9749).
    pub vapid_key: Option<String>,
    /// The server reads the text in a mail's pictures (`Email/imageText`, a UwUMail server).
    pub image_text: bool,
    /// A UwUMail server: it says which mail it wrote itself (`uwuSystemNotice`).
    pub system_notices: bool,
    /// The server finds sign-in codes in the mail of the login's own account (`VERIFICATION`).
    pub verification: bool,
    /// The server keeps the shipments of the login's own account (`SHIPMENTS` in its
    /// `accountCapabilities`); not while the person or the server switched them off.
    pub shipments: bool,
    /// The server knows shipments (`SHIPMENTS` in the session's `capabilities`), so the person
    /// may switch them on and off (the `shipments` key of `UserSettings`).
    pub shipments_offered: bool,
    /// The carriers the server asks itself for the own account's parcels (`lookupCarriers` of
    /// `SHIPMENTS`); empty while the lookup is off or on older servers.
    pub lookup_carriers: Vec<String>,
    /// The server reads a mail as a parcel mail when the person says so (`recognize` of
    /// `SHIPMENTS`, see `jmap_shipments_manual`).
    pub shipment_recognize: bool,
    /// The server keeps the receipts of the own account (`RECEIPTS` in its
    /// `accountCapabilities`); they come and go with the parcel switch.
    pub receipts: Option<crate::jmap_receipts::ReceiptsSession>,
    /// The server reads feeds for the own account (`NEWS` in its `accountCapabilities`, only
    /// while the admin has News on).
    pub news: bool,
    /// The server keeps Space for the own account (`SPACE` in its `accountCapabilities`, only
    /// while CalDAV is allowed for the login).
    pub space: bool,
    /// The server keeps the people data of the own account (`PRM` in its `accountCapabilities`).
    pub prm: bool,
    /// The server also writes activities and reminders into calendars (`calendars` of `PRM`).
    pub prm_calendars: bool,
    /// …and keeps channels, chats and suggestions (`PRM_CHANNELS` in its `accountCapabilities`).
    pub prm_channels: bool,
    /// The account whose signatures per domain this login manages (`urn:uwumail:jmap:signatures`).
    pub signatures_account_id: Option<String>,
    /// The out-of-office reply of `account_id` can be read and set (`VacationResponse`, RFC 8621 §8).
    pub vacation: bool,
    /// The session's `state`: API answers carry it as `sessionState`, and a different one there
    /// means the session changed (RFC 8620 §2).
    pub state: Option<String>,
    /// The server's AI assistant for this login's own account, if it has one.
    pub assist: Option<AssistSession>,
    /// How far ahead the submission account holds mail ("send later"), in seconds; 0 when it
    /// doesn't (`maxDelayedSend` of its submission capability, RFC 8621 §7).
    pub max_delayed_send: u64,
    /// The domains the submission account may send to, when its UwUMail server lets it send only
    /// to addresses it hosts (`uwuInternalOnly`, see `internal_only`); `None` when it may send anywhere.
    pub internal_domains: Option<Vec<String>>,
    /// The own account's masked address capability (`domains`, `defaultDomain`), if the server
    /// makes masked addresses; an empty object from servers that don't say where.
    pub masked: Option<Value>,
    /// The own account's profile picture capability (`maxSize`, `mayBePublic`), if it has one.
    pub profile: Option<Value>,
    /// The server lets the login search its own mail in the backups (only in its own account).
    pub backups: bool,
    /// The server files the own account's mail in UwUDocs (`UWUDOCS` in its `accountCapabilities`).
    pub uwudocs: bool,
    /// The server lists its people for sharing; `own_principal_id` is the login's own.
    pub principals: bool,
    pub own_principal_id: Option<String>,
    /// AI assistants over MCP (`MCP` in the own account's `accountCapabilities`): approvals and
    /// AI drafts. `None` on other servers and in the view of a shared account.
    pub mcp: Option<McpSession>,
    /// The login's own mail account. The same as `account_id`, except in the view of a shared
    /// account ([`Session::shared_view`]): pictures are fetched for the own account only.
    pub home_account_id: String,
    /// Other people's mail accounts this login reaches (`isPersonal: false`): shared mailboxes
    /// and mailboxes someone shared folders of (UwUMail-Server docs/groups.md, docs/sharing.md).
    pub shared_accounts: Vec<SharedAccount>,
}

/// Who finds the parcels of a JMAP login ([`Session::shipments_by`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipmentsBy {
    /// Its UwUMail server (`Shipment/*`).
    Server,
    /// Nobody: switched off on its UwUMail server.
    Off,
    /// The app, in new inbox mail (servers that don't know shipments).
    App,
}

/// A mail account of someone else in the login's session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedAccount {
    /// Its JMAP `accountId`.
    pub id: String,
    /// Its `name`: on UwUMail the owner's address.
    pub name: String,
    /// The login may only read it (`isReadOnly`).
    pub read_only: bool,
    /// The login may set its out-of-office reply (`VacationResponse` in its `accountCapabilities`).
    pub vacation: bool,
}

/// The JMAP ids of other accounts are at most this long (RFC 8620 §1.2); a longer one isn't taken.
const MAX_ID: usize = 255;
/// A session naming more shared accounts than this is cut short.
const MAX_SHARED_ACCOUNTS: usize = 200;

/// The mail accounts of the session other than the login's own `account_id`, by name.
fn shared_accounts_of(document: &Value, account_id: &str) -> Vec<SharedAccount> {
    let Some(accounts) = document.get("accounts").and_then(Value::as_object) else { return Vec::new() };
    let mut shared: Vec<SharedAccount> = accounts
        .iter()
        .filter(|(id, _)| id.as_str() != account_id && !id.is_empty() && id.len() <= MAX_ID)
        // Only what the server says is someone else's: a missing `isPersonal` may be the login's own.
        .filter(|(_, account)| account.get("isPersonal").and_then(Value::as_bool) == Some(false))
        .filter(|(_, account)| {
            account.get("accountCapabilities").and_then(Value::as_object).is_some_and(|c| c.contains_key(MAIL))
        })
        .filter_map(|(id, account)| {
            let name = account.get("name").and_then(Value::as_str).map(str::trim).unwrap_or_default();
            if name.is_empty() || name.len() > 320 || name.chars().any(char::is_control) {
                return None;
            }
            let read_only = account.get("isReadOnly").and_then(Value::as_bool).unwrap_or(false);
            let vacation = !read_only
                && account.get("accountCapabilities").and_then(|c| c.get(VACATION)).is_some()
                && document.get("capabilities").and_then(|c| c.get(VACATION)).is_some();
            Some(SharedAccount { id: id.clone(), name: name.to_string(), read_only, vacation })
        })
        .collect();
    shared.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    shared.truncate(MAX_SHARED_ACCOUNTS);
    shared
}

/// What a session says about AI assistants over MCP (`urn:uwumail:jmap:mcp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpSession {
    /// The admin allows MCP and the person switched it on. Approvals can be read and declined
    /// while it is off; approving one needs it on.
    pub enabled: bool,
    /// How long an approval waits, in seconds.
    pub approval_ttl_secs: u64,
}

/// What a session says about UwUMail's AI assistant.
#[derive(Debug, Clone)]
pub struct AssistSession {
    /// Where `Assist/compose` and `Assist/summarize` stream.
    pub stream_url: Option<String>,
    /// The own account's capability object: `features`, `mayAddProviders`, the limits.
    pub options: Value,
}

impl Session {
    pub fn parse(document: &Value, base: &Url) -> Result<Self> {
        let invalid = || Error::invalid("The server's JMAP session is incomplete.");
        let text = |key: &str| document.get(key).and_then(Value::as_str);
        let capabilities = document.get("capabilities").and_then(Value::as_object).ok_or_else(invalid)?;
        if !capabilities.contains_key(MAIL) {
            return Err(Error::not_supported("This server offers JMAP, but not for mail."));
        }
        let primary = document.get("primaryAccounts").and_then(Value::as_object);
        let account_id = primary
            .and_then(|p| p.get(MAIL))
            .and_then(Value::as_str)
            .ok_or_else(|| Error::not_supported("This JMAP login has no mail account."))?
            .to_string();
        let core = capabilities.get(CORE);
        // An extension's own primary account, or the mail account when the server names none.
        let extension_account = |capability: &str| {
            capabilities.contains_key(capability).then(|| {
                primary
                    .and_then(|p| p.get(capability))
                    .and_then(Value::as_str)
                    .map_or_else(|| account_id.clone(), String::from)
            })
        };
        let sieve_account_id = extension_account(SIEVE);
        let calendar_account_id = extension_account(CALENDARS);
        let remote = capabilities.get(REMOTE);
        let remote_url = |key: &str| remote.and_then(|r| r.get(key)).and_then(Value::as_str).map(|u| absolute(base, u));
        let contacts_account_id = extension_account(CONTACTS);
        let birthdays_account_id = extension_account(BIRTHDAYS);
        let signatures_account_id = extension_account(SIGNATURES);
        // The reply belongs to the mail account: only when the server keeps it right there.
        let vacation = extension_account(VACATION).is_some_and(|id| id == account_id);
        let limit = |key: &str, fallback: usize| {
            core.and_then(|c| c.get(key)).and_then(Value::as_u64).map_or(fallback, |n| n.clamp(1, 10_000) as usize)
        };
        let assist = capabilities.get(ASSIST).map(|capability| AssistSession {
            stream_url: capability.get("streamUrl").and_then(Value::as_str).map(|u| absolute(base, u)),
            options: document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(|capabilities| capabilities.get(ASSIST))
                .cloned()
                .unwrap_or(Value::Null),
        });
        let submission_account_id = capabilities
            .contains_key(SUBMISSION)
            .then(|| primary.and_then(|p| p.get(SUBMISSION)).and_then(Value::as_str).map(String::from))
            .flatten();
        let submission = submission_account_id
            .as_ref()
            .and_then(|id| document.get("accounts")?.get(id)?.get("accountCapabilities")?.get(SUBMISSION));
        let max_delayed_send =
            submission.and_then(|capability| capability.get("maxDelayedSend")).and_then(Value::as_u64).unwrap_or(0);
        let internal_domains = crate::internal_only::from_capability(submission);
        // An extension's object in the own account's `accountCapabilities`; `{}` when the session
        // only names the capability.
        let own_capability = |capability: &str| {
            capabilities.contains_key(capability).then(|| {
                document
                    .get("accounts")
                    .and_then(|accounts| accounts.get(&account_id))
                    .and_then(|account| account.get("accountCapabilities"))
                    .and_then(|capabilities| capabilities.get(capability))
                    .filter(|value| value.is_object())
                    .or_else(|| capabilities.get(capability).filter(|value| value.is_object()))
                    .cloned()
                    .unwrap_or_else(|| json!({}))
            })
        };
        let masked = own_capability(MASKED);
        let profile = own_capability(PROFILE);
        // Only where the own account itself names it: a shared account never has it.
        let backups = capabilities.contains_key(BACKUPS)
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(BACKUPS));
        let uwudocs = capabilities.contains_key(UWUDOCS)
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(UWUDOCS));
        let shipments_offered = capabilities.contains_key(SHIPMENTS);
        let shipments = shipments_offered
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(SHIPMENTS));
        let news = capabilities.contains_key(NEWS)
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(NEWS));
        let space = capabilities.contains_key(SPACE)
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(SPACE));
        let prm = capabilities.contains_key(PRM)
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(PRM));
        let prm_channels = prm && own_capability(PRM_CHANNELS).is_some();
        let prm_calendars =
            prm && own_capability(PRM).and_then(|c| c.get("calendars").and_then(Value::as_bool)) == Some(true);
        let lookup_carriers = own_capability(SHIPMENTS)
            .filter(|_| shipments)
            .and_then(|capability| capability.get("lookupCarriers").and_then(Value::as_array).cloned())
            .into_iter()
            .flatten()
            .filter_map(|carrier| carrier.as_str().filter(|c| c.len() <= 40).map(String::from))
            .take(20)
            .collect();
        let shipment_recognize = shipments
            && own_capability(SHIPMENTS).and_then(|c| c.get("fromEmail").and_then(Value::as_bool)) == Some(true);
        let receipts = (capabilities.contains_key(RECEIPTS)
            && document
                .get("accounts")
                .and_then(|accounts| accounts.get(&account_id))
                .and_then(|account| account.get("accountCapabilities"))
                .and_then(Value::as_object)
                .is_some_and(|own| own.contains_key(RECEIPTS)))
        .then(|| crate::jmap_receipts::ReceiptsSession::parse(&own_capability(RECEIPTS).unwrap_or_default()));
        let principals = own_capability(PRINCIPALS);
        let own_principal_id = principals
            .as_ref()
            .and_then(|capability| capability.get("currentUserPrincipalId"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty() && id.len() <= 255)
            .map(String::from);
        // Only where the own account names it: approvals are the login's own.
        let mcp = capabilities
            .contains_key(MCP)
            .then(|| {
                document.get("accounts")?.get(&account_id)?.get("accountCapabilities")?.get(MCP)?.as_object().map(
                    |own| McpSession {
                        enabled: own.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                        approval_ttl_secs: own.get("approvalTtlSecs").and_then(Value::as_u64).unwrap_or(86_400),
                    },
                )
            })
            .flatten();
        let shared_accounts = shared_accounts_of(document, &account_id);
        Ok(Self {
            home_account_id: account_id.clone(),
            shared_accounts,
            api_url: absolute(base, text("apiUrl").ok_or_else(invalid)?),
            download_url: absolute(base, text("downloadUrl").ok_or_else(invalid)?),
            upload_url: absolute(base, text("uploadUrl").ok_or_else(invalid)?),
            event_source_url: text("eventSourceUrl").filter(|u| !u.is_empty()).map(|u| absolute(base, u)),
            submission_account_id,
            account_id,
            max_objects_in_get: limit("maxObjectsInGet", 500),
            max_calls_in_request: limit("maxCallsInRequest", 16),
            username: text("username").unwrap_or_default().to_string(),
            sender_lists: capabilities.contains_key(SENDERS),
            spam_admin: capabilities.contains_key(SPAMADMIN),
            user_settings: capabilities.contains_key(SETTINGS),
            sieve_account_id,
            calendar_account_id,
            image_url: remote_url("imageUrl"),
            picture_url: remote_url("pictureUrl"),
            image_sizes_url: remote_url("imageSizesUrl"),
            trackers: remote.and_then(|r| r.get("trackers")).and_then(|t| serde_json::from_value(t.clone()).ok()),
            contacts_account_id,
            birthdays_account_id,
            vapid_key: capabilities
                .get(WEBPUSH_VAPID)
                .and_then(|vapid| vapid.get("applicationServerKey"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .map(String::from),
            image_text: capabilities.contains_key(IMAGETEXT),
            system_notices: capabilities.contains_key(WEBMAIL),
            verification: capabilities.contains_key(VERIFICATION),
            shipments,
            shipments_offered,
            lookup_carriers,
            shipment_recognize,
            receipts,
            news,
            space,
            prm,
            prm_calendars,
            prm_channels,
            signatures_account_id,
            vacation,
            state: text("state").map(String::from),
            assist,
            max_delayed_send,
            internal_domains,
            masked,
            profile,
            backups,
            uwudocs,
            principals: principals.is_some(),
            own_principal_id,
            mcp,
        })
    }

    /// Who finds the login's parcels. A UwUMail server without them in the own account has them
    /// switched off (by its admin or the person), and then the app looks for none either; older
    /// UwUMail servers without shipments count as that too.
    pub fn shipments_by(&self) -> ShipmentsBy {
        if self.shipments {
            ShipmentsBy::Server
        } else if self.shipments_offered || self.user_settings {
            ShipmentsBy::Off
        } else {
            ShipmentsBy::App
        }
    }

    /// The session as seen from the shared account `id`: mail calls go to that account, while
    /// everything that is the login's own (sending, settings, rules, calendars, contacts, the
    /// assistant, push subscriptions) is left out. `None` when the session doesn't name it.
    pub fn shared_view(&self, id: &str) -> Option<Self> {
        let shared = self.shared_accounts.iter().find(|account| account.id == id)?;
        Some(Self {
            account_id: shared.id.clone(),
            // The server takes EmailSubmission only in the own account; sending from a shared
            // mailbox goes through the login's own account (see `engine::jmap_shared_ops`).
            submission_account_id: None,
            max_delayed_send: 0,
            sender_lists: false,
            spam_admin: false,
            user_settings: false,
            sieve_account_id: None,
            calendar_account_id: None,
            contacts_account_id: None,
            birthdays_account_id: None,
            signatures_account_id: None,
            vacation: shared.vacation,
            vapid_key: None,
            // Sign-in codes are the login's own: never offered for someone else's mail.
            verification: false,
            shipments: false,
            shipments_offered: false,
            lookup_carriers: Vec::new(),
            shipment_recognize: false,
            receipts: None,
            news: false,
            space: false,
            prm: false,
            prm_calendars: false,
            prm_channels: false,
            assist: None,
            masked: None,
            profile: None,
            backups: false,
            uwudocs: false,
            principals: false,
            own_principal_id: None,
            // Approvals and AI drafts are the login's own.
            mcp: None,
            shared_accounts: Vec::new(),
            ..self.clone()
        })
    }

    /// The same session with every URL moved from one origin to another.
    fn rebased(&self, from: &str, to: &str) -> Self {
        let move_url = |url: &str| match url.strip_prefix(from) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{to}{rest}"),
            _ => url.to_string(),
        };
        Self {
            api_url: move_url(&self.api_url),
            download_url: move_url(&self.download_url),
            upload_url: move_url(&self.upload_url),
            event_source_url: self.event_source_url.as_deref().map(move_url),
            image_url: self.image_url.as_deref().map(move_url),
            picture_url: self.picture_url.as_deref().map(move_url),
            image_sizes_url: self.image_sizes_url.as_deref().map(move_url),
            assist: self.assist.as_ref().map(|assist| AssistSession {
                stream_url: assist.stream_url.as_deref().map(move_url),
                options: assist.options.clone(),
            }),
            ..self.clone()
        }
    }
}

/// URL templates may be relative to the session resource. They contain
/// `{placeholders}`, so they're joined as text rather than with `Url::join`.
fn absolute(base: &Url, template: &str) -> String {
    if template.contains("://") {
        return template.to_string();
    }
    let origin = base.origin().ascii_serialization();
    if template.starts_with('/') {
        return format!("{origin}{template}");
    }
    let path = base.path();
    let directory = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    format!("{origin}{directory}{template}")
}

fn origin_of(url: &str) -> Option<String> {
    Url::parse(url).ok().map(|u| u.origin().ascii_serialization())
}

/// Fills a URL template such as `{accountId}/{blobId}/{name}?type={type}`.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    const COMPONENT: &percent_encoding::AsciiSet =
        &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');
    let mut out = template.to_string();
    for (key, value) in values {
        out = out.replace(&format!("{{{key}}}"), &percent_encoding::utf8_percent_encode(value, COMPONENT).to_string());
    }
    out
}

/// The filled-in `pictureUrl` with the lookup's options appended, like the webmail asks.
/// `message` is the JMAP id of the mail the sender is shown for (`message=`): the server then gives
/// a company's logo only as far as that mail authenticated (UwUMail-Server docs/sender-logos.md).
fn picture_target(
    template: &str,
    account_id: &str,
    email: &str,
    local: bool,
    logo_only: bool,
    message: Option<&str>,
) -> String {
    let mut target = fill(template, &[("accountId", account_id), ("email", email)]);
    let message = message.map(|id| fill("message={id}", &[("id", id)]));
    let extra: Vec<&str> = [logo_only.then_some("source=logo"), local.then_some("local=1"), message.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if !extra.is_empty() {
        target.push(if target.contains('?') { '&' } else { '?' });
        target.push_str(&extra.join("&"));
    }
    target
}

/// A JMAP method error, e.g. `cannotCalculateChanges`.
#[derive(Debug, Clone)]
pub struct MethodError {
    pub kind: String,
    pub description: String,
}

impl From<MethodError> for Error {
    fn from(error: MethodError) -> Self {
        let message = if error.description.is_empty() {
            format!("The mail server refused the request ({}).", error.kind)
        } else {
            format!("The mail server refused the request ({}): {}", error.kind, error.description)
        };
        match error.kind.as_str() {
            "forbidden" | "accountNotFound" => Error::auth(message),
            "overQuota" | "tooLarge" | "invalidArguments" | "invalidProperties" => Error::invalid(message),
            _ => Error::internal(message),
        }
    }
}

/// Answers to one request, looked up by call id.
#[derive(Debug)]
pub struct Responses(Vec<(String, Value, String)>);

impl Responses {
    /// Every answer as method name and arguments, in order, `error` answers included.
    pub fn into_list(self) -> Vec<(String, Value)> {
        self.0.into_iter().map(|(name, arguments, _)| (name, arguments)).collect()
    }

    /// The whole arguments of an `error` answer to call `id`, for extra fields like `retryAfter`.
    pub fn error_arguments(&self, id: usize) -> Option<&Value> {
        let id = id.to_string();
        self.0.iter().find(|(name, _, call)| *call == id && name == "error").map(|(_, arguments, _)| arguments)
    }

    /// The arguments of the answer to call `id`. A call can have more than one
    /// answer (e.g. an implicit `Email/set`); this is the one named `method`.
    pub fn get(&self, id: usize, method: &str) -> std::result::Result<&Value, MethodError> {
        let id = id.to_string();
        for (name, arguments, call) in &self.0 {
            if *call != id {
                continue;
            }
            if name == "error" {
                return Err(MethodError {
                    kind: arguments.get("type").and_then(Value::as_str).unwrap_or("serverFail").to_string(),
                    description: arguments.get("description").and_then(Value::as_str).unwrap_or_default().to_string(),
                });
            }
            if name == method {
                return Ok(arguments);
            }
        }
        Err(MethodError { kind: "serverFail".into(), description: format!("No answer to {method}.") })
    }
}

/// Problems with individual objects in a `/set` answer (`notCreated`, `notUpdated`, `notDestroyed`).
pub fn set_errors(arguments: &Value) -> Option<MethodError> {
    ["notCreated", "notUpdated", "notDestroyed"].iter().find_map(|key| {
        let failures = arguments.get(*key)?.as_object()?;
        let (_, first) = failures.iter().next()?;
        Some(MethodError {
            kind: first.get("type").and_then(Value::as_str).unwrap_or("serverFail").to_string(),
            description: first.get("description").and_then(Value::as_str).unwrap_or_default().to_string(),
        })
    })
}

/// A signed-in JMAP connection. Cheap to share; requests run over HTTP/2 or keep-alive.
pub struct Client {
    http: reqwest::Client,
    auth: Auth,
    pub session: Session,
    /// The `sessionState` of the latest API answer.
    latest_session_state: std::sync::Mutex<Option<String>>,
}

impl Client {
    /// A client for a session read elsewhere; every request goes nowhere.
    #[cfg(test)]
    pub(crate) fn with_session(session: Session) -> Self {
        Self {
            http: reqwest::Client::new(),
            auth: Auth::Basic { username: String::new(), password: String::new() },
            session,
            latest_session_state: std::sync::Mutex::new(None),
        }
    }

    /// Signs in with a password, or with the password as an API token when the
    /// server doesn't accept it as a password.
    pub async fn connect(http: &reqwest::Client, session_url: &str, username: &str, password: &str) -> Result<Self> {
        let url = Url::parse(session_url.trim())
            .ok()
            .filter(|u| matches!(u.scheme(), "https" | "http"))
            .ok_or_else(|| Error::invalid("The JMAP address isn't a valid web address."))?;
        let basic = Auth::Basic { username: username.to_string(), password: password.to_string() };
        let (auth, (document, base)) = match fetch_session(http, &url, &basic).await {
            Err(error) if error.code == ErrorCode::AuthFailed => {
                let bearer = Auth::Bearer { token: password.to_string() };
                let found = fetch_session(http, &url, &bearer).await?;
                (bearer, found)
            }
            other => (basic, other?),
        };
        let session = checked_endpoints(Session::parse(&document, &base)?, &url, &base)?;
        let mut client = Self { http: http.clone(), auth, session, latest_session_state: Default::default() };

        // Self-hosted servers often announce a public name that isn't reachable
        // from here (a reverse proxy, a LAN address, a test setup). Fall back to
        // the address the user gave us, which evidently works.
        if let Err(error) = client.echo().await {
            let (Some(announced), Some(working)) = (origin_of(&client.session.api_url), origin_of(base.as_str()))
            else {
                return Err(error);
            };
            if error.code != ErrorCode::ConnectionFailed || announced == working {
                return Err(error);
            }
            client.session = client.session.rebased(&announced, &working);
            client.echo().await?;
        }
        Ok(client)
    }

    async fn echo(&self) -> Result<()> {
        self.call(vec![("Core/echo", json!({ "ping": true }))]).await?.get(0, "Core/echo")?;
        Ok(())
    }

    pub fn account_id(&self) -> &str {
        &self.session.account_id
    }

    /// The same login, working in the shared account `id` ([`Session::shared_view`]).
    pub fn shared_view(&self, id: &str) -> Option<Self> {
        Some(Self {
            http: self.http.clone(),
            auth: self.auth.clone(),
            session: self.session.shared_view(id)?,
            latest_session_state: Default::default(),
        })
    }

    /// The `sessionState` of the latest API answer, or the state of the session read at sign-in.
    pub fn latest_session_state(&self) -> Option<String> {
        self.latest_session_state.lock().unwrap().clone().or_else(|| self.session.state.clone())
    }

    /// The accounts of this login that UwUMail reads: mail, and calendars, contacts and rules
    /// where the server keeps those in other accounts.
    pub fn account_ids(&self) -> Vec<&str> {
        let session = &self.session;
        let mut ids = vec![session.account_id.as_str()];
        for id in [&session.calendar_account_id, &session.contacts_account_id, &session.sieve_account_id]
            .into_iter()
            .flatten()
        {
            if !ids.contains(&id.as_str()) {
                ids.push(id);
            }
        }
        ids
    }

    /// Whether an API answer named another session state than the session this client read, so
    /// the session (e.g. its push key) may have changed since.
    pub fn session_outdated(&self) -> bool {
        let latest = self.latest_session_state.lock().unwrap();
        matches!((latest.as_deref(), self.session.state.as_deref()), (Some(latest), Some(known)) if latest != known)
    }

    /// Sends method calls in one request. Call ids are their positions.
    pub async fn call(&self, calls: Vec<(&str, Value)>) -> Result<Responses> {
        self.call_within(calls, CALL_TIMEOUT).await
    }

    /// Like [`call`](Self::call), for a request that sends mail (`EmailSubmission/set`): when the
    /// request may have reached the server but its answer didn't come back (a broken connection,
    /// a timeout, a gateway error, an unreadable answer), the error is [`Error::maybe_sent`], so
    /// nobody sends the mail a second time on their own (security review 0.10 SL-2).
    pub async fn call_submission(&self, calls: Vec<(&str, Value)>) -> Result<Responses> {
        self.call_inner(calls, CALL_TIMEOUT, true).await
    }

    /// Like [`call`](Self::call), for methods the server may take longer for, e.g. reading pictures.
    pub async fn call_within(&self, calls: Vec<(&str, Value)>, limit: Duration) -> Result<Responses> {
        self.call_inner(calls, limit, false).await
    }

    async fn call_inner(&self, calls: Vec<(&str, Value)>, limit: Duration, submission: bool) -> Result<Responses> {
        // After the request went out, a submission's failure leaves it open whether the mail went.
        let unsure = |error: Error| if submission { Error::maybe_sent(error.message) } else { error };
        let method_calls: Vec<Value> = calls
            .into_iter()
            .enumerate()
            .map(|(index, (name, arguments))| json!([name, arguments, index.to_string()]))
            .collect();
        let mut using = vec![CORE, MAIL, SUBMISSION];
        // Servers refuse capabilities they don't know, so ours only goes to servers that offer it.
        if self.session.sender_lists {
            using.push(SENDERS);
        }
        if self.session.spam_admin {
            using.push(SPAMADMIN);
        }
        if self.session.user_settings {
            using.push(SETTINGS);
        }
        if self.session.sieve_account_id.is_some() {
            using.push(SIEVE);
        }
        if self.session.calendar_account_id.is_some() {
            using.push(CALENDARS);
        }
        if self.session.contacts_account_id.is_some() {
            using.push(CONTACTS);
        }
        if self.session.image_text {
            using.push(IMAGETEXT);
        }
        if self.session.verification {
            using.push(VERIFICATION);
        }
        if self.session.shipments {
            using.push(SHIPMENTS);
        }
        if self.session.news {
            using.push(NEWS);
        }
        if self.session.space {
            using.push(SPACE);
        }
        if self.session.receipts.is_some() {
            using.push(RECEIPTS);
        }
        if self.session.prm {
            using.push(PRM);
        }
        if self.session.prm_channels {
            using.push(PRM_CHANNELS);
        }
        if self.session.birthdays_account_id.is_some() {
            using.push(BIRTHDAYS);
        }
        if self.session.assist.is_some() {
            using.push(ASSIST);
        }
        if self.session.signatures_account_id.is_some() {
            using.push(SIGNATURES);
        }
        if self.session.vacation {
            using.push(VACATION);
        }
        if self.session.masked.is_some() {
            using.push(MASKED);
        }
        if self.session.profile.is_some() {
            using.push(PROFILE);
        }
        if self.session.backups {
            using.push(BACKUPS);
        }
        if self.session.uwudocs {
            using.push(UWUDOCS);
        }
        if self.session.principals {
            using.push(PRINCIPALS);
        }
        if self.session.mcp.is_some() {
            using.push(MCP);
        }
        if self.session.system_notices {
            using.push(WEBMAIL);
        }
        let body = json!({ "using": using, "methodCalls": method_calls });
        let response = self
            .http
            .post(&self.session.api_url)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .timeout(limit)
            .json(&body)
            .send()
            .await
            // A connection that never came about carried nothing.
            .map_err(|error| if error.is_connect() { Error::from(error) } else { unsure(Error::from(error)) })?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(Error::auth("The mail server didn't accept the login anymore."));
        }
        if !status.is_success() {
            let detail = read_start(response, MAX_ERROR_TEXT).await;
            let error = Error::connection(format!("The mail server answered {status}. {}", short(&detail)));
            // A refused request (4xx) ran nothing; a server or gateway error may have run it.
            return Err(if status.is_client_error() { error } else { unsure(error) });
        }
        let body = read_limited(response, MAX_ANSWER).await.map_err(unsure)?;
        let document: Value =
            serde_json::from_slice(&body).map_err(|e| unsure(Error::connection(format!("Bad JMAP answer: {e}"))))?;
        if let Some(state) = document.get("sessionState").and_then(Value::as_str) {
            *self.latest_session_state.lock().unwrap() = Some(state.to_string());
        }
        let answers = document
            .get("methodResponses")
            .and_then(Value::as_array)
            .ok_or_else(|| unsure(Error::connection("The mail server's answer had no method responses.")))?;
        Ok(Responses(
            answers
                .iter()
                .filter_map(|answer| {
                    let parts = answer.as_array()?;
                    Some((
                        parts.first()?.as_str()?.to_string(),
                        parts.get(1)?.clone(),
                        parts.get(2)?.as_str()?.to_string(),
                    ))
                })
                .collect(),
        ))
    }

    /// Posts a method to the assistant's stream endpoint with this login; the answer is
    /// `text/event-stream` (docs/jmap-assist.md "Streaming").
    pub async fn post_assist_stream(&self, url: &str, method: &str, arguments: Value) -> Result<reqwest::Response> {
        self.check_on_site(url)?;
        let body = json!({ "using": [CORE, ASSIST], "method": method, "arguments": arguments });
        let response = self
            .http
            .post(url)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .timeout(std::time::Duration::from_secs(200))
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(Error::auth("The mail server didn't accept the login anymore."));
        }
        if status == reqwest::StatusCode::BAD_REQUEST {
            return Err(Error::assist("invalidArguments", "The server didn't take the request."));
        }
        if !status.is_success() {
            return Err(Error::connection(format!("The mail server answered {status}.")));
        }
        Ok(response)
    }

    /// Downloads a blob, e.g. a whole message.
    pub async fn download(&self, blob_id: &str, name: &str, mime_type: &str) -> Result<Vec<u8>> {
        self.download_for(&self.session.account_id, blob_id, name, mime_type).await
    }

    /// Downloads a blob of another account of the login, e.g. the one that keeps its Sieve scripts.
    pub async fn download_for(&self, account_id: &str, blob_id: &str, name: &str, mime_type: &str) -> Result<Vec<u8>> {
        self.download_within(account_id, blob_id, name, mime_type, MAX_BLOB).await
    }

    /// Like [`download_for`](Self::download_for), refused as soon as it grows beyond `limit` bytes.
    pub async fn download_within(
        &self,
        account_id: &str,
        blob_id: &str,
        name: &str,
        mime_type: &str,
        limit: usize,
    ) -> Result<Vec<u8>> {
        let url = fill(
            &self.session.download_url,
            &[("accountId", account_id), ("blobId", blob_id), ("name", name), ("type", mime_type)],
        );
        let response = self
            .http
            .get(url)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .timeout(BLOB_TIMEOUT)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::not_found("This message no longer exists on the server."));
        }
        if !response.status().is_success() {
            return Err(Error::connection(format!("Download failed with {}.", response.status())));
        }
        read_limited(response, limit).await
    }

    /// A mail's remote picture, fetched by the server so its sender never sees the reader: its type
    /// and bytes, `None` when the server can't do that or the picture isn't there.
    pub async fn remote_image(&self, url: &str) -> Result<Option<(String, Vec<u8>)>> {
        let Some(template) = &self.session.image_url else { return Ok(None) };
        let target = fill(template, &[("accountId", &self.session.home_account_id), ("url", url)]);
        let Some((_, bytes)) = self.get_from_server(&target).await? else { return Ok(None) };
        // The type comes from the bytes, never from the server: only pictures reach the reader (EG-2).
        let Some(media_type) = crate::mail_images::image_media_type(&bytes) else { return Ok(None) };
        Ok(Some((media_type.to_string(), bytes)))
    }

    /// The sizes of a mail's remote pictures, asked of the server before they load
    /// (`imageSizesUrl`): `on_size` gets each asked address once, as soon as the server knows it.
    /// At most [`MAX_SIZE_URLS`] addresses are asked; an error when the server can't be asked.
    pub async fn image_sizes(&self, urls: &[String], mut on_size: impl FnMut(RemoteImageSize)) -> Result<()> {
        let Some(template) = &self.session.image_sizes_url else {
            return Err(Error::not_supported("This server tells no picture sizes."));
        };
        let target = fill(template, &[("accountId", &self.session.home_account_id)]);
        let (Ok(api), Ok(to)) = (Url::parse(&self.session.api_url), Url::parse(&target)) else {
            return Err(Error::invalid("The server announced an address that is not one."));
        };
        if !may_send_credentials(&api, &to) {
            return Err(Error::invalid("The server announced an address on another site."));
        }
        let mut asked = Vec::new();
        for url in urls {
            if asked.len() == MAX_SIZE_URLS {
                break;
            }
            if !asked.contains(url) {
                asked.push(url.clone());
            }
        }
        if asked.is_empty() {
            return Ok(());
        }
        let mut response = self
            .http
            .post(to)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .header(reqwest::header::ACCEPT, "application/x-ndjson")
            .json(&json!({ "urls": asked }))
            .timeout(SIZES_TIMEOUT)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(Error::connection(format!("The picture sizes answered {}.", response.status())));
        }
        let mut lines = SizeLines::new(asked);
        while !lines.done() {
            let Some(chunk) = response.chunk().await? else { break };
            lines.feed(&chunk, &mut on_size)?;
        }
        Ok(())
    }

    /// The picture the server has for an address (`pictureUrl`): a person's photo (a contact's, or
    /// their own profile picture), a company's logo or a website icon, with its bytes. `local` takes
    /// only what the server has without asking another server (`local=1`); `logo_only` skips
    /// people's pictures (`source=logo`). `message`, the JMAP id of the mail the sender is shown
    /// for, lets a company's logo show only as far as that mail authenticated (BIMI with DMARC, the
    /// website icon with an aligned DKIM signature). `Ok(None)` when the server has none; an error
    /// when it could not be asked.
    pub async fn sender_picture(
        &self,
        email: &str,
        local: bool,
        logo_only: bool,
        message: Option<&str>,
    ) -> Result<Option<(crate::pictures::PictureKind, Vec<u8>)>> {
        let Some(template) = &self.session.picture_url else {
            return Err(Error::not_supported("No sender pictures here."));
        };
        let target = picture_target(template, &self.session.home_account_id, email, local, logo_only, message);
        let Some((headers, bytes)) = self.get_from_server(&target).await? else { return Ok(None) };
        let kind = crate::pictures::PictureKind::from_header(
            headers.get("x-picture-kind").and_then(|kind| kind.to_str().ok()),
        );
        Ok(Some((kind, bytes)))
    }

    /// A picture the server's picture proxy fetched for a news item (`/jmap/image/…`, relative to
    /// the server, UwUMail-Server docs/news.md): its type and bytes, `None` when it isn't there.
    /// Only that path on the server's own site is ever asked, with the login.
    pub async fn proxied_image(&self, path: &str) -> Result<Option<(String, Vec<u8>)>> {
        let refused = || Error::invalid("That isn't a picture of the server's picture proxy.");
        if !path.starts_with("/jmap/image/") {
            return Err(refused());
        }
        let api = Url::parse(&self.session.api_url).map_err(|_| refused())?;
        let target = api.join(path).map_err(|_| refused())?;
        // After `..` and the like are resolved, it still has to be the proxy.
        if !target.path().starts_with("/jmap/image/") {
            return Err(refused());
        }
        let Some((_, bytes)) = self.get_from_server(target.as_str()).await? else { return Ok(None) };
        let Some(media_type) = crate::mail_images::image_media_type(&bytes) else { return Ok(None) };
        Ok(Some((media_type.to_string(), bytes)))
    }

    /// An authenticated GET on the server's own site, never elsewhere: `None` for a 404.
    async fn get_from_server(&self, target: &str) -> Result<Option<(reqwest::header::HeaderMap, Vec<u8>)>> {
        let to = self.check_on_site(target)?;
        let response = self
            .http
            .get(to)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .timeout(CALL_TIMEOUT)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(Error::connection(format!("The server answered {}.", response.status())));
        }
        let headers = response.headers().clone();
        Ok(Some((headers, read_limited(response, MAX_PICTURE).await?)))
    }

    /// An address the server announced, if it is on the site of the API, where the login may go.
    fn check_on_site(&self, target: &str) -> Result<Url> {
        let (Ok(api), Ok(to)) = (Url::parse(&self.session.api_url), Url::parse(target)) else {
            return Err(Error::invalid("The server announced an address that is not one."));
        };
        if !may_send_credentials(&api, &to) {
            return Err(Error::invalid("The server announced an address on another site."));
        }
        Ok(to)
    }

    /// Uploads data and returns its blob id.
    pub async fn upload(&self, bytes: Vec<u8>, mime_type: &str) -> Result<String> {
        self.upload_for(&self.session.account_id, bytes, mime_type).await
    }

    /// Uploads data into another account of the login.
    pub async fn upload_for(&self, account_id: &str, bytes: Vec<u8>, mime_type: &str) -> Result<String> {
        let url = fill(&self.session.upload_url, &[("accountId", account_id)]);
        let response = self
            .http
            .post(url)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .header(reqwest::header::CONTENT_TYPE, mime_type)
            .timeout(BLOB_TIMEOUT)
            .body(bytes)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(Error::connection(format!("Upload failed with {}.", response.status())));
        }
        let document: Value = serde_json::from_slice(&read_limited(response, MAX_SESSION).await?)
            .map_err(|_| Error::connection("The upload answer had no blob id."))?;
        document
            .get("blobId")
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::connection("The upload answer had no blob id."))
    }

    /// Opens the push connection, if the server offers one.
    pub async fn push(&self) -> Result<Option<Push>> {
        let Some(template) = &self.session.event_source_url else { return Ok(None) };
        let ping = PUSH_PING_SECONDS.to_string();
        let url = fill(template, &[("types", "*"), ("closeafter", "no"), ("ping", &ping)]);
        let response = self
            .http
            .get(url)
            .header(reqwest::header::AUTHORIZATION, self.auth.header())
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .timeout(PUSH_LIFETIME)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(Error::connection(format!("Push failed with {}.", response.status())));
        }
        Ok(Some(Push { response, buffer: String::new(), account_id: self.session.account_id.clone() }))
    }
}

fn short(text: &str) -> String {
    text.chars().take(200).collect()
}

/// An answer's body, refused as soon as it grows beyond `limit` bytes.
async fn read_limited(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let too_big = || Error::connection("The mail server's answer is too big.");
    if response.content_length().is_some_and(|length| length > limit as u64) {
        return Err(too_big());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > limit {
            return Err(too_big());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The start of an answer's body as text, for an error message; whatever can't be read is left out.
async fn read_start(mut response: reqwest::Response, limit: usize) -> String {
    let mut body = Vec::new();
    while body.len() < limit {
        match response.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            _ => break,
        }
    }
    body.truncate(limit);
    String::from_utf8_lossy(&body).into_owned()
}

/// Whether credentials given for `from` may also go to `to`: same site (e.g.
/// `fastmail.com` → `api.fastmail.com`) and never from HTTPS down to HTTP.
/// The picture sizes answer (`application/x-ndjson`), read line by line as it comes: every asked
/// address once, anything else left out.
struct SizeLines {
    pending: HashSet<String>,
    buffer: Vec<u8>,
}

impl SizeLines {
    fn new(asked: Vec<String>) -> Self {
        Self { pending: asked.into_iter().collect(), buffer: Vec::new() }
    }

    fn done(&self) -> bool {
        self.pending.is_empty()
    }

    fn feed(&mut self, chunk: &[u8], on_size: &mut impl FnMut(RemoteImageSize)) -> Result<()> {
        self.buffer.extend_from_slice(chunk);
        while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            if let Some(size) = self.parse(&line) {
                on_size(size);
            }
        }
        if self.buffer.len() > MAX_SIZE_LINE {
            return Err(Error::invalid("The server's picture sizes are not what they should be."));
        }
        Ok(())
    }

    fn parse(&mut self, line: &[u8]) -> Option<RemoteImageSize> {
        if line.len() > MAX_SIZE_LINE {
            return None;
        }
        let value: Value = serde_json::from_slice(line).ok()?;
        let url = value.get("url")?.as_str()?;
        let url = self.pending.take(url)?;
        if value.get("failed").and_then(Value::as_bool) == Some(true) {
            return Some(RemoteImageSize::failed(&url));
        }
        let side = |key: &str| value.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        Some(match (side("width"), side("height")) {
            // Only both or neither: half a size says nothing about the shape.
            (Some(width), Some(height)) => {
                RemoteImageSize { url, width: Some(width), height: Some(height), failed: false }
            }
            _ => RemoteImageSize::unknown(&url),
        })
    }
}

/// A session whose login goes only where the address the person gave (`asked`) leads: the session
/// resource on its site, and every endpoint on the site of the session resource (`base`), never from
/// HTTPS down to HTTP. Endpoints under another name than the session's (a server behind a reverse
/// proxy announcing its public name) move to the address that answered; any other site is refused
/// (security audit 2026-09-23, CC-11).
fn checked_endpoints(session: Session, asked: &Url, base: &Url) -> Result<Session> {
    if !may_send_credentials(asked, base) {
        return Err(Error::auth(format!(
            "The server sent the sign-in to {}, which isn't part of {}. UwUMail didn't send your password there.",
            base.host_str().unwrap_or("another address"),
            asked.host_str().unwrap_or("the server"),
        )));
    }
    let on_site = |endpoint: &str| Url::parse(endpoint).is_ok_and(|to| may_send_credentials(base, &to));
    let mut session = session;
    if !on_site(&session.api_url)
        && let (Some(announced), Some(working)) = (origin_of(&session.api_url), origin_of(base.as_str()))
    {
        session = session.rebased(&announced, &working);
    }
    let endpoints = [&session.api_url, &session.download_url, &session.upload_url];
    if endpoints.into_iter().chain(session.event_source_url.as_ref()).any(|endpoint| !on_site(endpoint)) {
        return Err(Error::connection(
            "The JMAP server named addresses on another site or without encryption for your login. UwUMail refused.",
        ));
    }
    Ok(session)
}

fn may_send_credentials(from: &Url, to: &Url) -> bool {
    if from.scheme() == "https" && to.scheme() != "https" {
        return false;
    }
    let (Some(a), Some(b)) = (from.host_str(), to.host_str()) else { return false };
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    // An IP address is a site of its own: read as names, 192.0.2.1 and 198.51.100.1 would share "0.1"
    // (as audit C-9 found for CalDAV).
    let site = crate::calendar::dav::site;
    site(a) == site(b) && !site(a).is_empty()
}

/// GETs the session resource. Redirects that change the host drop the
/// Authorization header; they're followed again with it only within the same site.
async fn fetch_session(http: &reqwest::Client, url: &Url, auth: &Auth) -> Result<(Value, Url)> {
    let mut target = url.clone();
    for _ in 0..3 {
        let response = http
            .get(target.clone())
            .header(reqwest::header::AUTHORIZATION, auth.header())
            .header(reqwest::header::ACCEPT, "application/json")
            .timeout(CALL_TIMEOUT)
            .send()
            .await?;
        let status = response.status();
        let landed = response.url().clone();
        if (status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN) && landed != target
        {
            if !may_send_credentials(url, &landed) {
                return Err(Error::auth(format!(
                    "The server sent the sign-in to {}, which isn't part of {}. UwUMail didn't send your password there.",
                    landed.host_str().unwrap_or("another address"),
                    url.host_str().unwrap_or("the server"),
                )));
            }
            target = landed;
            continue;
        }
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(Error::auth("The user name or password is wrong."));
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::not_supported("There's no JMAP server at this address."));
        }
        if !status.is_success() {
            return Err(Error::connection(format!("The JMAP server answered {status}.")));
        }
        let body = read_limited(response, MAX_SESSION).await?;
        // Not JSON from a working address is likelier a captive portal or a proxy's error page than
        // no JMAP at all: a connection problem, asked again, not "no JMAP here" remembered.
        let document: Value = serde_json::from_slice(&body)
            .map_err(|_| Error::connection("The JMAP server sent something that isn't JMAP."))?;
        return Ok((document, landed));
    }
    Err(Error::auth("The user name or password is wrong."))
}

/// A server-sent event stream announcing state changes.
pub struct Push {
    response: reqwest::Response,
    buffer: String,
    account_id: String,
}

/// What a push said changed for the account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StateChange {
    /// The new state per type, e.g. `Email` → `s12`. `None` when the event couldn't be read, so
    /// anything may have changed.
    pub types: Option<HashMap<String, String>>,
    /// Space reminders that rang (the EventSource's `spaceReminder` events), with the app's
    /// account id once the engine took them. They change no data.
    pub reminders: Vec<crate::jmap_space::SpaceReminder>,
    /// The evening review (the EventSource's `spaceReview` event), like `reminders`.
    pub review: Option<crate::jmap_space::SpaceReview>,
    /// December's offer of a year review (the EventSource's `spaceYearReview` event), like `review`.
    pub year_review: Option<crate::jmap_space::SpaceYearReview>,
}

impl StateChange {
    /// The new state of `kind`, if the push named it.
    pub fn state_of(&self, kind: &str) -> Option<&str> {
        self.types.as_ref().and_then(|types| types.get(kind)).map(String::as_str)
    }

    /// Whether `kind` may have changed: named, or the event didn't say.
    pub fn may_have_changed(&self, kind: &str) -> bool {
        self.types.as_ref().is_none_or(|types| types.contains_key(kind))
    }

    /// Whether only these types changed (and the event said so).
    pub fn only(&self, kinds: &[&str]) -> bool {
        self.types.as_ref().is_some_and(|types| types.keys().all(|kind| kinds.contains(&kind.as_str())))
    }
}

impl Push {
    /// Waits until the server reports that something changed, and says what.
    pub async fn changed(&mut self) -> Result<StateChange> {
        loop {
            while let Some(end) = self.buffer.find("\n\n") {
                let event: String = self.buffer.drain(..end + 2).collect();
                if is_state_change(&event) {
                    return Ok(state_change(&event, &self.account_id));
                }
                if let Some(reminder) = space_reminder(&event, &self.account_id) {
                    return Ok(StateChange {
                        types: Some(HashMap::new()),
                        reminders: vec![reminder],
                        ..StateChange::default()
                    });
                }
                if let Some(review) = space_review(&event, &self.account_id) {
                    return Ok(StateChange {
                        types: Some(HashMap::new()),
                        review: Some(review),
                        ..StateChange::default()
                    });
                }
                if let Some(year_review) = space_year_review(&event, &self.account_id) {
                    return Ok(StateChange {
                        types: Some(HashMap::new()),
                        year_review: Some(year_review),
                        ..StateChange::default()
                    });
                }
            }
            let chunk = timeout(PUSH_SILENCE, self.response.chunk())
                .await
                .map_err(|_| Error::connection("The push connection went quiet."))??
                .ok_or_else(|| Error::connection("The push connection closed."))?;
            self.buffer.push_str(&String::from_utf8_lossy(&chunk).replace("\r\n", "\n"));
            if self.buffer.len() > 1024 * 1024 {
                self.buffer.clear();
            }
        }
    }
}

/// The changed types of one account in a `StateChange` event block.
pub fn state_change(event: &str, account_id: &str) -> StateChange {
    let data: String =
        event.lines().filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect::<Vec<_>>().join("\n");
    let Ok(document) = serde_json::from_str::<Value>(&data) else { return StateChange::default() };
    let Some(changed) = document.get("changed").and_then(Value::as_object) else { return StateChange::default() };
    let types = changed
        .get(account_id)
        .and_then(Value::as_object)
        .map(|types| {
            types.iter().filter_map(|(kind, state)| Some((kind.clone(), state.as_str()?.to_string()))).collect()
        })
        .unwrap_or_default();
    StateChange { types: Some(types), ..StateChange::default() }
}

/// A `spaceReminder` event block of the account (UwUMail-Server docs/jmap-space.md), or `None`.
pub fn space_reminder(event: &str, account_id: &str) -> Option<crate::jmap_space::SpaceReminder> {
    crate::jmap_space::parse_reminder(&named_event(event, "spaceReminder")?)
        .filter(|reminder| reminder.account_id == account_id)
}

/// A `spaceReview` event block of the account, or `None`.
pub fn space_review(event: &str, account_id: &str) -> Option<crate::jmap_space::SpaceReview> {
    crate::jmap_space::parse_review(&named_event(event, "spaceReview")?)
        .filter(|review| review.account_id == account_id)
}

/// A `spaceYearReview` event block of the account, or `None`.
pub fn space_year_review(event: &str, account_id: &str) -> Option<crate::jmap_space::SpaceYearReview> {
    crate::jmap_space::parse_year_review(&named_event(event, "spaceYearReview")?)
        .filter(|review| review.account_id == account_id)
}

/// The JSON data of an event block named `name`.
fn named_event(event: &str, name: &str) -> Option<Map<String, Value>> {
    if !event.lines().any(|line| line.strip_prefix("event:").is_some_and(|named| named.trim() == name)) {
        return None;
    }
    let data: String =
        event.lines().filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect::<Vec<_>>().join("\n");
    serde_json::from_str(&data).ok()
}

/// Whether one server-sent event block is a JMAP `StateChange`.
pub fn is_state_change(event: &str) -> bool {
    let mut name = "message";
    let mut data = String::new();
    for line in event.lines() {
        if let Some(value) = line.strip_prefix("event:") {
            name = value.trim();
        } else if let Some(value) = line.strip_prefix("data:") {
            data.push_str(value.trim_start());
        }
    }
    name == "state" || (name == "message" && data.contains("StateChange"))
}

/// Finds the JMAP session URL for an address without signing in, or `None`.
/// Only HTTPS addresses are probed; a server that asks for a login counts.
///
/// The answer becomes where the password goes, and the site the calendar and address book trust
/// with it, so only an answer on the site of one of `mail_hosts` (the IMAP and SMTP servers) is
/// taken. The places asked (the mail domain's website, its SRV record) and wherever they redirect
/// to are chosen by others: a website operator or a forged DNS answer must not be able to name a
/// server of theirs (security audit 2026-09-23, CC-7).
pub async fn discover(http: &reqwest::Client, domain: &str, mail_hosts: &[&str]) -> Option<String> {
    let domain = domain.trim().to_ascii_lowercase();
    let host = mail_hosts.first().map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty());
    for (known, session) in KNOWN_SESSIONS {
        let matches = |name: &str| name == *known || name.ends_with(&format!(".{known}"));
        if matches(&domain) || host.as_deref().is_some_and(matches) {
            return Some((*session).to_string());
        }
    }

    let mut candidates: Vec<String> = Vec::new();
    if let Some(resolver) = crate::autoconfig::resolver().await
        && let Some((target, port)) = crate::autoconfig::srv(&resolver, &format!("_jmap._tcp.{domain}.")).await
    {
        candidates.push(if port == 443 {
            format!("https://{target}/.well-known/jmap")
        } else {
            format!("https://{target}:{port}/.well-known/jmap")
        });
    }
    // Every mail server is asked, the MX host among them when the caller passes it.
    let servers =
        mail_hosts.iter().map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase()).filter(|h| !h.is_empty());
    for name in
        std::iter::once(domain.clone()).chain(servers).chain([format!("mail.{domain}"), format!("jmap.{domain}")])
    {
        let url = format!("https://{name}/.well-known/jmap");
        if !candidates.contains(&url) {
            candidates.push(url);
        }
    }

    let probes = candidates.iter().map(|url| probe(http, url));
    let mut found = futures::future::join_all(probes).await.into_iter().flatten();
    found.find(|landed| on_mail_site(landed, mail_hosts))
}

/// Whether a discovered session address is an HTTPS address on the site of one of the mail servers.
pub fn on_mail_site(url: &str, mail_hosts: &[&str]) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    let Some(host) = url.host_str().filter(|_| url.scheme() == "https") else { return false };
    let site = crate::calendar::dav::site(host);
    mail_hosts.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).any(|h| crate::calendar::dav::site(h) == site)
}

async fn probe(http: &reqwest::Client, url: &str) -> Option<String> {
    let response = http.get(url).timeout(PROBE_TIMEOUT).send().await.ok()?;
    let status = response.status();
    let landed = response.url().to_string();
    let asks_for_login = (status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN)
        && response.headers().contains_key(reqwest::header::WWW_AUTHENTICATE);
    if asks_for_login {
        return Some(landed);
    }
    if status.is_success() {
        let body = read_limited(response, MAX_SESSION).await.ok()?;
        let document: Map<String, Value> = serde_json::from_slice(&body).ok()?;
        return document
            .get("capabilities")
            .and_then(Value::as_object)
            .is_some_and(|c| c.contains_key(CORE))
            .then_some(landed);
    }
    None
}

/// Message flags from JMAP keywords.
pub fn flags_from_keywords(keywords: Option<&Value>) -> crate::model::MessageFlags {
    let has = |name: &str| {
        keywords.and_then(Value::as_object).is_some_and(|map| {
            map.iter().any(|(key, value)| key.eq_ignore_ascii_case(name) && value.as_bool() == Some(true))
        })
    };
    crate::model::MessageFlags {
        seen: has("$seen"),
        flagged: has("$flagged"),
        answered: has("$answered"),
        draft: has("$draft"),
    }
}

/// The own keywords among JMAP keywords (lower case, without the `$` system ones except
/// `$notforai` and `$aidraft`), e.g. labels.
pub fn own_keywords(keywords: Option<&Value>) -> Vec<String> {
    keywords
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter(|(key, value)| {
                    value.as_bool() == Some(true)
                        && (!key.starts_with('$') || kept_system_keyword(key))
                        && key.len() <= 64
                })
                .map(|(key, _)| key.to_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

/// A folder role from a JMAP mailbox role.
pub fn role_from_jmap(role: Option<&str>) -> Option<crate::model::FolderRole> {
    use crate::model::FolderRole;
    Some(match role?.to_ascii_lowercase().as_str() {
        "inbox" => FolderRole::Inbox,
        "sent" => FolderRole::Sent,
        "drafts" => FolderRole::Drafts,
        "archive" => FolderRole::Archive,
        "trash" => FolderRole::Trash,
        "junk" => FolderRole::Junk,
        _ => return None,
    })
}

/// Rebuilds a header block from JMAP's raw `headers` property, for messages too big to download while syncing.
pub fn header_block(headers: &[Value]) -> Vec<u8> {
    let mut out = String::new();
    for header in headers {
        let (Some(name), Some(value)) =
            (header.get("name").and_then(Value::as_str), header.get("value").and_then(Value::as_str))
        else {
            continue;
        };
        out.push_str(name);
        out.push(':');
        out.push_str(value);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// Groups ids by account for requests that address many emails.
pub fn chunks<T: Clone>(items: &[T], size: usize) -> Vec<Vec<T>> {
    items.chunks(size.max(1)).map(<[T]>::to_vec).collect()
}

/// `{ "id": { patch } }` for Email/set updates.
pub fn patch_all(ids: &[String], patch: &Value) -> Value {
    Value::Object(ids.iter().map(|id| (id.clone(), patch.clone())).collect())
}

/// Picks one local folder for an email that JMAP may keep in several mailboxes.
pub fn primary_mailbox<'a, F>(
    mailbox_ids: Option<&Value>,
    folders: &'a HashMap<String, F>,
    role_of: impl Fn(&F) -> Option<crate::model::FolderRole>,
) -> Option<&'a F> {
    use crate::model::FolderRole;
    let rank = |role: Option<FolderRole>| match role {
        Some(FolderRole::Trash) => 0,
        Some(FolderRole::Junk) => 1,
        Some(FolderRole::Inbox) => 2,
        None => 3,
        Some(FolderRole::Drafts) => 4,
        Some(FolderRole::Sent) => 5,
        Some(FolderRole::Archive) => 6,
    };
    let mut ids: Vec<&String> = mailbox_ids?
        .as_object()?
        .iter()
        .filter(|(_, member)| member.as_bool() == Some(true))
        .map(|(id, _)| id)
        .filter(|id| folders.contains_key(*id))
        .collect();
    ids.sort_by_key(|id| (rank(role_of(&folders[*id])), (*id).clone()));
    ids.first().map(|id| &folders[*id])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FolderRole;

    #[test]
    fn asks_for_pictures_per_address_with_the_lookups_options() {
        let template = "https://mail.example.com/jmap/picture/{accountId}?email={email}";
        assert_eq!(
            picture_target(template, "a1", "Kai+x@example.com", false, false, None),
            "https://mail.example.com/jmap/picture/a1?email=Kai%2Bx%40example.com"
        );
        assert_eq!(
            picture_target(template, "a1", "kai@example.com", true, true, None),
            "https://mail.example.com/jmap/picture/a1?email=kai%40example.com&source=logo&local=1"
        );
        assert_eq!(
            picture_target(
                "https://mail.example.com/p/{accountId}/{email}",
                "a1",
                "kai@example.com",
                true,
                false,
                None
            ),
            "https://mail.example.com/p/a1/kai%40example.com?local=1"
        );
        assert_eq!(
            picture_target(template, "a1", "news@shop.example", false, false, Some("e42")),
            "https://mail.example.com/jmap/picture/a1?email=news%40shop.example&message=e42"
        );
    }

    #[test]
    fn resolves_relative_session_urls() {
        let base = Url::parse("http://127.0.0.1:18080/jmap/session").unwrap();
        assert_eq!(absolute(&base, "/jmap/"), "http://127.0.0.1:18080/jmap/");
        assert_eq!(absolute(&base, "upload/{accountId}/"), "http://127.0.0.1:18080/jmap/upload/{accountId}/");
        assert_eq!(absolute(&base, "https://api.example/jmap/"), "https://api.example/jmap/");
        assert_eq!(
            fill(
                "/download/{accountId}/{blobId}/{name}?accept={type}",
                &[("accountId", "u1"), ("blobId", "b 2"), ("name", "a/b.eml"), ("type", "message/rfc822")]
            ),
            "/download/u1/b%202/a%2Fb.eml?accept=message%2Frfc822"
        );
    }

    #[test]
    fn reads_a_session_and_moves_it_to_a_reachable_origin() {
        let document = json!({
            "capabilities": { CORE: { "maxObjectsInGet": 250, "maxCallsInRequest": 8 }, MAIL: {}, SUBMISSION: {} },
            "primaryAccounts": { MAIL: "c", SUBMISSION: "c" },
            "username": "mini@uwumail.test",
            "apiUrl": "https://mail.uwumail.test/jmap/",
            "downloadUrl": "https://mail.uwumail.test/jmap/download/{accountId}/{blobId}/{name}?accept={type}",
            "uploadUrl": "https://mail.uwumail.test/jmap/upload/{accountId}/",
            "eventSourceUrl": "https://mail.uwumail.test/jmap/eventsource/?types={types}&closeafter={closeafter}&ping={ping}",
            "state": "x"
        });
        let base = Url::parse("http://127.0.0.1:18080/jmap/session").unwrap();
        let session = Session::parse(&document, &base).unwrap();
        assert_eq!(session.account_id, "c");
        assert_eq!(session.submission_account_id.as_deref(), Some("c"));
        assert_eq!(session.max_objects_in_get, 250);
        assert_eq!(session.max_delayed_send, 0, "no send later without maxDelayedSend");
        let moved = session.rebased("https://mail.uwumail.test", "http://127.0.0.1:18080");
        assert_eq!(moved.api_url, "http://127.0.0.1:18080/jmap/");
        assert!(moved.event_source_url.unwrap().starts_with("http://127.0.0.1:18080/jmap/eventsource/"));

        let no_mail = json!({ "capabilities": { CORE: {} }, "apiUrl": "/", "downloadUrl": "/", "uploadUrl": "/" });
        assert_eq!(Session::parse(&no_mail, &base).unwrap_err().code, ErrorCode::NotSupported);
        assert_eq!(session.image_url, None, "an ordinary server fetches no pictures for us");
        assert_eq!(session.trackers, None, "nor says anything about trackers");

        let mut later = document.clone();
        later["accounts"] = json!({ "c": { "accountCapabilities": { SUBMISSION: { "maxDelayedSend": 2_592_000 } } } });
        assert_eq!(Session::parse(&later, &base).unwrap().max_delayed_send, 2_592_000);
        later["accounts"]["c"]["accountCapabilities"][SUBMISSION]["maxDelayedSend"] = json!("30");
        assert_eq!(Session::parse(&later, &base).unwrap().max_delayed_send, 0, "only a number counts");
        assert_eq!(Session::parse(&later, &base).unwrap().internal_domains, None, "older servers: no restriction");

        let mut internal = document.clone();
        internal["accounts"] = json!({ "c": { "accountCapabilities": { SUBMISSION: {
            "uwuInternalOnly": true, "uwuInternalDomains": ["uwumail.test", "Team.Example"]
        } } } });
        let session = Session::parse(&internal, &base).unwrap();
        let domains = vec!["team.example".to_string(), "uwumail.test".to_string()];
        assert_eq!(session.internal_domains.as_ref(), Some(&domains));
        // A shared mailbox sends through the login, so the same rule holds there.
        internal["accounts"]["s"] = json!({ "name": "team@uwumail.test", "isPersonal": false,
            "accountCapabilities": { MAIL: {} } });
        let session = Session::parse(&internal, &base).unwrap();
        assert_eq!(session.shared_view("s").unwrap().internal_domains, Some(domains));
    }

    /// A UwUMail session of a member of a shared mailbox (UwUMail-Server sharing.rs `add_to_session`).
    fn session_with_shared_accounts() -> Value {
        json!({
            "capabilities": { CORE: {}, MAIL: {}, SUBMISSION: {}, PRINCIPALS: {}, SIEVE: {},
                REMOTE: { "imageUrl": "/jmap/remote/{accountId}?url={url}" } },
            "primaryAccounts": { MAIL: "a1", SUBMISSION: "a1", PRINCIPALS: "a1", SIEVE: "a1" },
            "accounts": {
                "a1": { "name": "mini@uwumail.test", "isPersonal": true, "isReadOnly": false,
                    "accountCapabilities": { MAIL: { "mayCreateTopLevelMailbox": true }, SUBMISSION: {} } },
                "a7": { "name": "support@uwumail.test", "isPersonal": false, "isReadOnly": false,
                    "accountCapabilities": { MAIL: { "mayCreateTopLevelMailbox": false } } },
                "a3": { "name": "Leni@uwumail.test", "isPersonal": false, "isReadOnly": true,
                    "accountCapabilities": { MAIL: {} } },
                "a4": { "name": "calendar-only@uwumail.test", "isPersonal": false,
                    "accountCapabilities": { CALENDARS: {} } },
                "a5": { "name": "no-flag@uwumail.test", "accountCapabilities": { MAIL: {} } },
                "a6": { "name": " ", "isPersonal": false, "accountCapabilities": { MAIL: {} } }
            },
            "username": "mini@uwumail.test",
            "apiUrl": "https://mail.uwumail.test/jmap/",
            "downloadUrl": "https://mail.uwumail.test/jmap/download/{accountId}/{blobId}/{name}?accept={type}",
            "uploadUrl": "https://mail.uwumail.test/jmap/upload/{accountId}/",
            "eventSourceUrl": "https://mail.uwumail.test/jmap/eventsource/?types={types}&closeafter={closeafter}&ping={ping}",
            "state": "s1-s7w-s3r"
        })
    }

    #[test]
    fn lists_the_shared_mail_accounts_of_a_session() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let session = Session::parse(&session_with_shared_accounts(), &base).unwrap();
        assert_eq!(session.account_id, "a1");
        assert_eq!(session.home_account_id, "a1");
        // Only other people's mail accounts, by name; neither calendars alone nor unnamed ones.
        assert_eq!(
            session.shared_accounts,
            vec![
                SharedAccount { id: "a3".into(), name: "Leni@uwumail.test".into(), read_only: true, vacation: false },
                SharedAccount {
                    id: "a7".into(),
                    name: "support@uwumail.test".into(),
                    read_only: false,
                    vacation: false
                },
            ]
        );

        let view = session.shared_view("a7").unwrap();
        assert_eq!(view.account_id, "a7");
        assert_eq!(view.home_account_id, "a1", "pictures are still fetched for the own account");
        assert_eq!(view.submission_account_id, None, "sending goes through the own account");
        assert_eq!(view.sieve_account_id, None);
        assert!(view.shared_accounts.is_empty() && !view.principals);
        assert_eq!(view.api_url, session.api_url);
        assert!(view.event_source_url.is_some(), "push follows a shared account too");
        assert!(session.shared_view("a4").is_none() && session.shared_view("a1").is_none());

        let without = json!({
            "capabilities": { CORE: {}, MAIL: {} },
            "primaryAccounts": { MAIL: "a1" },
            "apiUrl": "/jmap/", "downloadUrl": "/d", "uploadUrl": "/u"
        });
        assert!(Session::parse(&without, &base).unwrap().shared_accounts.is_empty());
    }

    #[test]
    fn discovery_only_takes_a_session_on_the_mail_servers_site() {
        let mail = ["imap.mailhost.example", "smtp.mailhost.example"];
        assert!(on_mail_site("https://mailhost.example/.well-known/jmap", &mail));
        assert!(on_mail_site("https://jmap.mailhost.example/jmap/session", &mail));
        // Where the mail domain's website or a forged SRV record may point.
        assert!(!on_mail_site("https://shop.example/.well-known/jmap", &mail));
        assert!(!on_mail_site("https://login.elsewhere.example/jmap/session", &mail));
        // Never unencrypted, not even on the right site.
        assert!(!on_mail_site("http://jmap.mailhost.example/jmap/session", &mail));
        assert!(!on_mail_site("https://192.0.2.1/jmap/session", &["192.0.2.2"]));
        assert!(!on_mail_site("not a url", &mail));
    }

    #[test]
    fn a_uwumail_server_fetches_pictures_for_us() {
        let document = json!({
            "capabilities": { CORE: {}, MAIL: {}, REMOTE: {
                "imageUrl": "/jmap/image/{accountId}?url={url}",
                "pictureUrl": "https://mail.uwumail.test/jmap/picture/{accountId}?email={email}"
            } },
            "primaryAccounts": { MAIL: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/d", "uploadUrl": "/u"
        });
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let session = Session::parse(&document, &base).unwrap();
        let image = fill(
            session.image_url.as_deref().unwrap(),
            &[("accountId", "a1"), ("url", "https://cdn.example/a.png?w=1")],
        );
        assert_eq!(image, "https://mail.uwumail.test/jmap/image/a1?url=https%3A%2F%2Fcdn.example%2Fa.png%3Fw%3D1");
        let moved = session.rebased("https://mail.uwumail.test", "http://127.0.0.1:18080");
        assert!(moved.picture_url.unwrap().starts_with("http://127.0.0.1:18080/jmap/picture/"));
        assert_eq!(session.image_sizes_url, None, "a server of before 0.18 tells no sizes");
        assert_eq!(session.trackers, None, "an older server says nothing about trackers");

        let mut trackers = document.clone();
        trackers["capabilities"][REMOTE]["trackers"] =
            json!({ "block": true, "enforced": false, "extra": ["pixel.example.net"] });
        let policy = Session::parse(&trackers, &base).unwrap().trackers.unwrap();
        assert_eq!(policy, TrackerPolicy { block: true, enforced: false, extra: vec!["pixel.example.net".into()] });
        trackers["capabilities"][REMOTE]["trackers"] = json!({ "enforced": true });
        let policy = Session::parse(&trackers, &base).unwrap().trackers.unwrap();
        assert!(policy.block && policy.enforced && policy.extra.is_empty(), "blocks unless told otherwise");

        let mut remote = document.clone();
        remote["capabilities"][REMOTE]["imageSizesUrl"] = json!("/jmap/image/{accountId}/sizes");
        let session = Session::parse(&remote, &base).unwrap();
        let sizes = fill(session.image_sizes_url.as_deref().unwrap(), &[("accountId", "a1")]);
        assert_eq!(sizes, "https://mail.uwumail.test/jmap/image/a1/sizes");
    }

    #[test]
    fn picture_sizes_are_taken_line_by_line_and_once_each() {
        let asked = vec![
            "https://cdn.example/a.png".to_string(),
            "https://t.example/p.gif".to_string(),
            "https://cdn.example/c.svg".to_string(),
        ];
        let mut lines = SizeLines::new(asked);
        let mut sizes = Vec::new();
        let mut take = |size| sizes.push(size);
        // Split anywhere, also inside a line and inside a multi-byte character.
        let answer = "{\"url\":\"https://cdn.example/a.png\",\"width\":1200,\"height\":600}\n\
            {\"url\":\"https://elsewhere.example/x.png\",\"width\":1,\"height\":1}\n\
            not json\n\
            {\"url\":\"https://cdn.example/a.png\",\"width\":1,\"height\":1,\"note\":\"ü\"}\n\
            {\"url\":\"https://t.example/p.gif\",\"failed\":true}\n\
            {\"url\":\"https://cdn.example/c.svg\",\"width\":300,\"height\":null}\n";
        for chunk in answer.as_bytes().chunks(7) {
            lines.feed(chunk, &mut take).unwrap();
        }
        assert!(lines.done());
        assert_eq!(
            sizes,
            vec![
                RemoteImageSize {
                    url: "https://cdn.example/a.png".into(),
                    width: Some(1200),
                    height: Some(600),
                    failed: false
                },
                RemoteImageSize::failed("https://t.example/p.gif"),
                RemoteImageSize::unknown("https://cdn.example/c.svg"),
            ]
        );

        let mut endless = SizeLines::new(vec!["https://cdn.example/a.png".into()]);
        let long = vec![b'x'; MAX_SIZE_LINE + 1];
        assert!(endless.feed(&long, &mut |_| {}).is_err(), "a line without end is no answer");
    }

    #[test]
    fn keeps_credentials_within_the_site() {
        let url = |s: &str| Url::parse(s).unwrap();
        assert!(may_send_credentials(
            &url("https://fastmail.com/.well-known/jmap"),
            &url("https://api.fastmail.com/jmap/session")
        ));
        assert!(may_send_credentials(
            &url("http://127.0.0.1:8080/.well-known/jmap"),
            &url("http://127.0.0.1:8080/jmap/session")
        ));
        assert!(!may_send_credentials(&url("https://mail.example.com/"), &url("http://mail.example.com/jmap")));
        assert!(!may_send_credentials(&url("https://mail.example.com/"), &url("https://collector.example.net/jmap")));
        assert!(!may_send_credentials(&url("https://a.github.io/"), &url("https://b.github.io/")));
        assert!(!may_send_credentials(&url("http://192.0.2.1/jmap"), &url("http://198.51.100.1/jmap")));
        assert!(!may_send_credentials(&url("http://127.0.0.1:8080/"), &url("http://127.0.0.2:8080/")));
    }

    #[test]
    fn finds_method_errors_by_call_id() {
        let responses = Responses(vec![
            ("Email/changes".into(), json!({ "newState": "2" }), "0".into()),
            ("error".into(), json!({ "type": "cannotCalculateChanges" }), "1".into()),
            ("EmailSubmission/set".into(), json!({ "created": {} }), "2".into()),
            ("Email/set".into(), json!({ "updated": {} }), "2".into()),
        ]);
        assert_eq!(responses.get(0, "Email/changes").unwrap()["newState"], "2");
        assert_eq!(responses.get(1, "Email/get").unwrap_err().kind, "cannotCalculateChanges");
        assert!(responses.get(2, "Email/set").is_ok());
        let failed = json!({ "notUpdated": { "m1": { "type": "notFound" } } });
        assert_eq!(set_errors(&failed).unwrap().kind, "notFound");
        assert!(set_errors(&json!({ "updated": { "m1": null } })).is_none());
    }

    #[test]
    fn recognizes_push_events() {
        assert!(is_state_change("event: state\ndata: {\"@type\":\"StateChange\",\"changed\":{}}\n\n"));
        assert!(is_state_change("data: {\"@type\":\"StateChange\"}\n\n"));
        assert!(!is_state_change("event: ping\ndata: {\"interval\":60}\n\n"));
    }

    #[test]
    fn reads_what_a_push_says_changed() {
        let event = "event: state\ndata: {\"@type\":\"StateChange\",\"changed\":{\"a1\":{\"UserSettings\":\"43\"},\"a2\":{\"Email\":\"9\"}}}\n\n";
        let change = state_change(event, "a1");
        assert_eq!(change.state_of("UserSettings"), Some("43"));
        assert!(change.may_have_changed("UserSettings"));
        assert!(!change.may_have_changed("Email"));
        assert!(change.only(&["UserSettings"]));

        // Another account's change is nothing for this one.
        let other = state_change(event, "a3");
        assert!(!other.may_have_changed("Email") && other.only(&["UserSettings"]));

        // An event that can't be read may mean anything.
        let reminder = "event: spaceReminder\ndata: {\"@type\":\"SpaceReminder\",\"accountId\":\"a1\",\"spaceTaskId\":\"st4\",\"title\":\"Tee\"}\n\n";
        assert_eq!(space_reminder(reminder, "a1").map(|r| r.task_id), Some("st4".into()));
        assert_eq!(space_reminder(reminder, "a3"), None, "another account's");
        let review = "event: spaceReview\ndata: {\"@type\":\"SpaceReview\",\"accountId\":\"a1\",\"date\":\"2026-12-21\",\"done\":[\"Tee\"],\"doneCount\":1,\"left\":0}\n\n";
        assert_eq!(space_review(review, "a1").map(|r| r.done), Some(vec!["Tee".to_string()]));
        assert_eq!(space_review(review, "a3"), None, "another account's");
        assert_eq!(space_review(reminder, "a1"), None);
        let year =
            "event: spaceYearReview\ndata: {\"@type\":\"SpaceYearReview\",\"accountId\":\"a1\",\"year\":2026}\n\n";
        assert_eq!(space_year_review(year, "a1").map(|r| r.year), Some(2026));
        assert_eq!(space_year_review(year, "a3"), None, "another account's");
        assert_eq!(space_year_review(review, "a1"), None);
        assert_eq!(space_reminder("event: state\ndata: {}\n\n", "a1"), None);
        let unreadable = state_change("data: {\"@type\":\"StateChange\"\n\n", "a1");
        assert!(unreadable.may_have_changed("Email") && !unreadable.only(&["UserSettings"]));
    }

    #[test]
    fn notices_the_settings_extension() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, SETTINGS: {} },
            "primaryAccounts": { MAIL: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        assert!(Session::parse(&document, &base).unwrap().user_settings);
        document["capabilities"].as_object_mut().unwrap().remove(SETTINGS);
        assert!(!Session::parse(&document, &base).unwrap().user_settings);
    }

    #[test]
    fn offers_the_backups_only_for_the_own_account() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, BACKUPS: {} },
            "primaryAccounts": { MAIL: "a1", BACKUPS: "a1" },
            "accounts": { "a1": { "accountCapabilities": { MAIL: {}, BACKUPS: {} } } },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert!(session.backups);
        document["accounts"]["a1"]["accountCapabilities"].as_object_mut().unwrap().remove(BACKUPS);
        assert!(!Session::parse(&document, &base).unwrap().backups, "only where the own account names it");
    }

    #[test]
    fn notices_signatures_per_domain() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, SIGNATURES: { "maxSize": 262_144 } },
            "primaryAccounts": { MAIL: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        assert_eq!(Session::parse(&document, &base).unwrap().signatures_account_id.as_deref(), Some("a1"));
        document["primaryAccounts"][SIGNATURES] = json!("a2");
        assert_eq!(Session::parse(&document, &base).unwrap().signatures_account_id.as_deref(), Some("a2"));
        document["capabilities"].as_object_mut().unwrap().remove(SIGNATURES);
        assert!(Session::parse(&document, &base).unwrap().signatures_account_id.is_none());
    }

    #[test]
    fn notices_rules_and_calendars() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, SIEVE: { "implementation": "UwUMail Server" }, CALENDARS: {} },
            "primaryAccounts": { MAIL: "a1", SIEVE: "a1", CALENDARS: "c9" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert_eq!(session.sieve_account_id.as_deref(), Some("a1"));
        assert_eq!(session.calendar_account_id.as_deref(), Some("c9"));
        // Without its own primary account an extension uses the mail account.
        document["primaryAccounts"].as_object_mut().unwrap().remove(CALENDARS);
        assert_eq!(Session::parse(&document, &base).unwrap().calendar_account_id.as_deref(), Some("a1"));
        document["capabilities"].as_object_mut().unwrap().remove(SIEVE);
        assert_eq!(Session::parse(&document, &base).unwrap().sieve_account_id, None);
    }

    #[test]
    fn reads_the_push_key_and_session_state() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let key = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"; // gitleaks:allow (public test key)
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, WEBPUSH_VAPID: { "applicationServerKey": key } },
            "primaryAccounts": { MAIL: "a1", CALENDARS: "c9" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
            "state": "75128aab4b1b",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert_eq!(session.vapid_key.as_deref(), Some(key));
        assert_eq!(session.state.as_deref(), Some("75128aab4b1b"));
        document["capabilities"].as_object_mut().unwrap().remove(WEBPUSH_VAPID);
        assert_eq!(Session::parse(&document, &base).unwrap().vapid_key, None, "push without a key is plain Web Push");
    }

    #[test]
    fn prm_follows_the_session_and_the_own_account() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, CONTACTS: {}, PRM: {} },
            "accounts": { "a1": { "accountCapabilities": { MAIL: {}, CONTACTS: {}, PRM: { "calendars": true } } } },
            "primaryAccounts": { MAIL: "a1", PRM: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert!(session.prm && session.prm_calendars && !session.prm_channels);
        document["capabilities"][PRM_CHANNELS] = json!({});
        document["accounts"]["a1"]["accountCapabilities"][PRM_CHANNELS] = json!({ "enabled": true });
        assert!(Session::parse(&document, &base).unwrap().prm_channels);
        document["accounts"]["a1"]["accountCapabilities"][PRM] = json!({ "calendars": false });
        let session = Session::parse(&document, &base).unwrap();
        assert!(session.prm && !session.prm_calendars);
        document["accounts"]["a1"]["accountCapabilities"].as_object_mut().unwrap().remove(PRM);
        let session = Session::parse(&document, &base).unwrap();
        assert!(!session.prm && !session.prm_calendars);
    }

    #[test]
    fn mcp_follows_the_session_and_the_own_account() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, MCP: {} },
            "accounts": {
                "a1": { "accountCapabilities": { MAIL: {}, MCP: { "enabled": true, "approvalTtlSecs": 3600 } } },
                "a2": { "name": "team@uwumail.test", "isPersonal": false, "accountCapabilities": { MAIL: {} } },
            },
            "primaryAccounts": { MAIL: "a1", MCP: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert_eq!(session.mcp, Some(McpSession { enabled: true, approval_ttl_secs: 3600 }));
        assert_eq!(session.shared_view("a2").unwrap().mcp, None, "approvals are the login's own");
        // Switched off: approvals can still be read and declined.
        document["accounts"]["a1"]["accountCapabilities"][MCP] = json!({ "enabled": false });
        let off = Session::parse(&document, &base).unwrap().mcp.unwrap();
        assert!(!off.enabled);
        assert_eq!(off.approval_ttl_secs, 86_400);
        // Only in the session, not the account: nothing.
        document["accounts"]["a1"]["accountCapabilities"].as_object_mut().unwrap().remove(MCP);
        assert_eq!(Session::parse(&document, &base).unwrap().mcp, None);
        document["capabilities"].as_object_mut().unwrap().remove(MCP);
        document["accounts"]["a1"]["accountCapabilities"][MCP] = json!({ "enabled": true });
        assert_eq!(Session::parse(&document, &base).unwrap().mcp, None);
    }

    #[test]
    fn keeps_the_not_for_ai_and_ai_draft_keywords() {
        let keywords = json!({ "$seen": true, "$NotForAI": true, "$aiDraft": true, "$junk": true, "rechnung": true });
        let mut own = own_keywords(Some(&keywords));
        own.sort();
        assert_eq!(own, ["$aidraft", "$notforai", "rechnung"]);
        assert!(kept_system_keyword("$notforai") && !kept_system_keyword("$draft"));
    }

    #[test]
    fn news_only_in_the_own_account_of_a_session_that_names_it() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, NEWS: {} },
            "accounts": {
                "a1": { "accountCapabilities": { MAIL: {}, NEWS: { "maxSources": 500 } } },
                "a2": { "isPersonal": false, "accountCapabilities": { MAIL: {} } },
            },
            "primaryAccounts": { MAIL: "a1", NEWS: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert!(session.news);
        assert!(session.shared_view("a2").is_none_or(|shared| !shared.news), "shared accounts never have it");
        document["capabilities"].as_object_mut().unwrap().remove(NEWS);
        assert!(!Session::parse(&document, &base).unwrap().news, "the admin switched it off");
        document["capabilities"][NEWS] = json!({});
        document["accounts"]["a1"]["accountCapabilities"].as_object_mut().unwrap().remove(NEWS);
        assert!(!Session::parse(&document, &base).unwrap().news);
    }

    #[test]
    fn space_only_in_the_own_account_of_a_session_that_names_it() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, SPACE: {} },
            "accounts": {
                "a1": { "accountCapabilities": { MAIL: {}, SPACE: { "maxTextChars": 100000 } } },
                "a2": { "isPersonal": false, "accountCapabilities": { MAIL: {} } },
            },
            "primaryAccounts": { MAIL: "a1", SPACE: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let session = Session::parse(&document, &base).unwrap();
        assert!(session.space);
        assert!(session.shared_view("a2").is_none_or(|shared| !shared.space), "shared accounts never have it");
        document["accounts"]["a1"]["accountCapabilities"].as_object_mut().unwrap().remove(SPACE);
        assert!(!Session::parse(&document, &base).unwrap().space, "CalDAV is off for the login");
    }

    #[test]
    fn shipments_follow_the_session_and_the_own_account() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, SETTINGS: {}, SHIPMENTS: {} },
            "accounts": { "a1": { "accountCapabilities": { MAIL: {}, SHIPMENTS: {} } } },
            "primaryAccounts": { MAIL: "a1", SHIPMENTS: "a1" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        let both_on = Session::parse(&document, &base).unwrap();
        assert!(both_on.shipments && both_on.shipments_offered);
        assert!(both_on.lookup_carriers.is_empty(), "older servers name no lookup");
        document["accounts"]["a1"]["accountCapabilities"][SHIPMENTS] = json!({ "lookupCarriers": ["dhl", 5] });
        assert_eq!(Session::parse(&document, &base).unwrap().lookup_carriers, ["dhl"]);
        assert!(!both_on.shipment_recognize, "older servers can't be told");
        document["accounts"]["a1"]["accountCapabilities"][SHIPMENTS] = json!({ "fromEmail": true });
        assert!(Session::parse(&document, &base).unwrap().shipment_recognize);
        assert_eq!(both_on.shipments_by(), ShipmentsBy::Server);

        // The person switched them off: still offered, gone from the account.
        document["accounts"]["a1"]["accountCapabilities"].as_object_mut().unwrap().remove(SHIPMENTS);
        document["primaryAccounts"].as_object_mut().unwrap().remove(SHIPMENTS);
        let account_off = Session::parse(&document, &base).unwrap();
        assert!(!account_off.shipments && account_off.shipments_offered);
        assert_eq!(account_off.shipments_by(), ShipmentsBy::Off);

        // The admin switched them off: nowhere in the session, and the app looks for none either.
        document["capabilities"].as_object_mut().unwrap().remove(SHIPMENTS);
        let server_off = Session::parse(&document, &base).unwrap();
        assert!(!server_off.shipments && !server_off.shipments_offered);
        assert_eq!(server_off.shipments_by(), ShipmentsBy::Off);
        // A capability only in the account, not the session, doesn't count.
        document["accounts"]["a1"]["accountCapabilities"][SHIPMENTS] = json!({});
        assert_eq!(Session::parse(&document, &base).unwrap().shipments_by(), ShipmentsBy::Off);

        // Another JMAP server: the app finds them itself.
        document["capabilities"].as_object_mut().unwrap().remove(SETTINGS);
        assert_eq!(Session::parse(&document, &base).unwrap().shipments_by(), ShipmentsBy::App);
    }

    #[test]
    fn notices_contacts() {
        let base = Url::parse("https://mail.uwumail.test/jmap/session").unwrap();
        let mut document = json!({
            "capabilities": { CORE: {}, MAIL: {}, CONTACTS: {} },
            "primaryAccounts": { MAIL: "a1", CONTACTS: "k7" },
            "apiUrl": "/jmap/api", "downloadUrl": "/jmap/download", "uploadUrl": "/jmap/upload",
        });
        assert_eq!(Session::parse(&document, &base).unwrap().contacts_account_id.as_deref(), Some("k7"));
        document["capabilities"].as_object_mut().unwrap().remove(CONTACTS);
        assert_eq!(Session::parse(&document, &base).unwrap().contacts_account_id, None);
    }

    #[test]
    fn maps_keywords_roles_and_mailboxes() {
        let flags = flags_from_keywords(Some(&json!({ "$seen": true, "$Flagged": true, "$draft": false })));
        assert!(flags.seen && flags.flagged && !flags.draft && !flags.answered);
        assert_eq!(role_from_jmap(Some("Trash")), Some(FolderRole::Trash));
        assert_eq!(role_from_jmap(Some("important")), None);

        let folders: HashMap<String, Option<FolderRole>> = [
            ("a".to_string(), Some(FolderRole::Inbox)),
            ("b".to_string(), Some(FolderRole::Trash)),
            ("c".to_string(), None),
            ("s".to_string(), Some(FolderRole::Sent)),
        ]
        .into();
        let pick = |ids: Value| primary_mailbox(Some(&ids), &folders, |role| *role).copied();
        assert_eq!(pick(json!({ "c": true, "a": true })), Some(Some(FolderRole::Inbox)));
        assert_eq!(pick(json!({ "a": true, "b": true })), Some(Some(FolderRole::Trash)));
        assert_eq!(pick(json!({ "s": true, "c": true })), Some(None));
        assert_eq!(pick(json!({ "unknown": true })), None);
    }

    #[test]
    fn rebuilds_header_blocks() {
        let headers = [
            json!({ "name": "Subject", "value": " Hallo" }),
            json!({ "name": "From", "value": " Leni <leni@uwumail.test>" }),
        ];
        let parsed = crate::mime::parse(&header_block(&headers));
        assert_eq!(parsed.subject, "Hallo");
        assert_eq!(parsed.from.unwrap().email, "leni@uwumail.test");
        assert!(!parsed.has_body);
    }
}
