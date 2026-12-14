//! The mail page's data and actions, all of it from `uwumail-core`'s store: the sidebar (all
//! inboxes, every mailbox's folders, the labels), the list of a view page by page, and what the
//! reader does to mail (read, flag, archive, delete, move, label, snooze, spam) with a way back.
//!
//! This is the local side, as the Tauri app's demo backend is: it changes the store only. A mailbox
//! on a server goes through `uwumail_core::engine::Engine`, whose actions take the same ids; the
//! native client gets that in the phase that brings sign-in.
//!
//! Nothing here knows Slint, so it is tested on its own.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local, NaiveDate};
use uwumail_core::attachments::{AttachmentCache, AttachmentFile, parse_id};
use uwumail_core::model::{
    FlagChange, FolderRole, LabelRef, ListFilter, MailboxView, MarkReadScope, ThreadDetail, ThreadQuery, ThreadSummary,
    UnifiedRole,
};
use uwumail_core::store::{FolderInfo, MAX_PAGE, MessageLocation, Store};
use uwumail_core::{Engine, Error, Result};

/// The folder snoozed mail waits in, as the engine names it (`engine::SNOOZED_FOLDER`).
pub const SNOOZED_FOLDER: &str = "Snoozed";

/// What a sidebar row shows as its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Inbox,
    Unread,
    Flagged,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    Folder,
    Snoozed,
    Label,
    Group,
}

impl Icon {
    /// The value of `SidebarRow.icon` in app.slint.
    pub fn index(self) -> i32 {
        self as i32
    }

    fn of(role: Option<FolderRole>, name: &str) -> Icon {
        match role {
            Some(FolderRole::Inbox) => Icon::Inbox,
            Some(FolderRole::Drafts) => Icon::Drafts,
            Some(FolderRole::Sent) => Icon::Sent,
            Some(FolderRole::Archive) => Icon::Archive,
            Some(FolderRole::Junk) => Icon::Junk,
            Some(FolderRole::Trash) => Icon::Trash,
            None if name.eq_ignore_ascii_case(SNOOZED_FOLDER) => Icon::Snoozed,
            None => Icon::Folder,
        }
    }
}

/// One row of the sidebar: a heading, or a place to open.
#[derive(Debug, Clone)]
pub struct Entry {
    pub label: String,
    pub unread: u32,
    pub icon: Icon,
    /// How deep a folder is nested.
    pub depth: u32,
    /// The dot of an account heading or a label, `0xrrggbb`.
    pub color: Option<u32>,
    /// What it opens; `None` for a heading.
    pub view: Option<MailboxView>,
    pub role: Option<FolderRole>,
}

impl Entry {
    fn heading(label: &str, color: Option<u32>) -> Entry {
        Entry { label: label.into(), unread: 0, icon: Icon::Folder, depth: 0, color, view: None, role: None }
    }
}

/// The order folders of one mailbox come in: by role, then the rest by path.
fn role_rank(role: Option<FolderRole>) -> u8 {
    match role {
        Some(FolderRole::Inbox) => 0,
        Some(FolderRole::Drafts) => 1,
        Some(FolderRole::Sent) => 2,
        Some(FolderRole::Archive) => 3,
        Some(FolderRole::Junk) => 4,
        Some(FolderRole::Trash) => 5,
        None => 6,
    }
}

/// A folder with a role goes by the role's name, as in the Tauri app (`folder.*` in its locales):
/// servers name them in their own language ("Deleted Items").
fn role_name(role: Option<FolderRole>) -> Option<&'static str> {
    Some(match role? {
        FolderRole::Inbox => "Posteingang",
        FolderRole::Drafts => "Entwürfe",
        FolderRole::Sent => "Gesendet",
        FolderRole::Archive => "Archiv",
        FolderRole::Junk => "Spam",
        FolderRole::Trash => "Papierkorb",
    })
}

/// `#rrggbb` as a number, for a label's colour.
pub(crate) fn hex_color(color: &str) -> Option<u32> {
    let hex = color.strip_prefix('#')?;
    (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
}

/// The six account colours of UwUSuite Design.
pub fn account_color(name: &str) -> u32 {
    match name {
        "violet" => 0x8b5cf6,
        "sky" => 0x0ea5e9,
        "mint" => 0x10b981,
        "amber" => 0xf59e0b,
        "coral" => 0xf97360,
        _ => 0xff4d8d,
    }
}

/// The sidebar: all inboxes (with more than one mailbox), each mailbox with its folders, the labels.
pub fn sidebar(store: &Store) -> Result<Vec<Entry>> {
    crate::workspaces::note(store);
    let mut accounts = store.accounts()?;
    accounts.retain(|a| crate::workspaces::shows(&a.id));
    let folders = store.folders(None)?;
    let mut entries = Vec::new();
    if accounts.len() > 1 {
        let inbox_unread = folders
            .iter()
            .filter(|f| f.role == Some(FolderRole::Inbox) && crate::workspaces::shows(&f.account_id))
            .map(|f| f.unread)
            .sum();
        entries.push(Entry::heading("Alle Postfächer", None));
        for (label, role, icon, unread) in [
            ("Alle Posteingänge", UnifiedRole::Inbox, Icon::Inbox, inbox_unread),
            ("Ungelesen", UnifiedRole::Unread, Icon::Unread, 0),
            ("Markiert", UnifiedRole::Flagged, Icon::Flagged, 0),
        ] {
            entries.push(Entry {
                label: label.into(),
                unread,
                icon,
                depth: 0,
                color: None,
                view: Some(MailboxView::Unified { role }),
                role: (role == UnifiedRole::Inbox).then_some(FolderRole::Inbox),
            });
        }
    }
    for account in &accounts {
        entries.push(Entry::heading(&account.name, Some(account_color(account.color.as_str()))));
        let mut own: Vec<_> = folders.iter().filter(|f| f.account_id == account.id).collect();
        own.sort_by_key(|f| (role_rank(f.role), f.path.to_lowercase()));
        let by_id: HashMap<&str, _> = own.iter().map(|f| (f.id.as_str(), *f)).collect();
        // Children right after their parent: sorted by path, a parent's path is a prefix of theirs.
        for folder in own.iter().filter(|f| f.selectable) {
            let mut depth = 0;
            let mut parent = folder.parent_id.as_deref();
            while let Some(id) = parent.and_then(|id| by_id.get(id)) {
                depth += 1;
                parent = id.parent_id.as_deref();
            }
            entries.push(Entry {
                label: role_name(folder.role).map_or_else(|| folder.name.clone(), str::to_string),
                unread: folder.unread,
                icon: Icon::of(folder.role, &folder.name),
                depth,
                color: None,
                view: Some(MailboxView::Folder { account_id: account.id.clone(), folder_id: folder.id.clone() }),
                role: folder.role,
            });
        }
    }
    // Sender groups: their senders' mail waits there instead of in the inboxes.
    let groups = store.sender_groups()?;
    if !groups.is_empty() {
        entries.push(Entry::heading("Gruppen", None));
        for group in groups {
            entries.push(Entry {
                label: group.name,
                unread: group.unread,
                icon: Icon::Group,
                depth: 0,
                color: None,
                view: Some(MailboxView::Group { group_id: group.id }),
                role: None,
            });
        }
    }
    let labels = store.assist_labels()?;
    if !labels.is_empty() {
        let account_ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
        let refs: Vec<LabelRef> =
            labels.iter().map(|l| LabelRef { keyword: l.keyword.clone(), account_ids: account_ids.clone() }).collect();
        let counts = store.label_counts(&refs)?;
        entries.push(Entry::heading("Labels", None));
        for (label, count) in labels.iter().zip(counts) {
            entries.push(Entry {
                label: label.name.clone(),
                unread: count.unread,
                icon: Icon::Label,
                depth: 0,
                color: label.color.as_deref().and_then(hex_color),
                view: Some(MailboxView::Label { keyword: label.keyword.clone(), account_ids: account_ids.clone() }),
                role: None,
            });
        }
    }
    Ok(entries)
}

/// Unread mail in every inbox, for the Mail tab's badge.
pub fn inbox_unread(store: &Store) -> Result<u32> {
    Ok(store.folders(None)?.iter().filter(|f| f.role == Some(FolderRole::Inbox)).map(|f| f.unread).sum())
}

/// The list of a view (or a search in it): what is loaded so far and where the next page starts.
pub struct Listing {
    pub query: ThreadQuery,
    /// `None` once the last page is in.
    pub cursor: Option<String>,
    pub threads: Vec<ThreadSummary>,
    loaded_first: bool,
}

impl Listing {
    pub fn new(view: MailboxView, search: Option<String>) -> Listing {
        Listing {
            query: ThreadQuery {
                view,
                filter: ListFilter::All,
                search: search.filter(|s| !s.trim().is_empty()),
                conversations: true,
                // Only the active workspace's mailboxes while workspaces are on.
                account_ids: crate::workspaces::account_filter(),
                cursor: None,
                limit: MAX_PAGE,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            },
            cursor: None,
            threads: Vec::new(),
            loaded_first: false,
        }
    }

    pub fn has_more(&self) -> bool {
        !self.loaded_first || self.cursor.is_some()
    }

    /// Loads the next page; answers the threads it added.
    pub fn load_page(&mut self, store: &Store) -> Result<&[ThreadSummary]> {
        if !self.has_more() {
            return Ok(&[]);
        }
        let mut query = self.query.clone();
        query.cursor = self.cursor.take();
        let page = store.list_threads(&query)?;
        self.loaded_first = true;
        self.cursor = page.next_cursor;
        let start = self.threads.len();
        self.threads.extend(page.threads);
        Ok(&self.threads[start..])
    }

    /// Loads pages until the end, or until `limit` threads are in; answers how many it added.
    pub fn load_until(&mut self, store: &Store, limit: usize) -> Result<usize> {
        let start = self.threads.len();
        while self.has_more() && self.threads.len() < limit {
            self.load_page(store)?;
        }
        Ok(self.threads.len() - start)
    }

    /// The same view loaded again from the top, as far as it was loaded (after a change).
    pub fn reload(&mut self, store: &Store) -> Result<()> {
        let wanted = self.threads.len().max(1);
        let mut fresh = Listing::new(self.query.view.clone(), self.query.search.clone());
        fresh.load_until(store, wanted)?;
        *self = fresh;
        Ok(())
    }
}

/// Where a mail falls in the list grouped by day (as `dayGroups.ts` of the Tauri app).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayGroup {
    Today,
    Yesterday,
    Week,
    Older,
}

impl DayGroup {
    pub fn label(self) -> &'static str {
        match self {
            DayGroup::Today => "Heute",
            DayGroup::Yesterday => "Gestern",
            DayGroup::Week => "Diese Woche",
            DayGroup::Older => "Älter",
        }
    }
}

fn local_time(iso: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(iso).ok().map(|time| time.with_timezone(&Local))
}

/// The day group of `iso` at `now`, local time. Future and unreadable dates count as today.
pub fn day_group(iso: &str, now: DateTime<Local>) -> DayGroup {
    let Some(time) = local_time(iso) else { return DayGroup::Today };
    let today = now.date_naive();
    let day = time.date_naive();
    if day >= today {
        DayGroup::Today
    } else if Some(day) == today.pred_opt() {
        DayGroup::Yesterday
    } else if (today - day).num_days() <= 6 {
        DayGroup::Week
    } else {
        DayGroup::Older
    }
}

const WEEKDAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const WEEKDAYS_LONG: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
pub(crate) const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

/// The date in the list: the time today, the weekday within a week, otherwise the day.
pub fn list_date(iso: &str, now: DateTime<Local>) -> String {
    let Some(time) = local_time(iso) else { return String::new() };
    match day_group(iso, now) {
        DayGroup::Today => time.format("%H:%M").to_string(),
        DayGroup::Yesterday => "Gestern".into(),
        DayGroup::Week => WEEKDAYS[time.weekday().num_days_from_monday() as usize].into(),
        DayGroup::Older if time.year() == now.year() => time.format("%d.%m.").to_string(),
        DayGroup::Older => time.format("%d.%m.%y").to_string(),
    }
}

/// The date over a mail in the reader: `Mittwoch, 9. Dezember 2026, 14:05`.
pub fn long_date(iso: &str) -> String {
    let Some(time) = local_time(iso) else { return iso.to_string() };
    format!(
        "{}, {}. {} {}, {}",
        WEEKDAYS_LONG[time.weekday().num_days_from_monday() as usize],
        time.day(),
        MONTHS[time.month0() as usize],
        time.year(),
        time.format("%H:%M")
    )
}

/// What the last action did, for its toast, and how to take it back.
#[derive(Debug, Clone)]
pub enum Undo {
    /// The flags each message had.
    Flags(Vec<(String, FlagChange)>),
    /// Where each message was.
    Moves(Vec<MessageLocation>),
    /// Messages that got the keyword, and ones that lost it.
    Keyword { keyword: String, added: Vec<String>, removed: Vec<String> },
}

/// The outcome of an action: what the toast says, whether the conversations left the view, the undo,
/// and for mail on a server what is still to be done there.
#[derive(Debug, Clone)]
pub struct Done {
    pub text: String,
    pub left_view: bool,
    pub undo: Option<Undo>,
    pub remote: Option<Remote>,
}

/// An action on mail of a server, for the engine: it changes the server and then the store.
#[derive(Debug, Clone)]
pub enum Remote {
    /// The flags to give each message.
    Flags(Vec<(String, FlagChange)>),
    Archive(Vec<String>),
    Trash(Vec<String>),
    Spam(Vec<String>, bool),
    Move(Vec<String>, String),
    /// Each message back into the folder it was in.
    Back(Vec<MessageLocation>),
    DeleteForever(Vec<String>),
    /// Into the Snoozed folder, with a wake-up at `until` kept in `wakeups` (`crate::wakeups`).
    Snooze {
        ids: Vec<String>,
        until: i64,
        wakeups: PathBuf,
    },
    Keyword {
        keyword: String,
        set: Vec<String>,
        clear: Vec<String>,
    },
}

impl Remote {
    pub async fn run(self, engine: &Engine) -> Result<()> {
        match self {
            Remote::Flags(changes) => {
                let mut groups: HashMap<(Option<bool>, Option<bool>), Vec<String>> = HashMap::new();
                for (id, change) in changes {
                    groups.entry((change.seen, change.flagged)).or_default().push(id);
                }
                for ((seen, flagged), ids) in groups {
                    engine.set_flags(&ids, FlagChange { seen, flagged }).await?;
                }
            }
            Remote::Archive(ids) => drop(engine.archive(&ids).await?),
            Remote::Trash(ids) => drop(engine.trash(&ids).await?),
            Remote::Spam(ids, spam) => drop(engine.mark_spam(&ids, spam).await?),
            Remote::Move(ids, folder) => drop(engine.move_messages(&ids, &folder).await?),
            Remote::Back(locations) => {
                let mut by_folder: HashMap<String, Vec<String>> = HashMap::new();
                for location in locations {
                    by_folder.entry(location.folder_id).or_default().push(location.id);
                }
                for (folder, ids) in by_folder {
                    engine.move_messages(&ids, &folder).await?;
                }
            }
            Remote::DeleteForever(ids) => drop(engine.delete_forever(&ids).await?),
            Remote::Snooze { ids, until, wakeups } => crate::wakeups::snooze(engine, &wakeups, &ids, until).await?,
            Remote::Keyword { keyword, set, clear } => {
                for (ids, on) in [(set, true), (clear, false)] {
                    if !ids.is_empty() {
                        engine.set_keywords(&ids, &HashMap::from([(keyword.clone(), on)])).await?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// A mail that waits in the Snoozed folder until `until` (Unix seconds).
#[derive(Debug, Clone)]
struct Snoozed {
    location: MessageLocation,
    until: i64,
}

/// Where a mail's raw message comes from, by its Message-ID (the demo makes it again).
pub type RawSource = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

/// The local mail: the store, the attachments taken out of mail, snoozed mail.
pub struct Mailbox {
    pub store: Store,
    /// The mail is on servers: actions don't change the store but return what the engine is to do.
    pub online: bool,
    /// Online: the file the wake-ups of snoozed mail are kept in.
    pub wakeups: Option<PathBuf>,
    attachments: AttachmentCache,
    /// The raw message by its Message-ID, where this side has one (the demo).
    raw: RawSource,
    snoozed: Vec<Snoozed>,
}

impl Mailbox {
    pub fn new(store: Store, data_dir: &Path, raw: RawSource) -> Mailbox {
        Mailbox {
            store,
            online: false,
            wakeups: None,
            attachments: AttachmentCache::new(data_dir),
            raw,
            snoozed: Vec::new(),
        }
    }

    /// A conversation with its messages.
    pub fn thread(&self, thread_id: &str) -> Result<ThreadDetail> {
        self.store.get_thread(thread_id, true)
    }

    /// The ids of every message of these conversations.
    pub fn message_ids(&self, thread_ids: &[String]) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for id in thread_ids {
            ids.extend(self.thread(id)?.messages.into_iter().map(|m| m.id));
        }
        Ok(ids)
    }

    fn set_flags(&self, ids: &[String], change: FlagChange, text: String) -> Result<Done> {
        let before = self.store.flag_state(ids)?;
        if self.online {
            let remote = Remote::Flags(ids.iter().map(|id| (id.clone(), change)).collect());
            return Ok(Done { text, left_view: false, undo: Some(Undo::Flags(before)), remote: Some(remote) });
        }
        self.store.apply_flag_change(ids, change)?;
        Ok(Done { text, left_view: false, undo: Some(Undo::Flags(before)), remote: None })
    }

    /// Read or unread. Unread only marks each conversation's last message, as the Tauri app does.
    pub fn set_seen(&self, thread_ids: &[String], seen: bool) -> Result<Done> {
        let ids = if seen {
            self.message_ids(thread_ids)?
        } else {
            let mut last = Vec::new();
            for id in thread_ids {
                last.extend(self.thread(id)?.messages.pop().map(|m| m.id));
            }
            last
        };
        let text = match (seen, thread_ids.len()) {
            (true, 1) => "Als gelesen markiert".to_string(),
            (true, n) => format!("{n} als gelesen markiert"),
            (false, 1) => "Als ungelesen markiert".to_string(),
            (false, n) => format!("{n} als ungelesen markiert"),
        };
        self.set_flags(&ids, FlagChange { seen: Some(seen), flagged: None }, text)
    }

    pub fn set_flagged(&self, thread_ids: &[String], flagged: bool) -> Result<Done> {
        let ids = self.message_ids(thread_ids)?;
        let text = if flagged { "Markiert" } else { "Markierung entfernt" };
        self.set_flags(&ids, FlagChange { seen: None, flagged: Some(flagged) }, text.into())
    }

    /// Marks the unread mail of a view as read.
    pub fn mark_all_read(&self, view: &MailboxView) -> Result<Done> {
        let scope = MarkReadScope::View { view: view.clone(), account_ids: None, include_folder_ids: Vec::new() };
        let ids = self.store.unread_ids(&scope)?;
        let text = match ids.len() {
            0 => "Hier ist schon alles gelesen".to_string(),
            1 => "1 Nachricht als gelesen markiert".to_string(),
            n => format!("{n} Nachrichten als gelesen markiert"),
        };
        self.set_flags(&ids, FlagChange { seen: Some(true), flagged: None }, text)
    }

    /// Moves messages, each into the folder `target` picks for its mailbox.
    fn move_each(
        &self,
        ids: &[String],
        target: impl Fn(&str) -> Result<Option<String>>,
    ) -> Result<Vec<MessageLocation>> {
        let locations = self.store.locations(ids)?;
        let mut by_target: HashMap<String, Vec<String>> = HashMap::new();
        let mut moved = Vec::new();
        for location in locations {
            let Some(folder) = target(&location.account_id)? else { continue };
            if folder == location.folder_id {
                continue;
            }
            by_target.entry(folder).or_default().push(location.id.clone());
            moved.push(location);
        }
        for (folder, ids) in by_target {
            self.store.move_local(&ids, &folder)?;
        }
        Ok(moved)
    }

    fn role_folder(&self, account_id: &str, role: FolderRole) -> Result<String> {
        match self.store.folder_by_role(account_id, role)? {
            Some(folder) => Ok(folder.id),
            None => Err(Error::not_found(match role {
                FolderRole::Archive => "Dieses Postfach hat keinen Archivordner.",
                FolderRole::Trash => "Dieses Postfach hat keinen Papierkorb.",
                FolderRole::Junk => "Dieses Postfach hat keinen Spamordner.",
                _ => "Dieses Postfach hat den Ordner nicht.",
            })),
        }
    }

    fn moved(&self, moved: Vec<MessageLocation>, one: &str, many: &str, threads: usize) -> Done {
        let text = if threads == 1 { one.to_string() } else { format!("{threads} {many}") };
        Done {
            text,
            left_view: !moved.is_empty(),
            undo: (!moved.is_empty()).then_some(Undo::Moves(moved)),
            remote: None,
        }
    }

    /// A move for the engine, which also makes an archive or junk folder the server lacks. The
    /// undo puts every message back where it is now.
    fn move_remote(&self, ids: Vec<String>, remote: impl FnOnce(Vec<String>) -> Remote, text: String) -> Result<Done> {
        let before = self.store.locations(&ids)?;
        Ok(Done { text, left_view: true, undo: Some(Undo::Moves(before)), remote: Some(remote(ids)) })
    }

    fn count_text(one: &str, many: &str, threads: usize) -> String {
        if threads == 1 { one.to_string() } else { format!("{threads} {many}") }
    }

    pub fn archive(&self, thread_ids: &[String]) -> Result<Done> {
        let ids = self.message_ids(thread_ids)?;
        if self.online {
            return self.move_remote(
                ids,
                Remote::Archive,
                Self::count_text("Archiviert", "archiviert", thread_ids.len()),
            );
        }
        let moved = self.move_each(&ids, |account| self.role_folder(account, FolderRole::Archive).map(Some))?;
        Ok(self.moved(moved, "Archiviert", "archiviert", thread_ids.len()))
    }

    /// Into the trash; what already is there is deleted for good by [`Mailbox::delete_forever`].
    pub fn trash(&self, thread_ids: &[String]) -> Result<Done> {
        let ids = self.message_ids(thread_ids)?;
        if self.online {
            let text = Self::count_text("In den Papierkorb gelegt", "in den Papierkorb gelegt", thread_ids.len());
            return self.move_remote(ids, Remote::Trash, text);
        }
        let moved = self.move_each(&ids, |account| self.role_folder(account, FolderRole::Trash).map(Some))?;
        Ok(self.moved(moved, "In den Papierkorb gelegt", "in den Papierkorb gelegt", thread_ids.len()))
    }

    /// Whether every message of these conversations is in a trash already.
    pub fn all_in_trash(&self, thread_ids: &[String]) -> Result<bool> {
        let ids = self.message_ids(thread_ids)?;
        let roles = self.folder_roles()?;
        let locations = self.store.locations(&ids)?;
        Ok(!locations.is_empty()
            && locations.iter().all(|l| roles.get(&l.folder_id).copied().flatten() == Some(FolderRole::Trash)))
    }

    fn folder_roles(&self) -> Result<HashMap<String, Option<FolderRole>>> {
        Ok(self.store.folders(None)?.into_iter().map(|f| (f.id, f.role)).collect())
    }

    /// Deletes mail in the trash for good: no way back.
    pub fn delete_forever(&self, thread_ids: &[String]) -> Result<Done> {
        let ids = self.message_ids(thread_ids)?;
        let roles = self.folder_roles()?;
        let gone: Vec<String> = self
            .store
            .locations(&ids)?
            .into_iter()
            .filter(|l| roles.get(&l.folder_id).copied().flatten() == Some(FolderRole::Trash))
            .map(|l| l.id)
            .collect();
        let text = match thread_ids.len() {
            1 => "Endgültig gelöscht".to_string(),
            n => format!("{n} endgültig gelöscht"),
        };
        let left_view = !gone.is_empty();
        if self.online {
            return Ok(Done { text, left_view, undo: None, remote: Some(Remote::DeleteForever(gone)) });
        }
        self.store.delete_messages(&gone)?;
        Ok(Done { text, left_view, undo: None, remote: None })
    }

    /// Into another folder; only mail of the folder's own mailbox moves.
    pub fn move_to(&self, thread_ids: &[String], folder_id: &str) -> Result<Done> {
        let folder = self.store.folder(folder_id)?;
        let ids = self.message_ids(thread_ids)?;
        let target = folder.id.clone();
        let account = folder.account_id.clone();
        let text = format!("Nach „{}“ verschoben", leaf(&folder));
        if self.online {
            let own: Vec<String> =
                self.store.locations(&ids)?.into_iter().filter(|l| l.account_id == account).map(|l| l.id).collect();
            return self.move_remote(own, |ids| Remote::Move(ids, target), text);
        }
        let moved = self.move_each(&ids, |id| Ok((id == account).then(|| target.clone())))?;
        Ok(Done {
            text,
            left_view: !moved.is_empty(),
            undo: (!moved.is_empty()).then_some(Undo::Moves(moved)),
            remote: None,
        })
    }

    /// Spam into the junk folder, "kein Spam" back into the inbox.
    pub fn mark_spam(&self, thread_ids: &[String], spam: bool) -> Result<Done> {
        let ids = self.message_ids(thread_ids)?;
        let (one, many) = if spam { ("Als Spam markiert", "als Spam markiert") } else { ("Kein Spam", "kein Spam") };
        if self.online {
            return self.move_remote(ids, |ids| Remote::Spam(ids, spam), Self::count_text(one, many, thread_ids.len()));
        }
        let role = if spam { FolderRole::Junk } else { FolderRole::Inbox };
        let moved = self.move_each(&ids, |account| self.role_folder(account, role).map(Some))?;
        Ok(self.moved(moved, one, many, thread_ids.len()))
    }

    /// The folders mail of `account_id` can move to: every selectable one but where it is.
    pub fn move_targets(&self, account_id: &str) -> Result<Vec<(String, String)>> {
        Ok(sidebar(&self.store)?
            .into_iter()
            .filter_map(|entry| match entry.view {
                Some(MailboxView::Folder { account_id: account, folder_id }) if account == account_id => {
                    Some((folder_id, format!("{}{}", "   ".repeat(entry.depth as usize), entry.label)))
                }
                _ => None,
            })
            .collect())
    }

    /// The Snoozed folder of a mailbox, made when it is missing.
    fn snoozed_folder(&self, account_id: &str) -> Result<String> {
        let found = self
            .store
            .folders(Some(account_id))?
            .into_iter()
            .find(|f| f.selectable && f.role.is_none() && f.name.eq_ignore_ascii_case(SNOOZED_FOLDER));
        match found {
            Some(folder) => Ok(folder.id),
            None => self.store.upsert_folder(
                account_id,
                &FolderInfo {
                    path: SNOOZED_FOLDER,
                    name: SNOOZED_FOLDER,
                    role: None,
                    delimiter: Some("/"),
                    selectable: true,
                    parent_ref: None,
                },
            ),
        }
    }

    /// Puts mail away until `until` (Unix seconds): it waits in the Snoozed folder and comes back,
    /// unread, to where it was ([`Mailbox::wake_snoozed`]).
    pub fn snooze(&mut self, thread_ids: &[String], until: i64, when: &str) -> Result<Done> {
        let ids = self.message_ids(thread_ids)?;
        if self.online {
            let Some(wakeups) = self.wakeups.clone() else {
                return Err(Error::not_supported("Zurückstellen geht hier gerade nicht."));
            };
            let before = self.store.locations(&ids)?;
            return Ok(Done {
                text: format!("Zurückgestellt bis {when}"),
                left_view: !before.is_empty(),
                undo: (!before.is_empty()).then_some(Undo::Moves(before)),
                remote: Some(Remote::Snooze { ids, until, wakeups }),
            });
        }
        let moved = self.move_each(&ids, |account| self.snoozed_folder(account).map(Some))?;
        self.snoozed.extend(moved.iter().cloned().map(|location| Snoozed { location, until }));
        Ok(Done {
            text: format!("Zurückgestellt bis {when}"),
            left_view: !moved.is_empty(),
            undo: (!moved.is_empty()).then_some(Undo::Moves(moved)),
            remote: None,
        })
    }

    /// Brings back snoozed mail that is due at `now`; answers how many came back.
    pub fn wake_snoozed(&mut self, now: i64) -> Result<usize> {
        let (due, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.snoozed).into_iter().partition(|s| s.until <= now);
        self.snoozed = waiting;
        let locations: Vec<MessageLocation> = due.into_iter().map(|s| s.location).collect();
        self.store.restore_locations(&locations)?;
        let ids: Vec<String> = locations.iter().map(|l| l.id.clone()).collect();
        self.store.apply_flag_change(&ids, FlagChange { seen: Some(false), flagged: None })?;
        Ok(ids.len())
    }

    /// The labels there are: id, name and keyword, and whether all of these conversations carry it.
    pub fn labels_of(&self, thread_ids: &[String]) -> Result<Vec<(String, String, bool)>> {
        let mut threads = Vec::new();
        for id in thread_ids {
            threads.push(self.thread(id)?.thread);
        }
        Ok(self
            .store
            .assist_labels()?
            .into_iter()
            .map(|label| {
                let on = !threads.is_empty() && threads.iter().all(|t| t.keywords.contains(&label.keyword));
                (label.keyword, label.name, on)
            })
            .collect())
    }

    /// Puts a label on these conversations, or takes it off when all of them carry it already.
    pub fn toggle_label(&self, thread_ids: &[String], keyword: &str, name: &str) -> Result<Done> {
        let on = !self.labels_of(thread_ids)?.iter().any(|(k, _, all)| k == keyword && *all);
        let ids = self.message_ids(thread_ids)?;
        let had: HashSet<String> = self
            .store
            .messages_by_ids(&ids)?
            .into_iter()
            .filter(|m| m.keywords.iter().any(|k| k.eq_ignore_ascii_case(keyword)))
            .map(|m| m.id)
            .collect();
        let (added, removed): (Vec<String>, Vec<String>) = if on {
            (ids.iter().filter(|id| !had.contains(*id)).cloned().collect(), Vec::new())
        } else {
            (Vec::new(), had.into_iter().collect())
        };
        let remote = if self.online {
            Some(Remote::Keyword { keyword: keyword.into(), set: added.clone(), clear: removed.clone() })
        } else {
            self.store.change_keyword(&ids, keyword, on)?;
            None
        };
        let text = if on { format!("Label „{name}“ gesetzt") } else { format!("Label „{name}“ entfernt") };
        let undo = Some(Undo::Keyword { keyword: keyword.into(), added, removed });
        Ok(Done { text, left_view: false, undo, remote })
    }

    /// Takes an action back; for mail on a server, returns what the engine is to do.
    pub fn undo(&mut self, undo: Undo) -> Result<Option<Remote>> {
        if self.online {
            return Ok(Some(match undo {
                Undo::Flags(before) => Remote::Flags(before),
                Undo::Moves(locations) => Remote::Back(locations),
                Undo::Keyword { keyword, added, removed } => Remote::Keyword { keyword, set: removed, clear: added },
            }));
        }
        match undo {
            Undo::Flags(before) => {
                for (id, change) in before {
                    self.store.apply_flag_change(std::slice::from_ref(&id), change)?;
                }
            }
            Undo::Moves(locations) => {
                let ids: HashSet<&str> = locations.iter().map(|l| l.id.as_str()).collect();
                self.snoozed.retain(|s| !ids.contains(s.location.id.as_str()));
                self.store.restore_locations(&locations)?;
            }
            Undo::Keyword { keyword, added, removed } => {
                self.store.change_keyword(&added, &keyword, false)?;
                self.store.change_keyword(&removed, &keyword, true)?;
            }
        }
        Ok(None)
    }

    /// An attachment as a file of its own (taken out of the raw message once).
    pub fn attachment(&self, attachment_id: &str) -> Result<AttachmentFile> {
        let (message_id, index) = parse_id(attachment_id)?;
        let location = self
            .store
            .locations(std::slice::from_ref(&message_id))?
            .pop()
            .ok_or_else(|| Error::not_found("Diese Nachricht gibt es nicht mehr."))?;
        let raw = location
            .message_id
            .as_deref()
            .and_then(|header| (self.raw)(header))
            .ok_or_else(|| Error::not_found("Der Anhang ist hier nicht verfügbar."))?;
        self.attachments.store_from_raw(&message_id, index, &raw)
    }

    /// A mail's files as attachments of a new one (forwarding it), from its raw message.
    pub fn forward_files(&self, message_id: &str) -> Result<Vec<uwumail_core::model::OutgoingAttachment>> {
        let raw = self
            .store
            .locations(&[message_id.to_string()])?
            .pop()
            .and_then(|location| location.message_id)
            .and_then(|header| (self.raw)(&header))
            .ok_or_else(|| Error::not_found("Die Anhänge sind hier nicht verfügbar."))?;
        Ok(uwumail_core::mime::forward_attachments(&raw))
    }
}

/// When "Später" brings mail back: later today, tomorrow morning, the weekend, next week.
pub fn snooze_options(now: DateTime<Local>) -> Vec<(String, i64)> {
    let at = |day: NaiveDate, hour: u32| {
        day.and_hms_opt(hour, 0, 0)
            .and_then(|time| time.and_local_timezone(Local).earliest())
            .map(|time| time.timestamp())
            .unwrap_or_default()
    };
    let today = now.date_naive();
    let tomorrow = today.succ_opt().unwrap_or(today);
    let weekday = today.weekday().num_days_from_monday();
    let saturday = today + chrono::Days::new(u64::from((12 - weekday) % 7).max(1));
    let monday = today + chrono::Days::new(u64::from(7 - weekday));
    let mut options = Vec::new();
    let later = now.timestamp() + 3 * 3600;
    if later < at(today, 21) {
        options.push((
            format!(
                "Später heute ({})",
                DateTime::from_timestamp(later, 0)
                    .map(|t| t.with_timezone(&Local).format("%H:%M").to_string())
                    .unwrap_or_default()
            ),
            later,
        ));
    }
    options.push(("Morgen früh (8:00)".into(), at(tomorrow, 8)));
    if weekday < 5 {
        options.push((
            format!("Am Wochenende ({}. {})", saturday.day(), MONTHS[saturday.month0() as usize]),
            at(saturday, 8),
        ));
    }
    options.push((format!("Nächste Woche ({}. {})", monday.day(), MONTHS[monday.month0() as usize]), at(monday, 8)));
    options
}

/// A folder's own name: the last part of its path.
fn leaf(folder: &uwumail_core::store::FolderRecord) -> &str {
    let delimiter = folder.delimiter.as_deref().filter(|d| !d.is_empty()).unwrap_or("/");
    folder.path.rsplit(delimiter).next().unwrap_or(&folder.path)
}
#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn demo(count: u32) -> Mailbox {
        let store = Store::open_in_memory().unwrap();
        crate::demo::seed(&store, count, uwumail_core::mime::now()).unwrap();
        let dir = std::env::temp_dir().join("uwumail-native-tests");
        Mailbox::new(store, &dir, Box::new(crate::demo::raw))
    }

    fn inbox(mailbox: &Mailbox) -> MailboxView {
        sidebar(&mailbox.store)
            .unwrap()
            .into_iter()
            .find(|e| {
                e.role == Some(FolderRole::Inbox) && e.depth == 0 && matches!(e.view, Some(MailboxView::Folder { .. }))
            })
            .unwrap()
            .view
            .unwrap()
    }

    #[test]
    fn the_sidebar_has_all_inboxes_mailboxes_folders_and_labels() {
        let mailbox = demo(30);
        let entries = sidebar(&mailbox.store).unwrap();
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(&labels[..4], ["Alle Postfächer", "Alle Posteingänge", "Ungelesen", "Markiert"]);
        assert_eq!(
            &labels[4..14],
            [
                "Mini",
                "Posteingang",
                "Entwürfe",
                "Gesendet",
                "Archiv",
                "Spam",
                "Papierkorb",
                "Projekte",
                "UwUMail",
                "Arbeit"
            ]
        );
        assert_eq!(labels[labels.len() - 3..], ["Labels", "Rechnung", "Familie"]);
        // Every third mail is unread: 10 of 30, 14 of 40.
        assert_eq!(entries[1].unread, 24);
        assert_eq!(inbox_unread(&mailbox.store).unwrap(), 24);
        assert_eq!(entries.iter().find(|e| e.label == "UwUMail").unwrap().depth, 1);
        assert!(entries[0].view.is_none() && entries[4].color == Some(0xff4d8d));
        // "rechnung" is on mail 1, 5, 9, …: 8 of 30 and 10 of 40, unread where i % 3 == 0 (9, 21; 9, 21, 33).
        let rechnung = entries.iter().find(|e| e.label == "Rechnung").unwrap();
        assert_eq!(rechnung.unread, 5);
        assert_eq!(rechnung.color, Some(0xf59e0b));
    }

    #[test]
    fn the_list_pages_with_the_cursor_and_loads_to_the_end() {
        let mailbox = demo(30);
        let mut listing = Listing::new(inbox(&mailbox), None);
        listing.query.limit = 7;
        assert_eq!(listing.load_page(&mailbox.store).unwrap().len(), 7);
        let mut pages = 1;
        while listing.has_more() {
            listing.load_page(&mailbox.store).unwrap();
            pages += 1;
        }
        // 30 threads in pages of 7: 7, 7, 7, 7, 2, each once.
        assert_eq!(pages, 5);
        assert_eq!(listing.threads.len(), 30);
        let unique: HashSet<_> = listing.threads.iter().map(|t| &t.id).collect();
        assert_eq!(unique.len(), 30);
        assert!(listing.load_page(&mailbox.store).unwrap().is_empty());

        let mut all = Listing::new(inbox(&mailbox), None);
        all.query.limit = 4;
        assert_eq!(all.load_until(&mailbox.store, usize::MAX).unwrap(), 30);
        all.reload(&mailbox.store).unwrap();
        assert_eq!(all.threads.len(), 30);
    }

    #[test]
    fn the_search_takes_operators() {
        let mailbox = demo(30);
        let count = |search: &str| {
            let mut listing = Listing::new(inbox(&mailbox), Some(search.into()));
            listing.load_until(&mailbox.store, usize::MAX).unwrap();
            listing.threads.len()
        };
        assert_eq!(count(""), 30);
        assert_eq!(count("is:unread"), 10);
        assert_eq!(count("from:leni"), 4);
        // "Paket" in the subject (1, 7, 13, …) or the sender (1, 9, 17, 25), unread every third: 9.
        assert_eq!(count("Paket is:unread"), 1);
        assert_eq!(count("has:attachment"), 5);
    }

    #[test]
    fn days_group_and_dates_read_like_the_tauri_app() {
        let now = Local.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap();
        let iso = |y, m, d, h| Local.with_ymd_and_hms(y, m, d, h, 5, 0).unwrap().to_rfc3339();
        assert_eq!(day_group(&iso(2026, 12, 14, 9), now), DayGroup::Today);
        assert_eq!(day_group(&iso(2026, 12, 13, 23), now), DayGroup::Yesterday);
        assert_eq!(day_group(&iso(2026, 12, 8, 9), now), DayGroup::Week);
        assert_eq!(day_group(&iso(2026, 12, 7, 9), now), DayGroup::Older);
        assert_eq!(day_group("kaputt", now), DayGroup::Today);
        assert_eq!(list_date(&iso(2026, 12, 14, 9), now), "09:05");
        assert_eq!(list_date(&iso(2026, 12, 13, 9), now), "Gestern");
        assert_eq!(list_date(&iso(2026, 12, 9, 9), now), "Mi");
        assert_eq!(list_date(&iso(2026, 3, 1, 9), now), "01.03.");
        assert_eq!(list_date(&iso(2025, 3, 1, 9), now), "01.03.25");
        assert_eq!(long_date(&iso(2026, 12, 9, 14)), "Mittwoch, 9. Dezember 2026, 14:05");
    }

    #[test]
    fn actions_change_the_store_and_come_back() {
        let mut mailbox = demo(30);
        let view = inbox(&mailbox);
        let mut listing = Listing::new(view.clone(), None);
        listing.load_until(&mailbox.store, usize::MAX).unwrap();
        let first: Vec<String> = listing.threads.iter().take(2).map(|t| t.id.clone()).collect();

        let done = mailbox.archive(&first).unwrap();
        assert_eq!(done.text, "2 archiviert");
        assert!(done.left_view);
        listing.reload(&mailbox.store).unwrap();
        assert_eq!(listing.threads.len(), 28);
        mailbox.undo(done.undo.unwrap()).unwrap();
        listing.reload(&mailbox.store).unwrap();
        assert_eq!(listing.threads.len(), 30);

        let unread_before = inbox_unread(&mailbox.store).unwrap();
        let done = mailbox.mark_all_read(&view).unwrap();
        assert_eq!(inbox_unread(&mailbox.store).unwrap(), unread_before - 10);
        mailbox.undo(done.undo.unwrap()).unwrap();
        assert_eq!(inbox_unread(&mailbox.store).unwrap(), unread_before);

        let one = vec![first[0].clone()];
        mailbox.set_flagged(&one, true).unwrap();
        assert!(mailbox.thread(&one[0]).unwrap().thread.flagged);
        mailbox.set_seen(&one, false).unwrap();
        assert!(mailbox.thread(&one[0]).unwrap().thread.unread_count > 0);

        // Trash, then for good.
        mailbox.trash(&one).unwrap();
        // In the trash the conversation goes by its trash id, as the list there shows it.
        let trashed = vec![format!("trash:{}", one[0])];
        assert!(mailbox.all_in_trash(&trashed).unwrap());
        assert!(!mailbox.all_in_trash(&first[1..]).unwrap());
        assert!(mailbox.delete_forever(&trashed).unwrap().left_view);
        assert!(mailbox.thread(&one[0]).is_err() || mailbox.thread(&one[0]).unwrap().messages.is_empty());

        // Spam and back.
        let two = vec![first[1].clone()];
        let done = mailbox.mark_spam(&two, true).unwrap();
        assert_eq!(done.text, "Als Spam markiert");
        mailbox.mark_spam(&two, false).unwrap();
        listing.reload(&mailbox.store).unwrap();
        assert!(listing.threads.iter().any(|t| t.id == two[0]));

        // Moving: only within the mailbox.
        let targets = mailbox.move_targets("demo").unwrap();
        let (projects, _) = targets.iter().find(|(_, name)| name.trim() == "UwUMail").unwrap();
        let done = mailbox.move_to(&two, projects).unwrap();
        assert_eq!(done.text, "Nach „UwUMail“ verschoben");
        mailbox.undo(done.undo.unwrap()).unwrap();
    }

    #[test]
    fn online_actions_leave_the_store_to_the_engine() {
        let mut mailbox = demo(30);
        mailbox.online = true;
        let mut listing = Listing::new(inbox(&mailbox), None);
        listing.load_until(&mailbox.store, usize::MAX).unwrap();
        let one = vec![listing.threads[0].id.clone()];
        let ids = mailbox.message_ids(&one).unwrap();
        let unread = inbox_unread(&mailbox.store).unwrap();

        let done = mailbox.archive(&one).unwrap();
        assert!(matches!(&done.remote, Some(Remote::Archive(moved)) if *moved == ids));
        listing.reload(&mailbox.store).unwrap();
        assert_eq!(listing.threads.len(), 30, "the store waits for the engine");
        // Undo puts each message back where it was.
        let Some(Remote::Back(back)) = mailbox.undo(done.undo.unwrap()).unwrap() else { panic!("no way back") };
        let inbox_id = mailbox.store.folder_by_role("demo", FolderRole::Inbox).unwrap().unwrap().id;
        assert!(back.iter().all(|l| l.folder_id == inbox_id));

        let done = mailbox.set_seen(&one, true).unwrap();
        assert!(matches!(&done.remote, Some(Remote::Flags(f)) if f.iter().all(|(_, c)| c.seen == Some(true))));
        assert_eq!(inbox_unread(&mailbox.store).unwrap(), unread);

        let done = mailbox.toggle_label(&one, "familie", "Familie").unwrap();
        assert!(matches!(&done.remote, Some(Remote::Keyword { set, clear, .. }) if *set == ids && clear.is_empty()));
        assert!(!mailbox.labels_of(&one).unwrap().iter().any(|(_, _, on)| *on));
        let Some(Remote::Keyword { set, clear, .. }) = mailbox.undo(done.undo.unwrap()).unwrap() else { panic!() };
        assert!(set.is_empty() && clear == ids);

        assert!(mailbox.snooze(&one, 1000, "morgen").is_err(), "not without a place for the wake-up");
        mailbox.wakeups = Some(PathBuf::from("wakeups.json"));
        let done = mailbox.snooze(&one, 1000, "morgen").unwrap();
        assert!(matches!(&done.remote, Some(Remote::Snooze { ids: s, until: 1000, .. }) if *s == ids));
        assert!(matches!(mailbox.undo(done.undo.unwrap()).unwrap(), Some(Remote::Back(_))));
    }

    #[test]
    fn labels_toggle_and_snoozed_mail_comes_back_unread() {
        let mut mailbox = demo(30);
        let mut listing = Listing::new(inbox(&mailbox), None);
        listing.load_until(&mailbox.store, usize::MAX).unwrap();
        // Mail 0 carries no label.
        let plain = vec![listing.threads.iter().find(|t| t.keywords.is_empty()).unwrap().id.clone()];
        let done = mailbox.toggle_label(&plain, "familie", "Familie").unwrap();
        assert_eq!(done.text, "Label „Familie“ gesetzt");
        assert!(mailbox.labels_of(&plain).unwrap().iter().any(|(k, _, on)| k == "familie" && *on));
        mailbox.undo(done.undo.unwrap()).unwrap();
        assert!(!mailbox.labels_of(&plain).unwrap().iter().any(|(_, _, on)| *on));

        mailbox.set_seen(&plain, true).unwrap();
        let done = mailbox.snooze(&plain, 1000, "morgen").unwrap();
        assert!(done.left_view);
        assert!(sidebar(&mailbox.store).unwrap().iter().any(|e| e.label == SNOOZED_FOLDER && e.icon == Icon::Snoozed));
        assert_eq!(mailbox.wake_snoozed(999).unwrap(), 0);
        assert_eq!(mailbox.wake_snoozed(1000).unwrap(), 1);
        listing.reload(&mailbox.store).unwrap();
        let back = listing.threads.iter().find(|t| t.id == plain[0]).unwrap();
        assert!(back.unread_count > 0);
    }

    #[test]
    fn attachments_come_out_of_the_demo_mail() {
        let mailbox = demo(30);
        let mut listing = Listing::new(inbox(&mailbox), Some("has:attachment".into()));
        listing.load_until(&mailbox.store, usize::MAX).unwrap();
        let detail = mailbox.thread(&listing.threads[0].id).unwrap();
        let attachments = &detail.messages[0].attachments;
        assert_eq!(attachments.len(), 2);
        let file = mailbox.attachment(&attachments[0].id).unwrap();
        assert!(file.filename.starts_with("Notizen-"));
        assert!(std::fs::read_to_string(&file.path).unwrap().contains("Katzenfutter"));
        assert!(!file.dangerous);
    }

    #[test]
    fn snoozing_offers_sensible_times() {
        // A Monday morning: later today, tomorrow, the weekend, next week.
        let monday = Local.with_ymd_and_hms(2026, 12, 14, 9, 0, 0).unwrap();
        let names: Vec<String> = snooze_options(monday).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            [
                "Später heute (12:00)",
                "Morgen früh (8:00)",
                "Am Wochenende (19. Dezember)",
                "Nächste Woche (21. Dezember)"
            ]
        );
        // A Saturday night: no "later today", no weekend.
        let saturday = Local.with_ymd_and_hms(2026, 12, 19, 22, 0, 0).unwrap();
        let names: Vec<String> = snooze_options(saturday).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Morgen früh (8:00)", "Nächste Woche (21. Dezember)"]);
    }
}
