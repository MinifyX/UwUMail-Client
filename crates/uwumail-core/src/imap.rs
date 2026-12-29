//! IMAP connections, folder discovery and incremental sync.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::{LazyLock, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use async_imap::types::{Fetch, Flag, NameAttribute};
use async_imap::{Authenticator, Client, Session};
use futures::TryStreamExt;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::{Sleep, timeout};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::error::{Error, ErrorCode, Result};
use crate::mime;
use crate::model::{FolderRole, MessageFlags, Security, ServerSettings};
use crate::store::{FolderRecord, Store};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Newest messages fetched when a folder syncs for the first time.
pub const INITIAL_WINDOW: u32 = 400;
/// Messages larger than this are synced headers-only; the body loads on open.
const FULL_FETCH_LIMIT: u32 = 2 * 1024 * 1024;
const FETCH_BATCH: usize = 50;
/// Raw bytes fetched with bodies in one batch, so a batch of large mails stays small on phones.
const FETCH_BATCH_BYTES: u64 = 8 * 1024 * 1024;
/// Moves whose placeholder is older than this when the target syncs have finished on the server.
const PLACEHOLDER_GRACE_SECS: i64 = 5 * 60;
/// Uids without stored mail asked along when the flags of the stored mail are read.
const FLAG_FETCH_GAP: u32 = 100;
const HEADER_QUERY: &str = "(UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER])";
/// The start of the text, enough for a preview.
const PREVIEW_QUERY: &str = "(UID BODY.PEEK[TEXT]<0.4096>)";
/// Ranges of uids in one command: even with ten-digit uids the line stays under 8192 bytes.
const UID_SET_RANGES: usize = 300;
/// Placeholders without a server copy looked for in one sync of a folder.
const PLACEHOLDERS_PER_SYNC: u32 = 50;
/// Server search looks at this many of the newest matches per folder.
const SEARCH_LIMIT: usize = 200;

/// How long the server may stay silent while an answer (or room for more bytes) is awaited.
const SILENCE_LIMIT: Duration = Duration::from_secs(120);

/// A plain or TLS connection, so one session type covers every security mode. A read or write
/// that gets nowhere for `limit` fails, so a connection that died without a word can't keep a
/// command, and the lock around its session, waiting for good.
#[derive(Debug)]
pub struct MailStream {
    transport: Transport,
    limit: Duration,
    waiting: Option<Pin<Box<Sleep>>>,
}

enum Transport {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Plain(_) => "Plain",
            Self::Tls(_) => "Tls",
        })
    }
}

impl MailStream {
    pub fn over_tls(stream: TlsStream<TcpStream>) -> Self {
        Self::new(Transport::Tls(Box::new(stream)))
    }

    fn new(transport: Transport) -> Self {
        Self { transport, limit: SILENCE_LIMIT, waiting: None }
    }

    /// While IDLE waits for news, silence is normal: `Some` allows that much of it, `None` goes
    /// back to the limit for commands.
    pub fn allow_silence(&mut self, limit: Option<Duration>) {
        self.limit = limit.unwrap_or(SILENCE_LIMIT);
        self.waiting = None;
    }

    fn within_limit<T>(&mut self, cx: &mut Context<'_>, polled: Poll<std::io::Result<T>>) -> Poll<std::io::Result<T>> {
        if polled.is_ready() {
            self.waiting = None;
            return polled;
        }
        let limit = self.limit;
        let waiting = self.waiting.get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        std::task::ready!(waiting.as_mut().poll(cx));
        self.waiting = None;
        Poll::Ready(Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "The server stopped answering.")))
    }
}

impl AsyncRead for MailStream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let polled = match &mut this.transport {
            Transport::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Transport::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        };
        this.within_limit(cx, polled)
    }
}

impl AsyncWrite for MailStream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        let polled = match &mut this.transport {
            Transport::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Transport::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        };
        this.within_limit(cx, polled)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let polled = match &mut this.transport {
            Transport::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Transport::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        };
        this.within_limit(cx, polled)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match &mut self.get_mut().transport {
            Transport::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Transport::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

pub type ImapSession = Session<MailStream>;

/// Credentials for one login.
pub enum Login<'a> {
    Password { username: &'a str, password: &'a str },
    OAuth { username: &'a str, access_token: &'a str },
}

struct XOAuth2(String);

impl Authenticator for XOAuth2 {
    type Response = String;

    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        // A second challenge means the server rejected the token; an empty
        // answer ends the exchange so the server reports the failure.
        std::mem::take(&mut self.0)
    }
}

fn tls_connector() -> Result<TlsConnector> {
    Ok(TlsConnector::from(crate::tls::client_config()?))
}

async fn tls(stream: TcpStream, host: &str) -> Result<MailStream> {
    let name =
        ServerName::try_from(host.to_string()).map_err(|_| Error::invalid(format!("Invalid server name {host}")))?;
    let stream = timeout(CONNECT_TIMEOUT, tls_connector()?.connect(name, stream))
        .await
        .map_err(|_| Error::connection(format!("{host} didn't finish the secure handshake.")))?
        .map_err(|e| Error::connection(format!("Secure connection to {host} failed: {e}")))?;
    Ok(MailStream::over_tls(stream))
}

/// Hosts by whether their IMAP greeting said they are a UwUMail server, as far as this run has seen.
static UWUMAIL_HOSTS: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Mutex::default);

/// What a UwUMail server says when a connection opens.
const UWUMAIL_GREETING: &str = "UwUMail IMAP ready";

async fn greeting(client: &mut Client<MailStream>, host: &str) -> Result<()> {
    match timeout(CONNECT_TIMEOUT, client.read_response()).await {
        Ok(Ok(Some(response))) => {
            let uwumail = matches!(
                response.parsed(),
                async_imap::imap_proto::Response::Data { outcome, .. } if outcome.information.as_deref().is_some_and(|text| text.contains(UWUMAIL_GREETING))
            );
            UWUMAIL_HOSTS.lock().unwrap_or_else(|e| e.into_inner()).insert(host.to_ascii_lowercase(), uwumail);
            Ok(())
        }
        _ => Err(Error::connection(format!("{host} didn't greet us like an IMAP server."))),
    }
}

/// Whether the IMAP server is a UwUMail server, which fetches a mail's pictures for its readers. Known
/// from its greeting; asked with a connection of its own when no connection to it was made yet.
pub async fn is_uwumail(settings: &ServerSettings) -> bool {
    let host = settings.host.to_ascii_lowercase();
    let known = |host: &str| UWUMAIL_HOSTS.lock().unwrap_or_else(|e| e.into_inner()).get(host).copied();
    if let Some(uwumail) = known(&host) {
        return uwumail;
    }
    if connect(settings).await.is_err() {
        return false;
    }
    known(&host).unwrap_or(false)
}

pub async fn connect(settings: &ServerSettings) -> Result<Client<MailStream>> {
    let host = settings.host.as_str();
    let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect((host, settings.port)))
        .await
        .map_err(|_| Error::connection(format!("{host} didn't answer.")))?
        .map_err(|e| Error::connection(format!("Couldn't connect to {host}:{}: {e}", settings.port)))?;
    // IMAP is one small command, then the answer. With Nagle's algorithm on, a command sent in two
    // writes (APPEND and its literal, as for every saved draft) waits for the server's delayed ACK,
    // some 40 ms each time: 400 APPENDs took 33 s against GreenMail, without Nagle 3 s.
    let _ = tcp.set_nodelay(true);
    match settings.security {
        Security::Tls => {
            let mut client = Client::new(tls(tcp, host).await?);
            greeting(&mut client, host).await?;
            Ok(client)
        }
        Security::Starttls => {
            let mut client = Client::new(MailStream::new(Transport::Plain(tcp)));
            greeting(&mut client, host).await?;
            client
                .run_command_and_check_ok("STARTTLS", None)
                .await
                .map_err(|_| Error::connection(format!("{host} doesn't support STARTTLS.")))?;
            let Transport::Plain(tcp) = client.into_inner().transport else { unreachable!() };
            Ok(Client::new(tls(tcp, host).await?))
        }
        Security::None => {
            let mut client = Client::new(MailStream::new(Transport::Plain(tcp)));
            greeting(&mut client, host).await?;
            Ok(client)
        }
    }
}

/// Turns a rejected login into something a person can act on.
///
/// Microsoft 365 is the reason this exists: an administrator can switch IMAP
/// off per mailbox or for a whole tenant, and the sign-in then fails in a way
/// that looks exactly like a wrong password, which sends people hunting for a
/// problem that is not theirs to fix.
pub(crate) fn explain_rejection(message: &str, oauth: bool) -> Error {
    let text = message.to_ascii_lowercase();
    if text.contains("disabled") && (text.contains("imap") || text.contains("protocol")) {
        return Error::imap_disabled("IMAP is switched off for this mailbox.");
    }
    if oauth {
        // The sign-in itself succeeded, so a rejection here is about the mailbox,
        // never about a password the person could correct.
        return Error::auth("The mail server refused the sign-in for this mailbox.");
    }
    Error::auth("The server rejected the username or password.")
}

pub async fn login(settings: &ServerSettings, credentials: Login<'_>) -> Result<ImapSession> {
    let client = connect(settings).await?;
    let oauth = matches!(credentials, Login::OAuth { .. });
    let result = match credentials {
        Login::Password { username, password } => client.login(username, password).await,
        Login::OAuth { username, access_token } => {
            client.authenticate("XOAUTH2", XOAuth2(crate::oauth::xoauth2(username, access_token))).await
        }
    };
    result.map_err(|(error, _)| match error {
        async_imap::error::Error::No(message) | async_imap::error::Error::Bad(message) => {
            explain_rejection(&message, oauth)
        }
        other => other.into(),
    })
}

// ------------------------------------------------------------------- folders

#[derive(Debug, Clone)]
pub struct RemoteFolder {
    pub path: String,
    pub name: String,
    pub role: Option<FolderRole>,
    pub delimiter: Option<String>,
    /// False for containers that can hold folders but no messages.
    pub selectable: bool,
    /// Gmail's "All Mail" and similar virtual folders duplicate everything.
    pub skip_sync: bool,
}

impl RemoteFolder {
    /// Top level, or directly below INBOX: the only places where a folder
    /// called "Archiv" or "Spam" really is the system folder.
    fn is_near_root(&self) -> bool {
        let Some(delimiter) = self.delimiter.as_deref().filter(|d| !d.is_empty()) else { return true };
        let relative = match self.path.get(..5) {
            Some(head) if head.eq_ignore_ascii_case("INBOX") && self.path[5..].starts_with(delimiter) => {
                &self.path[5 + delimiter.len()..]
            }
            _ => self.path.as_str(),
        };
        !relative.contains(delimiter)
    }
}

fn role_from_name(path: &str, name: &str) -> Option<FolderRole> {
    if path.eq_ignore_ascii_case("INBOX") {
        return Some(FolderRole::Inbox);
    }
    let name = name.to_lowercase();
    let is = |candidates: &[&str]| candidates.contains(&name.as_str());
    if is(&["sent", "sent items", "sent messages", "sent mail", "gesendet", "gesendete objekte", "gesendete elemente"])
    {
        Some(FolderRole::Sent)
    } else if is(&["drafts", "draft", "entwürfe", "entwurf"]) {
        Some(FolderRole::Drafts)
    } else if is(&[
        "trash",
        "deleted",
        "deleted items",
        "deleted messages",
        "bin",
        "papierkorb",
        "gelöschte elemente",
        "gelöschte objekte",
    ]) {
        Some(FolderRole::Trash)
    } else if is(&["junk", "spam", "junk e-mail", "junk-e-mail", "junk email", "bulk mail"]) {
        Some(FolderRole::Junk)
    } else if is(&["archive", "archives", "archiv", "all mail"]) {
        Some(FolderRole::Archive)
    } else {
        None
    }
}

pub async fn list_folders(session: &mut ImapSession) -> Result<Vec<RemoteFolder>> {
    let names: Vec<_> = session.list(Some(""), Some("*")).await?.try_collect().await?;
    let mut folders = Vec::new();
    let mut special_roles = Vec::new();
    for name in &names {
        let attributes = name.attributes();
        let selectable = !attributes.iter().any(|a| {
            matches!(a, NameAttribute::NoSelect)
                || matches!(a, NameAttribute::Extension(ext) if ext.eq_ignore_ascii_case("\\NonExistent"))
        });
        // The IMAP library hands quoted names back with their escapes (audit C-7).
        let path = unescape_quoted(name.name());
        let delimiter = name.delimiter().map(unescape_quoted);
        let display = decode_modified_utf7(match delimiter.as_deref() {
            Some(delimiter) if !delimiter.is_empty() => path.rsplit(delimiter).next().unwrap_or(&path),
            _ => &path,
        });
        let special = if path.eq_ignore_ascii_case("INBOX") {
            Some(FolderRole::Inbox)
        } else {
            attributes.iter().find_map(|a| match a {
                NameAttribute::Sent => Some(FolderRole::Sent),
                NameAttribute::Drafts => Some(FolderRole::Drafts),
                NameAttribute::Trash => Some(FolderRole::Trash),
                NameAttribute::Junk => Some(FolderRole::Junk),
                NameAttribute::Archive => Some(FolderRole::Archive),
                _ => None,
            })
        };
        let is_all = attributes.iter().any(|a| matches!(a, NameAttribute::All | NameAttribute::Flagged));
        special_roles.push(if selectable { special } else { None });
        folders.push(RemoteFolder { name: display, path, role: None, delimiter, selectable, skip_sync: is_all });
    }

    // Special-use flags from the server win over guesses from folder names.
    let mut taken = HashSet::new();
    for (folder, special) in folders.iter_mut().zip(&special_roles) {
        if let Some(role) = special.filter(|r| taken.insert(*r)) {
            folder.role = Some(role);
        }
    }
    for folder in folders.iter_mut().filter(|f| f.role.is_none() && !f.skip_sync && f.selectable) {
        if folder.is_near_root() {
            folder.role = role_from_name(&folder.path, &folder.name).filter(|r| taken.insert(*r));
        }
    }
    for folder in folders.iter_mut().filter(|f| f.role == Some(FolderRole::Inbox)) {
        folder.name = "Inbox".into();
    }
    Ok(folders)
}

/// A folder name or delimiter as the server means it: `\\` and `\"` of a quoted string undone. Names
/// can't hold a backslash or a quote unquoted, so an escape only ever comes from quoting.
fn unescape_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (c, chars.clone().next()) {
            ('\\', Some(next @ ('\\' | '"'))) => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// Decodes IMAP's modified UTF-7 folder names (RFC 3501 5.1.3), e.g. `Entw&APw-rfe` → `Entwürfe`.
pub fn decode_modified_utf7(input: &str) -> String {
    use base64::Engine as _;
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let encoded = &after[..end];
        if encoded.is_empty() {
            out.push('&');
        } else {
            let standard = encoded.replace(',', "/");
            let decoded =
                base64::engine::general_purpose::STANDARD_NO_PAD.decode(standard.as_bytes()).unwrap_or_default();
            let units: Vec<u16> = decoded.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
            out.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------- sync

pub fn flags_of(fetch: &Fetch) -> MessageFlags {
    let mut flags = MessageFlags::default();
    for flag in fetch.flags() {
        match flag {
            Flag::Seen => flags.seen = true,
            Flag::Flagged => flags.flagged = true,
            Flag::Answered => flags.answered = true,
            Flag::Draft => flags.draft = true,
            _ => {}
        }
    }
    flags
}

/// The own keywords of a message (lower case, no `\` system flags or `$` keywords but
/// `$notforai`), e.g. labels.
pub fn keywords_of(fetch: &Fetch) -> Vec<String> {
    fetch
        .flags()
        .filter_map(|flag| match flag {
            Flag::Custom(name) => own_keyword(&name),
            _ => None,
        })
        .collect()
}

/// A custom flag as an own keyword: labels, and "Not for AI" (`$notforai`, any case), which the
/// app's own assistant must see to leave the mail alone.
fn own_keyword(name: &str) -> Option<String> {
    let kept =
        !name.starts_with('\\') && (!name.starts_with('$') || name.eq_ignore_ascii_case(crate::jmap::NOT_FOR_AI));
    kept.then(|| name.to_lowercase())
}

/// Whether a folder keeps own keywords: its PERMANENTFLAGS name `\*`, or the keyword itself.
pub fn may_keep_keyword(permanent: &[Flag<'_>], keyword: &str) -> bool {
    permanent.iter().any(|flag| match flag {
        Flag::MayCreate => true,
        Flag::Custom(name) => name.eq_ignore_ascii_case(keyword),
        _ => false,
    })
}

/// Sets (`on`) or takes off an own keyword. Refused with `not_supported` where the folder doesn't
/// keep own keywords, before anything is changed.
pub async fn store_keyword(
    session: &mut ImapSession,
    folder_path: &str,
    uids: &[u32],
    keyword: &str,
    on: bool,
) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    // It goes into the command as it is, so only an atom of the kind labels are made of passes, never
    // anything that could end the flag list or the command.
    if !crate::assist::validate::is_own_keyword(keyword) {
        return Err(Error::invalid(format!("\"{keyword}\" can't be a label.")));
    }
    let mailbox = session.select(folder_path).await?;
    if on && !may_keep_keyword(&mailbox.permanent_flags, keyword) {
        return Err(Error::not_supported("This mail server doesn't keep labels (own keywords) on mail."));
    }
    let operation = format!("{}FLAGS.SILENT ({keyword})", if on { "+" } else { "-" });
    uid_store(session, uids, &operation).await
}

/// Uids with their sizes split into fetch batches of at most `FETCH_BATCH` mails and
/// `FETCH_BATCH_BYTES` (a single larger mail gets its own batch).
fn fetch_batches(mails: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut batches: Vec<Vec<u32>> = Vec::new();
    let mut bytes = 0;
    for &(uid, size) in mails {
        match batches.last_mut() {
            Some(batch) if batch.len() < FETCH_BATCH && bytes + u64::from(size) <= FETCH_BATCH_BYTES => {
                batch.push(uid);
                bytes += u64::from(size);
            }
            _ => {
                batches.push(vec![uid]);
                bytes = u64::from(size);
            }
        }
    }
    batches
}

/// Uids as sets for one command each: runs of them as ranges, and no set longer than servers
/// accept in one line. A `gap` over 0 joins runs at most that far apart (uids in between are asked for too).
fn uid_sets(uids: &[u32], gap: u32) -> Vec<String> {
    let mut uids = uids.to_vec();
    uids.sort_unstable();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for uid in uids {
        match ranges.last_mut() {
            Some((_, end)) if uid - *end <= gap + 1 => *end = uid,
            _ => ranges.push((uid, uid)),
        }
    }
    ranges
        .chunks(UID_SET_RANGES)
        .map(|ranges| {
            let part = |&(start, end): &(u32, u32)| {
                if start == end { start.to_string() } else { format!("{start}:{end}") }
            };
            ranges.iter().map(part).collect::<Vec<_>>().join(",")
        })
        .collect()
}

async fn uid_store(session: &mut ImapSession, uids: &[u32], operation: &str) -> Result<()> {
    for set in uid_sets(uids, 0) {
        let _: Vec<Fetch> = session.uid_store(set, operation).await?.try_collect().await?;
    }
    Ok(())
}

async fn uid_fetch(session: &mut ImapSession, uids: &[u32], gap: u32, query: &str) -> Result<Vec<Fetch>> {
    let mut fetched = Vec::new();
    for set in uid_sets(uids, gap) {
        fetched.extend(session.uid_fetch(set, query).await?.try_collect::<Vec<Fetch>>().await?);
    }
    Ok(fetched)
}

#[derive(Debug, Default)]
pub struct FolderSync {
    pub new_message_ids: Vec<String>,
    pub changed: bool,
    /// False on the very first sync of a folder, so an initial import doesn't ring.
    pub had_messages: bool,
}

/// Accounts whose server sent a partial fetch we couldn't read (GreenMail
/// leaves out a space there). They get no previews for header-only mail.
static NO_PREVIEWS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Stores messages by their headers, then adds a preview from the start of
/// their text where the server allows. The full body loads when one is
/// opened. Adds (uid, local id) of the messages that were new to `added`, also when it fails later.
async fn store_headers(
    session: &mut ImapSession,
    store: &Store,
    folder: &FolderRecord,
    uids: &[u32],
    added: &mut Vec<(u32, String)>,
) -> Result<()> {
    let mut headers = HashMap::new();
    for chunk in uids.chunks(FETCH_BATCH) {
        let fetches = uid_fetch(session, chunk, 0, HEADER_QUERY).await?;
        for fetch in fetches {
            let (Some(uid), Some(header)) = (fetch.uid, fetch.header()) else { continue };
            let size = u64::from(fetch.size.unwrap_or(0));
            let date = fetch.internal_date().map(|d| d.timestamp());
            let parsed = mime::parse(header);
            if let Some(id) =
                store.insert_message(&folder.account_id, &folder.id, uid, flags_of(&fetch), size, date, &parsed)?
            {
                headers.insert(uid, header.to_vec());
                added.push((uid, id));
            }
        }
    }

    if added.is_empty() || NO_PREVIEWS.lock().unwrap().contains(&folder.account_id) {
        return Ok(());
    }
    let ids: HashMap<u32, &String> = added.iter().map(|(uid, id)| (*uid, id)).collect();
    let new_uids: Vec<u32> = added.iter().map(|(uid, _)| *uid).collect();
    for chunk in new_uids.chunks(FETCH_BATCH) {
        let fetches = match uid_fetch(session, chunk, 0, PREVIEW_QUERY).await {
            Ok(fetches) => fetches,
            Err(error) => {
                // The connection may be broken now; the next sync reconnects and skips previews.
                NO_PREVIEWS.lock().unwrap().insert(folder.account_id.clone());
                return Err(error);
            }
        };
        for fetch in fetches {
            let (Some(uid), Some(text)) = (fetch.uid, fetch.text()) else { continue };
            let (Some(header), Some(id)) = (headers.get(&uid), ids.get(&uid)) else { continue };
            let snippet = mime::parse(&[header.as_slice(), text].concat()).snippet;
            store.set_snippet(id, &snippet)?;
        }
    }
    Ok(())
}

/// Brings one folder of the local store up to date. Messages received before
/// `full_after` (Unix seconds) are stored as previews, like large ones. `result` also says what
/// got stored when the sync fails on the way.
pub async fn sync_folder(
    session: &mut ImapSession,
    store: &Store,
    folder: &FolderRecord,
    full_after: Option<i64>,
    result: &mut FolderSync,
) -> Result<()> {
    let started = mime::now();
    let mailbox = session.select(&folder.path).await?;
    let validity = mailbox.uid_validity.unwrap_or(0);
    let mut synced_uid = folder.synced_uid;

    if folder.uid_validity.is_some_and(|known| known != validity) {
        store.clear_folder(&folder.id)?;
        synced_uid = None;
        result.changed = true;
    }
    store.set_uid_validity(&folder.id, validity)?;
    result.had_messages = synced_uid.is_some();
    // Read before asking the server: what is moved away from here meanwhile isn't new.
    let before = store.stored_flags(&folder.id)?;
    let before_uids: HashSet<u32> = before.iter().map(|stored| stored.uid).collect();
    let mut newest = synced_uid.unwrap_or(0);

    if mailbox.exists > 0 {
        // Step 1: which new messages exist and how big are they?
        let query = "(UID FLAGS RFC822.SIZE INTERNALDATE)";
        let listing: Vec<Fetch> = if let Some(synced) = synced_uid {
            session.uid_fetch(format!("{}:*", synced.saturating_add(1)), query).await?.try_collect().await?
        } else {
            let start = mailbox.exists.saturating_sub(INITIAL_WINDOW - 1).max(1);
            session.fetch(format!("{start}:*"), query).await?.try_collect().await?
        };
        let mut small = Vec::new();
        let mut large = Vec::new();
        for fetch in &listing {
            let Some(uid) = fetch.uid.filter(|uid| synced_uid.is_none_or(|synced| *uid > synced)) else { continue };
            newest = newest.max(uid);
            if before_uids.contains(&uid) {
                continue;
            }
            let old = full_after.zip(fetch.internal_date()).is_some_and(|(cutoff, date)| date.timestamp() < cutoff);
            let size = fetch.size.unwrap_or(0);
            if size <= FULL_FETCH_LIMIT && !old { small.push((uid, size)) } else { large.push(uid) }
        }

        // Step 2: download, newest first so the inbox fills from the top.
        small.sort_unstable_by(|a, b| b.cmp(a));
        large.sort_unstable_by(|a, b| b.cmp(a));
        for chunk in fetch_batches(&small) {
            let query = "(UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[])";
            let fetches = uid_fetch(session, &chunk, 0, query).await?;
            for fetch in fetches {
                let (Some(uid), Some(raw)) = (fetch.uid, fetch.body()) else { continue };
                let inserted = store.insert_message(
                    &folder.account_id,
                    &folder.id,
                    uid,
                    flags_of(&fetch),
                    u64::from(fetch.size.unwrap_or(0)),
                    fetch.internal_date().map(|d| d.timestamp()),
                    &mime::parse(raw),
                )?;
                if let Some(id) = inserted {
                    let keywords = keywords_of(&fetch);
                    if !keywords.is_empty() {
                        store.set_keywords(&id, &keywords)?;
                    }
                    result.new_message_ids.push(id);
                    result.changed = true;
                }
            }
        }
        let mut added = Vec::new();
        let stored = store_headers(session, store, folder, &large, &mut added).await;
        result.changed |= !added.is_empty();
        result.new_message_ids.extend(added.into_iter().map(|(_, id)| id));
        stored?;
    }
    store.set_synced_uid(&folder.id, newest)?;

    // Moved here long enough ago and still not matched to a server copy (no Message-ID): drop it.
    if store.delete_stale_placeholders(&folder.id, started - PLACEHOLDER_GRACE_SECS)? > 0 {
        result.changed = true;
    }
    result.changed |= settle_placeholders(session, store, folder, started - PLACEHOLDER_GRACE_SECS).await?;

    // Step 3: flag changes and deletions of what we already had. Old search hits lie far below the
    // rest, so only the stretches with stored mail are asked for.
    if !before.is_empty() {
        let fetched: Vec<Fetch> = if mailbox.exists == 0 {
            Vec::new()
        } else {
            let uids: Vec<u32> = before.iter().map(|stored| stored.uid).collect();
            uid_fetch(session, &uids, FLAG_FETCH_GAP, "(UID FLAGS)").await?
        };
        let current: HashMap<u32, MessageFlags> =
            fetched.iter().filter_map(|fetch| fetch.uid.map(|uid| (uid, flags_of(fetch)))).collect();
        // Own keywords (labels) set here or by other apps. Exchange keeps none over IMAP
        // (MS-STANXIMAP 2.2.4): there they come from Outlook categories (`crate::categories`).
        let exchange = store.account(&folder.account_id).is_ok_and(|a| a.auth == crate::model::AuthKind::Microsoft);
        let known_keywords = if exchange { HashMap::new() } else { store.keywords_by_uid(&folder.id)? };
        for fetch in &fetched {
            let Some(uid) = fetch.uid else { continue };
            let mut keywords = keywords_of(fetch);
            keywords.sort();
            keywords.dedup();
            if known_keywords.get(&uid).is_some_and(|known| *known != keywords.join(" ")) {
                result.changed |= store.set_keywords_by_uid(&folder.id, uid, &keywords)?;
            }
        }
        let mut gone = Vec::new();
        for stored in before {
            match current.get(&stored.uid) {
                Some(flags) if *flags != stored.flags => {
                    result.changed |= store.update_flags(&folder.id, stored.uid, *flags)?;
                }
                Some(_) => {}
                None => gone.push(stored.uid),
            }
        }
        if store.delete_uids(&folder.id, &gone)? > 0 {
            result.changed = true;
        }
    }

    Ok(())
}

/// Moves whose server copy never took over their placeholder: the copy is stored already, gets the
/// placeholder's row, or the server has none and the row goes.
async fn settle_placeholders(
    session: &mut ImapSession,
    store: &Store,
    folder: &FolderRecord,
    before: i64,
) -> Result<bool> {
    let waiting = store.waiting_placeholders(&folder.id, before, PLACEHOLDERS_PER_SYNC)?;
    for (id, message_id) in &waiting {
        let uids = match search_message_id(session, message_id).await {
            Ok(uids) => uids,
            Err(error) if error.code == ErrorCode::ConnectionFailed => return Err(error),
            Err(error) => {
                tracing::debug!("Couldn't look for moved mail in {}: {error}", folder.path);
                return Ok(false);
            }
        };
        let stored = store.ids_by_uid(&folder.id, &uids)?;
        match uids.iter().find(|uid| !stored.contains_key(uid)) {
            Some(uid) => store.set_uid(id, *uid)?,
            None => store.delete_messages(std::slice::from_ref(id))?,
        }
    }
    Ok(!waiting.is_empty())
}

/// A folder name for a command that takes it as written (a `LIST` pattern), as a quoted string.
/// Refused with a line break or NUL in it, which no quoting can carry.
fn quoted_mailbox(name: &str) -> Result<String> {
    if name.contains(['\r', '\n', '\0']) {
        return Err(Error::invalid("This folder name can't be sent to the mail server."));
    }
    Ok(format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// An IMAP quoted string. Line breaks can't be quoted and would end the command, so they become spaces.
fn quoted(text: &str) -> String {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Asks the server for messages in a folder that match `search` (text anywhere, operators),
/// including mail UwUMail never downloaded; those are stored as previews.
/// Returns the local ids of the matches, newest first.
pub async fn search_folder(
    session: &mut ImapSession,
    store: &Store,
    folder: &FolderRecord,
    search: &crate::search_query::SearchQuery,
) -> Result<Vec<String>> {
    session.select(&folder.path).await?;
    let criteria = search.imap_criteria(quoted);
    let found = match session.uid_search(format!("CHARSET UTF-8 {criteria}")).await {
        Ok(found) => found,
        // Servers that only search in US-ASCII refuse the charset.
        Err(async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_)) => {
            session.uid_search(&criteria).await?
        }
        Err(error) => return Err(error.into()),
    };
    let mut uids: Vec<u32> = found.into_iter().collect();
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(SEARCH_LIMIT);

    let mut known = store.ids_by_uid(&folder.id, &uids)?;
    let missing: Vec<u32> = uids.iter().copied().filter(|uid| !known.contains_key(uid)).collect();
    let mut added = Vec::new();
    store_headers(session, store, folder, &missing, &mut added).await?;
    known.extend(added);
    Ok(uids.into_iter().filter_map(|uid| known.remove(&uid)).collect())
}

/// Downloads the full message for something synced headers-only.
pub async fn fetch_body(session: &mut ImapSession, folder_path: &str, uid: u32) -> Result<Vec<u8>> {
    session.select(folder_path).await?;
    let fetches: Vec<Fetch> = session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])").await?.try_collect().await?;
    fetches
        .iter()
        .find_map(|f| f.body().map(<[u8]>::to_vec))
        .ok_or_else(|| Error::not_found("The server no longer has this message."))
}

pub async fn store_flags(session: &mut ImapSession, folder_path: &str, uids: &[u32], operation: &str) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    session.select(folder_path).await?;
    uid_store(session, uids, operation).await
}

pub async fn move_messages(session: &mut ImapSession, from: &str, uids: &[u32], to: &str) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    let capabilities = session.capabilities().await?;
    session.select(from).await?;
    if capabilities.has_str("MOVE") {
        for set in uid_sets(uids, 0) {
            session.uid_mv(set, to).await?;
        }
    } else {
        for set in uid_sets(uids, 0) {
            session.uid_copy(set, to).await?;
        }
        uid_store(session, uids, "+FLAGS.SILENT (\\Deleted)").await?;
        expunge_uids(session, capabilities.has_str("UIDPLUS"), uids).await?;
    }
    Ok(())
}

/// Expunges just these uids, which are marked \Deleted. A plain EXPUNGE (no UIDPLUS) would also
/// remove mail other clients only marked deleted, so their mark is lifted around it.
async fn expunge_uids(session: &mut ImapSession, uidplus: bool, uids: &[u32]) -> Result<()> {
    if uidplus {
        for set in uid_sets(uids, 0) {
            let _: Vec<u32> = session.uid_expunge(set).await?.try_collect().await?;
        }
        return Ok(());
    }
    let ours: HashSet<u32> = uids.iter().copied().collect();
    let others: Vec<u32> = session.uid_search("DELETED").await?.into_iter().filter(|uid| !ours.contains(uid)).collect();
    uid_store(session, &others, "-FLAGS.SILENT (\\Deleted)").await?;
    let _: Vec<u32> = session.expunge().await?.try_collect().await?;
    uid_store(session, &others, "+FLAGS.SILENT (\\Deleted)").await
}

pub async fn delete_permanently(session: &mut ImapSession, folder_path: &str, uids: &[u32]) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    let capabilities = session.capabilities().await?;
    session.select(folder_path).await?;
    uid_store(session, uids, "+FLAGS.SILENT (\\Deleted)").await?;
    expunge_uids(session, capabilities.has_str("UIDPLUS"), uids).await
}

/// A refusal from the server about a folder, in words that fit the folder dialogs.
fn folder_refusal(error: async_imap::error::Error) -> Error {
    match error {
        async_imap::error::Error::No(message) | async_imap::error::Error::Bad(message) => {
            if message.to_ascii_lowercase().contains("exist") {
                Error::invalid(format!("The mail server refused: {message}. Maybe that folder already exists?"))
            } else {
                Error::invalid(format!("The mail server refused: {message}"))
            }
        }
        other => other.into(),
    }
}

/// Some servers refuse to rename or delete the selected folder. EXAMINE (read-only) moves
/// away without CLOSE, which would also expunge whatever carries `\Deleted` there.
async fn leave_selected(session: &mut ImapSession) {
    if let Err(error) = session.examine("INBOX").await {
        tracing::debug!("Couldn't step out of the selected folder: {error}");
    }
}

/// Creates a folder (path already encoded) and subscribes to it, so other apps show it too.
pub async fn create_folder(session: &mut ImapSession, path: &str) -> Result<()> {
    session.create(path).await.map_err(folder_refusal)?;
    if let Err(error) = session.subscribe(path).await {
        tracing::debug!("Couldn't subscribe to {path}: {error}");
    }
    Ok(())
}

/// Renames a folder; the server moves the folders inside it along.
pub async fn rename_folder(session: &mut ImapSession, from: &str, to: &str) -> Result<()> {
    leave_selected(session).await;
    session.rename(from, to).await.map_err(folder_refusal)?;
    let _ = session.unsubscribe(from).await;
    if let Err(error) = session.subscribe(to).await {
        tracing::debug!("Couldn't subscribe to {to}: {error}");
    }
    Ok(())
}

/// Deletes an empty folder.
pub async fn delete_folder(session: &mut ImapSession, path: &str) -> Result<()> {
    leave_selected(session).await;
    session.delete(path).await.map_err(folder_refusal)?;
    let _ = session.unsubscribe(path).await;
    Ok(())
}

/// Whether the server lists folders inside `path`.
pub async fn has_children(session: &mut ImapSession, path: &str, delimiter: &str) -> Result<bool> {
    if delimiter.is_empty() {
        return Ok(false);
    }
    // The library writes the pattern as given (audit C-8); `%` stays a wildcard inside the quotes.
    let pattern = quoted_mailbox(&format!("{path}{delimiter}%"))?;
    let names: Vec<_> = session.list(Some(""), Some(&pattern)).await?.try_collect().await?;
    Ok(!names.is_empty())
}

/// How many messages a folder holds.
pub async fn count(session: &mut ImapSession, path: &str) -> Result<u32> {
    Ok(session.examine(path).await?.exists)
}

/// Moves every message of a folder into another one. Returns how many there were.
pub async fn move_all(session: &mut ImapSession, from: &str, to: &str) -> Result<u32> {
    let capabilities = session.capabilities().await?;
    let mailbox = session.select(from).await?;
    if mailbox.exists == 0 {
        return Ok(0);
    }
    // Mail that arrives meanwhile stays: without MOVE it would be deleted without a copy.
    let all = mailbox.uid_next.map_or_else(|| "1:*".to_string(), |next| format!("1:{}", next.saturating_sub(1).max(1)));
    if capabilities.has_str("MOVE") {
        session.uid_mv(&all, to).await?;
    } else {
        session.uid_copy(&all, to).await?;
        let _: Vec<Fetch> = session.uid_store(&all, "+FLAGS.SILENT (\\Deleted)").await?.try_collect().await?;
        let _: Vec<u32> = session.expunge().await?.try_collect().await?;
    }
    Ok(mailbox.exists)
}

/// Deletes every message in a folder for good. Returns how many there were.
pub async fn expunge_all(session: &mut ImapSession, path: &str) -> Result<u32> {
    let capabilities = session.capabilities().await?;
    let mailbox = session.select(path).await?;
    if mailbox.exists == 0 {
        return Ok(0);
    }
    let _: Vec<Fetch> = session.uid_store("1:*", "+FLAGS.SILENT (\\Deleted)").await?.try_collect().await?;
    if capabilities.has_str("UIDPLUS") {
        let _: Vec<u32> = session.uid_expunge("1:*").await?.try_collect().await?;
    } else {
        let _: Vec<u32> = session.expunge().await?.try_collect().await?;
    }
    Ok(mailbox.exists)
}

/// Stores a message in a folder; `flags` like `(\Seen)`.
pub async fn append(session: &mut ImapSession, folder_path: &str, raw: &[u8], flags: Option<&str>) -> Result<()> {
    session.append(folder_path, flags, None, raw).await?;
    Ok(())
}

/// Uids in a folder whose Message-ID is `message_id` (given without angle brackets), oldest first.
pub async fn uids_with_message_id(session: &mut ImapSession, folder_path: &str, message_id: &str) -> Result<Vec<u32>> {
    session.select(folder_path).await?;
    search_message_id(session, message_id).await
}

/// The same in the selected folder.
async fn search_message_id(session: &mut ImapSession, message_id: &str) -> Result<Vec<u32>> {
    let found = session.uid_search(format!("HEADER Message-ID {}", quoted(&format!("<{message_id}>")))).await?;
    let mut uids: Vec<u32> = found.into_iter().collect();
    uids.sort_unstable();
    Ok(uids)
}

#[cfg(test)]
mod tests {

    #[test]
    fn labels_and_not_for_ai_are_own_keywords() {
        use super::own_keyword;
        assert_eq!(own_keyword("Rechnungen").as_deref(), Some("rechnungen"));
        assert_eq!(own_keyword("$NotForAI").as_deref(), Some("$notforai"));
        assert_eq!(own_keyword("$notforai").as_deref(), Some("$notforai"));
        assert_eq!(own_keyword("$Junk"), None);
        assert_eq!(own_keyword("\\Seen"), None);
    }

    /// An IMAP server that only greets.
    async fn greeter(greeting: &'static str) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                tokio::io::AsyncWriteExt::write_all(&mut socket, greeting.as_bytes()).await.unwrap();
            }
        });
        port
    }

    #[tokio::test]
    async fn a_uwumail_server_is_known_by_its_greeting() {
        use crate::model::{Security, ServerSettings};
        let uwumail = greeter("* OK [CAPABILITY IMAP4rev1 ID IDLE] UwUMail IMAP ready\r\n").await;
        let other = greeter("* OK [CAPABILITY IMAP4rev1] Dovecot ready.\r\n").await;
        // Hosts are told apart by name, so each server gets its own.
        let server = |host: &str, port| ServerSettings { host: host.into(), port, security: Security::None };
        assert!(super::is_uwumail(&server("127.0.0.1", uwumail)).await);
        assert!(!super::is_uwumail(&server("localhost", other)).await);
        assert!(!super::is_uwumail(&server("unreachable.invalid", 1)).await, "nothing answered");
    }

    #[test]
    fn tells_a_switched_off_mailbox_from_a_wrong_password() {
        // What Exchange Online answers when an admin disabled IMAP for the mailbox.
        assert_eq!(
            explain_rejection("IMAP4 protocol is disabled for this mailbox.", true).code,
            crate::error::ErrorCode::ImapDisabled
        );
        assert_eq!(
            explain_rejection("Your account has been disabled for the IMAP protocol", false).code,
            crate::error::ErrorCode::ImapDisabled
        );
        // A plain rejection stays an auth failure, but the wording follows the login kind.
        let oauth = explain_rejection("AUTHENTICATE failed.", true);
        assert_eq!(oauth.code, crate::error::ErrorCode::AuthFailed);
        assert!(!oauth.message.contains("password"), "an OAuth sign-in has no password to blame");
        assert!(explain_rejection("LOGIN failed.", false).message.contains("password"));
    }
    use super::*;

    #[test]
    fn body_fetches_are_batched_by_size() {
        let mb = 1024 * 1024;
        let big: Vec<(u32, u32)> = (1..=10).map(|uid| (uid, 2 * mb)).collect();
        assert_eq!(fetch_batches(&big), vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8], vec![9, 10]]);
        let tiny: Vec<(u32, u32)> = (1..=120).map(|uid| (uid, 100)).collect();
        assert_eq!(fetch_batches(&tiny).iter().map(Vec::len).collect::<Vec<_>>(), [50, 50, 20]);
        assert_eq!(fetch_batches(&[(1, 20 * mb), (2, 1)]), vec![vec![1], vec![2]]);
    }

    #[test]
    fn uid_sets_are_short_and_complete() {
        assert_eq!(uid_sets(&[5, 3, 4, 9, 1], 0), ["1,3:5,9"]);
        assert_eq!(uid_sets(&[1, 3, 200], 100), ["1:3,200"]);
        assert!(uid_sets(&[], 0).is_empty());
        let scattered: Vec<u32> = (0..1000).map(|n| 4_000_000_000 + n * 2).collect();
        let sets = uid_sets(&scattered, 0);
        assert!(sets.iter().all(|set| set.len() < 8000));
        assert_eq!(sets.iter().map(|set| set.split(',').count()).sum::<usize>(), 1000);
    }

    /// An inbox with mails 1 to 12, each said to be 2 MB, so four come per batch. Connections end
    /// before the batch at `cuts` (one per connection) is answered.
    async fn inbox_server(cuts: Vec<usize>) -> ServerSettings {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for cut in cuts {
                let (read, mut write) = listener.accept().await.unwrap().0.into_split();
                write.write_all(b"* OK IMAP ready\r\n").await.unwrap();
                let mut lines = BufReader::new(read).lines();
                let mut batches = 0;
                while let Ok(Some(line)) = lines.next_line().await {
                    let tag = line.split(' ').next().unwrap();
                    let mut answer = String::new();
                    if line.contains("SELECT") {
                        answer.push_str("* 12 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT 13] ok\r\n");
                    } else if line.contains("BODY.PEEK[]") {
                        batches += 1;
                        if batches == cut {
                            break;
                        }
                        let (from, to) = line.split(' ').nth(3).unwrap().split_once(':').unwrap();
                        for uid in from.parse::<u32>().unwrap()..=to.parse().unwrap() {
                            let raw = format!("Message-ID: <{uid}@example.com>\r\nSubject: {uid}\r\n\r\nHi\r\n");
                            answer.push_str(&format!(
                                "* {uid} FETCH (UID {uid} FLAGS () RFC822.SIZE 2097152 BODY[] {{{}}}\r\n{raw})\r\n",
                                raw.len()
                            ));
                        }
                    } else if line.contains("FETCH") {
                        for uid in 1..=12 {
                            answer.push_str(&format!("* {uid} FETCH (UID {uid} FLAGS () RFC822.SIZE 2097152)\r\n"));
                        }
                    }
                    write.write_all(format!("{answer}{tag} OK done\r\n").as_bytes()).await.unwrap();
                }
            }
        });
        ServerSettings { host: "localhost".into(), port, security: Security::None }
    }

    #[tokio::test]
    async fn an_interrupted_first_sync_goes_on_where_it_stopped() {
        let settings = inbox_server(vec![2, 9]).await;
        let (store, _, folder, _) = crate::store::tests::store_with_account();
        for (cut_off, stored) in [(true, 4), (false, 8)] {
            let mut session =
                login(&settings, Login::Password { username: "mini", password: "dummy-password" }).await.unwrap();
            let folder = store.folder(&folder).unwrap();
            let mut result = FolderSync::default();
            let synced = sync_folder(&mut session, &store, &folder, None, &mut result).await;
            assert_eq!(synced.is_err(), cut_off, "{synced:?}");
            assert_eq!(result.new_message_ids.len(), stored);
            assert!(!result.had_messages, "the first sync isn't over until it went through");
        }
        assert_eq!(store.stored_flags(&folder).unwrap().len(), 12);
        assert_eq!(store.folder(&folder).unwrap().synced_uid, Some(12));
    }

    #[tokio::test]
    async fn a_server_that_falls_silent_fails_the_command() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (read, mut write) = listener.accept().await.unwrap().0.into_split();
            write.write_all(b"* OK IMAP ready\r\n").await.unwrap();
            let mut lines = BufReader::new(read).lines();
            let login = lines.next_line().await.unwrap().unwrap();
            let tag = login.split(' ').next().unwrap();
            write.write_all(format!("{tag} OK done\r\n").as_bytes()).await.unwrap();
            while let Ok(Some(_)) = lines.next_line().await {}
        });
        let settings = ServerSettings { host: "localhost".into(), port, security: Security::None };
        let mut session =
            login(&settings, Login::Password { username: "mini", password: "dummy-password" }).await.unwrap();
        session.as_mut().allow_silence(Some(Duration::from_millis(50)));
        let refused = Error::from(session.noop().await.unwrap_err());
        assert_eq!(refused.code, crate::error::ErrorCode::ConnectionFailed);
    }

    #[test]
    fn search_text_stays_one_command() {
        assert_eq!(quoted("Rechnung \"März\""), "\"Rechnung \\\"März\\\"\"");
        assert_eq!(quoted("a\r\nb2 LOGOUT"), "\"a  b2 LOGOUT\"");
    }

    #[test]
    fn quoted_folder_names_come_back_as_they_are_called() {
        assert_eq!(unescape_quoted(r#"a\"b"#), r#"a"b"#);
        assert_eq!(unescape_quoted(r"a\\b"), r"a\b");
        assert_eq!(unescape_quoted(r#"a\\\"b"#), r#"a\"b"#);
        assert_eq!(unescape_quoted(r"trailing\"), r"trailing\");
        assert_eq!(unescape_quoted("INBOX.Sent"), "INBOX.Sent");
    }

    #[test]
    fn list_patterns_stay_one_argument() {
        assert_eq!(quoted_mailbox("Mein Ordner/%").unwrap(), "\"Mein Ordner/%\"");
        assert_eq!(quoted_mailbox(r#"a"b\c.%"#).unwrap(), r#""a\"b\\c.%""#);
        assert!(quoted_mailbox("a\r\nb2 LOGOUT").is_err());
        assert!(quoted_mailbox("a\0b").is_err());
    }

    /// An IMAP server that takes any login and answers every other command with OK, keeping the
    /// lines it got.
    async fn yes_server() -> (u16, std::sync::Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let lines = std::sync::Arc::new(Mutex::new(Vec::new()));
        let seen = lines.clone();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read, mut write) = socket.into_split();
            write.write_all(b"* OK IMAP ready\r\n").await.unwrap();
            let mut read = BufReader::new(read);
            let mut line = String::new();
            while read.read_line(&mut line).await.is_ok_and(|n| n > 0) {
                seen.lock().unwrap().push(line.clone());
                let tag = line.split(' ').next().unwrap_or("*").to_string();
                let _ = write.write_all(format!("{tag} OK done\r\n").as_bytes()).await;
                line.clear();
            }
        });
        (port, lines)
    }

    #[tokio::test]
    async fn keywords_that_could_leave_the_flag_list_never_reach_the_server() {
        let (port, lines) = yes_server().await;
        let settings = ServerSettings { host: "localhost".into(), port, security: Security::None };
        let mut session =
            login(&settings, Login::Password { username: "mini", password: "dummy-password" }).await.unwrap();
        let long = "k".repeat(65);
        for bad in ["a b", "x)\r\nA9 DELETE INBOX", "(x", "a\"b", "a\\b", "$junk", "\\Seen", "a]", "", &long] {
            let refused = store_keyword(&mut session, "INBOX", &[1], bad, true).await.unwrap_err();
            assert_eq!(refused.code, crate::error::ErrorCode::InvalidInput, "{bad:?}");
        }
        let sent = lines.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "only the login went out: {sent:?}");
        assert!(sent[0].contains("LOGIN"));
    }

    #[test]
    fn decodes_modified_utf7_folder_names() {
        assert_eq!(decode_modified_utf7("Entw&APw-rfe"), "Entwürfe");
        assert_eq!(decode_modified_utf7("Gel&APY-schte Elemente"), "Gelöschte Elemente");
        assert_eq!(decode_modified_utf7("Tom &- Jerry"), "Tom & Jerry");
        assert_eq!(decode_modified_utf7("INBOX"), "INBOX");
    }

    #[test]
    fn recognizes_common_folder_names() {
        assert_eq!(role_from_name("INBOX", "INBOX"), Some(FolderRole::Inbox));
        assert_eq!(role_from_name("Gesendete Elemente", "Gesendete Elemente"), Some(FolderRole::Sent));
        assert_eq!(role_from_name("INBOX.Spam", "Spam"), Some(FolderRole::Junk));
        assert_eq!(role_from_name("Rechnungen", "Rechnungen"), None);
    }
}
