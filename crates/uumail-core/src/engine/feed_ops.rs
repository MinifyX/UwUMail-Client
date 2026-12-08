//! Feeds: a Miniflux server keeps them, this device reads and mirrors them.
//!
//! Every method takes the feed account's id; there is one such account at a time, but nothing
//! here assumes it. The API token lives in the operating system's keychain, never in the database
//! and never in a value handed to the page.

use serde_json::{Value, json};

use super::*;
use crate::feeds::{EntriesQuery, Miniflux, ReadScope};
use crate::secrets::Secret;
use crate::store::{FeedAccountRecord, FeedQuery, FeedScope, MarkScope};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// When a scope's mirror was last put right, so a minute of view switches doesn't repeat it.
static RECONCILED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// How many article ids one reconcile may compare; above that the scope is left alone rather than
/// half-corrected (the ids come newest first, so a partial set would wrongly grey the rest).
const RECONCILE_LIMIT: usize = 500;

/// How long a favicon is trusted before it is looked at again.
const ICON_MAX_AGE: i64 = 6 * 60 * 60;

/// How many entries one sync brings in, newest first.
const SYNC_ENTRIES: usize = 200;

impl Engine {
    /// The Miniflux accounts this device reads from, as the settings page shows them.
    pub fn feed_accounts(&self) -> Result<Value> {
        let accounts = self.inner.store.feed_accounts()?;
        let mut out = Vec::with_capacity(accounts.len());
        for account in accounts {
            out.push(json!({
                "id": account.id,
                "name": account.name,
                "baseUrl": account.base_url,
                "unread": self.inner.store.feed_unread(&account.id)?,
                "lastSyncAt": account.last_sync_at,
            }));
        }
        Ok(Value::Array(out))
    }

    /// Connects a server, keeping the token in the keychain. Refuses a second one: there is one
    /// Miniflux account at a time.
    pub async fn feed_add_account(&self, base_url: &str, token: &str) -> Result<Value> {
        let token = token.trim();
        if token.is_empty() {
            return Err(Error::invalid("Paste the API token of the Miniflux server."));
        }
        if !self.inner.store.feed_accounts()?.is_empty() {
            return Err(Error::invalid("There is already a Miniflux account. Remove it first."));
        }
        let client = Miniflux::new(base_url, token)?;
        let user_id = client.user_id().await?;
        let base_url = client.base_url().to_string();
        let name = display_name(&base_url);
        let id = new_id();
        self.inner.secrets.set(&feed_secret_key(&id), &Secret::ApiKey { api_key: token.to_string() })?;
        let record = FeedAccountRecord {
            id: id.clone(),
            name: name.clone(),
            base_url: base_url.clone(),
            user_id: Some(user_id),
            last_sync_at: None,
            created_at: chrono::Utc::now().timestamp(),
        };
        if let Err(error) = self.inner.store.save_feed_account(&record) {
            let _ = self.inner.secrets.delete(&feed_secret_key(&id));
            return Err(error);
        }
        let tree = client.tree().await?;
        self.inner.store.save_feed_tree(&id, &tree.categories, &tree.feeds)?;
        // What is unread first (that is what the sidebar counts), then a page of everything, so
        // "all articles" isn't empty on the first day.
        let unread =
            client.entries(&EntriesQuery { read: Some(false), limit: SYNC_ENTRIES, ..Default::default() }).await?;
        self.inner.store.save_feed_entries(&id, &unread)?;
        let recent = client.entries(&EntriesQuery { limit: SYNC_ENTRIES, ..Default::default() }).await?;
        self.inner.store.save_feed_entries(&id, &recent)?;
        self.inner.store.recount_feeds(&id)?;
        Ok(json!({ "id": id, "name": name, "baseUrl": base_url }))
    }

    /// Puts the local read marks right against the server's unread set for one scope. Skipped when
    /// the server holds more than one page of unread articles there: a truncated set would grey
    /// everything past it.
    async fn reconcile_scope(&self, account_id: &str, scope: FeedScope) {
        let key = format!("{account_id}:{scope:?}");
        {
            let mut seen = RECONCILED.lock().unwrap_or_else(|error| error.into_inner());
            if seen.get(&key).is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
                return;
            }
            seen.insert(key, Instant::now());
        }
        let Ok(client) = self.feed_client(account_id).await else { return };
        let (feed, category) = match scope {
            FeedScope::All => (None, None),
            FeedScope::Feed(id) => (Some(id), None),
            FeedScope::Category(id) => (None, Some(id)),
        };
        let Ok(ids) = client.unread_ids(feed, category, RECONCILE_LIMIT).await else { return };
        if ids.len() >= RECONCILE_LIMIT {
            // Too many to compare cheaply; read marks stay as they are until a view narrows down.
            return;
        }
        match self.inner.store.reconcile_seen(account_id, scope, &ids) {
            Ok(0) => {}
            Ok(changed) => tracing::info!("Read marks of {account_id} in {scope:?} put right: {changed} rows"),
            Err(error) => tracing::debug!("Couldn't reconcile the read marks of {account_id}: {error}"),
        }
    }

    /// Fetches the favicons Miniflux knows and keeps them, a few per sync: the list shows them
    /// without a request per row, and a feed without one isn't asked again.
    async fn fetch_feed_icons(&self, account_id: &str, client: &Miniflux) {
        let Ok(due) = self.inner.store.feed_icons_due(account_id, ICON_MAX_AGE) else { return };
        for (feed_id, icon_id) in due {
            match client.icon(icon_id).await {
                Ok(icon) => {
                    if let Err(error) = self.inner.store.set_feed_icon(account_id, feed_id, icon.as_deref()) {
                        tracing::debug!("Couldn't keep the icon of feed {feed_id}: {error}");
                    }
                }
                Err(error) => tracing::debug!("Couldn't fetch the icon of feed {feed_id}: {error}"),
            }
        }
    }

    /// Renames the server in the app: the address stays, the label is the person's.
    pub fn feed_rename_account(&self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::invalid("Give the account a name."));
        }
        self.inner.store.rename_feed_account(id, name)?;
        Ok(())
    }

    /// Forgets a server, its articles and its token. Nothing changes on the server itself.
    pub fn feed_remove_account(&self, id: &str) -> Result<()> {
        self.inner.store.delete_feed_account(id)?;
        let _ = self.inner.secrets.delete(&feed_secret_key(id));
        Ok(())
    }

    /// What the sidebar shows: categories and feeds with their unread counts, from this device so
    /// it appears at once, then refreshed from the server.
    pub fn feed_tree(&self, account_id: &str) -> Result<Value> {
        let account = self.inner.store.feed_account(account_id)?;
        let categories = self
            .inner
            .store
            .feed_categories_of(account_id)?
            .into_iter()
            .map(|category| {
                json!({
                    "id": category.id,
                    "title": category.title,
                    "unread": category.unread,
                    "feedCount": category.feed_count,
                })
            })
            .collect::<Vec<_>>();
        let feeds = self
            .inner
            .store
            .feed_sources_of(account_id)?
            .into_iter()
            .map(|feed| {
                json!({
                    "id": feed.id,
                    "categoryId": feed.category_id,
                    "title": feed.title,
                    "siteUrl": feed.site_url,
                    "feedUrl": feed.feed_url,
                    "iconId": feed.icon_id,
                    "error": feed.error,
                    "unread": feed.unread,
                    "icon": feed.icon.map(|bytes| data_url(&bytes)),
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "account": { "id": account.id, "name": account.name, "baseUrl": account.base_url },
            "unread": self.inner.store.feed_unread(account_id)?,
            "categories": categories,
            "feeds": feeds,
        }))
    }

    /// Fetches the tree and the newest entries again. A server that can't be reached keeps what is
    /// here: the reader still shows the last known list.
    pub async fn feed_sync(&self, account_id: &str) -> Result<Value> {
        let client = self.feed_client(account_id).await?;
        let tree = client.tree().await?;
        self.inner.store.save_feed_tree(account_id, &tree.categories, &tree.feeds)?;
        self.fetch_feed_icons(account_id, &client).await;
        // What arrived since the newest article here; on the first run the newest page does.
        let newest = self.inner.store.newest_feed_entry_id(account_id)?;
        let entries =
            client.entries(&EntriesQuery { limit: SYNC_ENTRIES, after_entry_id: newest, ..Default::default() }).await?;
        self.inner.store.save_feed_entries(account_id, &entries)?;
        // A subscription cancelled on the server must not stay in the sidebar.
        let keep: Vec<i64> = self.inner.store.feed_sources_of(account_id)?.into_iter().map(|feed| feed.id).collect();
        if let Err(error) = self.inner.store.delete_feeds_missing(account_id, &keep) {
            tracing::debug!("Couldn't drop the feeds the server no longer lists: {error}");
        }
        // Bookmarks and read marks are the server's; take them over as they are.
        if let Ok(starred) = client.starred_ids(RECONCILE_LIMIT).await
            && starred.len() < RECONCILE_LIMIT
        {
            let _ = self.inner.store.reconcile_starred(account_id, &starred);
        }
        self.reconcile_scope(account_id, FeedScope::All).await;
        self.inner.store.recount_feeds(account_id)?;
        self.feed_tree(account_id)
    }

    /// One page of articles. The page is fetched for the view that is opened — the cache holds
    /// only what was synced, and a feed whose unread articles are older than that would show an
    /// empty list while the server counts them.
    pub async fn feed_entries(&self, account_id: &str, request: &Value) -> Result<Value> {
        let id = |key: &str| request.get(key).and_then(Value::as_i64);
        let search = request.get("search").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        let oldest_first = request.get("sort").and_then(Value::as_str) == Some("oldest");
        let before = request
            .get("before")
            .and_then(|cursor| Some((cursor.get("publishedAt")?.as_i64()?, cursor.get("id")?.as_i64()?)));
        let read = match request.get("read").and_then(Value::as_str) {
            Some("unread") => Some(false),
            Some("read") => Some(true),
            _ => match request.get("view").and_then(Value::as_str) {
                Some("unread") => Some(false),
                Some("read") => Some(true),
                _ => None,
            },
        };
        // The local marks are a mirror; when they disagree with the server's count, put them right
        // first, or a list opens with dots for articles someone read elsewhere.
        let scope = match (id("feedId"), id("categoryId")) {
            (Some(feed), _) => Some(FeedScope::Feed(feed)),
            (None, Some(category)) => Some(FeedScope::Category(category)),
            (None, None) => Some(FeedScope::All),
        };
        if let Some(scope) = scope {
            let server = match scope {
                FeedScope::Feed(feed) => self
                    .inner
                    .store
                    .feed_sources_of(account_id)
                    .ok()
                    .and_then(|sources| sources.into_iter().find(|source| source.id == feed))
                    .map(|source| source.unread),
                FeedScope::Category(category) => self
                    .inner
                    .store
                    .feed_categories_of(account_id)
                    .ok()
                    .and_then(|categories| categories.into_iter().find(|found| found.id == category))
                    .map(|found| found.unread),
                FeedScope::All => self.inner.store.feed_unread(account_id).ok(),
            };
            let differs = match (server, self.inner.store.local_unread(account_id, scope)) {
                (Some(server), Ok(local)) => local != server,
                _ => true,
            };
            if differs {
                tracing::debug!("Read marks of {account_id} in {scope:?} differ; reconciling");
            }
            // Always, throttled: the local marks must not depend on a counter being right.
            self.reconcile_scope(account_id, scope).await;
        }

        // The cache holds only what was synced. Ask the server for this view until a page is
        // there — marking a batch read empties the list, and the next batch has to follow by
        // itself, without another click.
        if search.is_none() {
            for _ in 0..3 {
                if !self.feed_cache_is_short(account_id, request)? {
                    break;
                }
                if self.fetch_feed_page(account_id, request, read).await == 0 {
                    break;
                }
            }
        }
        let query = FeedQuery {
            read,
            starred: request.get("starred").and_then(Value::as_bool).unwrap_or(false),
            feed_id: id("feedId"),
            category_id: id("categoryId"),
            search: search.map(String::from),
            oldest_first,
            before,
            limit: usize::try_from(id("limit").unwrap_or(100)).unwrap_or(100),
            offset: usize::try_from(id("offset").unwrap_or(0)).unwrap_or(0),
        };
        let entries = self.inner.store.feed_entries(account_id, &query)?;
        let total = self.inner.store.feed_entries_total(account_id, &query)?;
        Ok(json!({
            "total": total,
            "entries": entries.into_iter().map(|entry| json!({
                "id": entry.id,
                "feedId": entry.feed_id,
                "feedTitle": entry.feed_title,
                "title": entry.title,
                "url": entry.url,
                "author": entry.author,
                "publishedAt": entry.published_at,
                "summary": entry.summary,
                "readingTime": entry.reading_time,
                "starred": entry.starred,
                "seen": entry.seen,
                "hasBody": entry.content_html.is_some(),
                "resolvedUrl": entry.resolved_url,
            })).collect::<Vec<_>>(),
        }))
    }

    /// One article with its body, fetched from the server the first time and kept after that.
    pub async fn feed_open(&self, account_id: &str, entry_id: i64) -> Result<Value> {
        let stored = self
            .inner
            .store
            .feed_entry(account_id, entry_id)?
            .ok_or_else(|| Error::not_found("This article is no longer kept here."))?;
        let mut content = stored.content_html.clone();
        if content.is_none() {
            let client = self.feed_client(account_id).await?;
            let entry = match client.entry(entry_id).await {
                Ok(entry) => entry,
                // The server no longer has it: the row here is a leftover, and keeping it would
                // mean a row that can never be read. It goes, and the person is told why.
                Err(error) if error.code == crate::error::ErrorCode::NotFound => {
                    let _ = self.inner.store.delete_feed_entries(account_id, &[entry_id]);
                    return Err(Error::not_found(
                        "This article is gone from the server; it was removed from the list.",
                    ));
                }
                Err(error) => return Err(error),
            };
            self.inner.store.save_feed_entries(account_id, std::slice::from_ref(&entry))?;
            self.inner.store.set_feed_entry_content(account_id, entry_id, &entry.content)?;
            content = Some(entry.content);
            if !entry.read {
                // Opened means read, as in every reader; the cache follows right away.
                let _ = client.set_read(&[entry_id], true).await;
                self.inner.store.set_feed_entries_read(account_id, &[entry_id], true)?;
            }
        }
        let content = content.unwrap_or_default();
        Ok(json!({
            "id": stored.id,
            "feedId": stored.feed_id,
            "feedTitle": stored.feed_title,
            "title": stored.title,
            "url": stored.url,
            "author": stored.author,
            "publishedAt": stored.published_at,
            "readingTime": stored.reading_time,
            "starred": stored.starred,
            "resolvedUrl": stored.resolved_url,
            "html": content,
        }))
    }

    /// Marks articles read or unread, books or unbooks them — here first, then on the server.
    pub async fn feed_mark(
        &self,
        account_id: &str,
        ids: &[i64],
        read: Option<bool>,
        starred: Option<bool>,
    ) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        if let Some(read) = read {
            self.inner.store.set_feed_entries_read(account_id, ids, read)?;
        }
        if let Some(starred) = starred {
            self.inner.store.set_feed_entries_starred(account_id, ids, starred)?;
        }
        let client = self.feed_client(account_id).await?;
        if let Some(read) = read {
            client.set_read(ids, read).await?;
        }
        if let Some(starred) = starred {
            client.set_bookmark(ids, starred).await?;
        }
        // The server counts what is left; this device takes its numbers over as they are.
        self.refresh_feed_counts(account_id, &client).await;
        Ok(())
    }

    /// A whole feed, a whole category, or everything as read.
    pub async fn feed_mark_all(&self, account_id: &str, scope: &Value) -> Result<usize> {
        let scope_value =
            match (scope.get("feedId").and_then(Value::as_i64), scope.get("categoryId").and_then(Value::as_i64)) {
                (Some(feed), _) => MarkScope::Feed(feed),
                (None, Some(category)) => MarkScope::Category(category),
                (None, None) => MarkScope::All,
            };
        // What the person is told was marked is the server's count for that scope: this device
        // caches only the newest pages, so counting rows here would say "0" after a real mark.
        let before = match scope_value {
            MarkScope::Feed(feed) => self
                .inner
                .store
                .feed_sources_of(account_id)?
                .into_iter()
                .find(|source| source.id == feed)
                .map(|source| usize::try_from(source.unread).unwrap_or(0))
                .unwrap_or(0),
            MarkScope::Category(category) => self
                .inner
                .store
                .feed_categories_of(account_id)?
                .into_iter()
                .find(|found| found.id == category)
                .map(|found| usize::try_from(found.unread).unwrap_or(0))
                .unwrap_or(0),
            MarkScope::All => usize::try_from(self.inner.store.feed_unread(account_id)?).unwrap_or(0),
        };
        let changed = self.inner.store.mark_feed_entries_read(account_id, scope_value)?;
        let account = self.inner.store.feed_account(account_id)?;
        let client = self.feed_client(account_id).await?;
        let remote = match scope_value {
            MarkScope::Feed(feed) => ReadScope::Feed(feed),
            MarkScope::Category(category) => ReadScope::Category(category),
            MarkScope::All => ReadScope::All(
                account.user_id.ok_or_else(|| Error::invalid("The Miniflux account has no user id yet."))?,
            ),
        };
        client.mark_all_read(remote).await?;
        self.refresh_feed_counts(account_id, &client).await;
        Ok(before.max(changed))
    }

    /// Asks the server to fetch all feeds now; it does so in the background.
    pub async fn feed_refresh(&self, account_id: &str) -> Result<()> {
        self.feed_client(account_id).await?.refresh().await
    }

    /// Whether the view would show fewer articles than the server has for it.
    fn feed_cache_is_short(&self, account_id: &str, request: &Value) -> Result<bool> {
        let id = |key: &str| request.get(key).and_then(Value::as_i64);
        let query = FeedQuery {
            read: match request.get("read").and_then(Value::as_str) {
                Some("unread") => Some(false),
                Some("read") => Some(true),
                _ => None,
            },
            starred: request.get("starred").and_then(Value::as_bool).unwrap_or(false),
            feed_id: id("feedId"),
            category_id: id("categoryId"),
            search: None,
            oldest_first: false,
            before: None,
            limit: 50,
            offset: 0,
        };
        let cached = self.inner.store.feed_entries(account_id, &query)?.len();
        // One feed: the server's count for it says whether anything is missing. Everything else
        // (a category, all articles, bookmarks) just wants a full page.
        let wanted = match id("feedId") {
            Some(feed) => self
                .inner
                .store
                .feed_sources_of(account_id)?
                .into_iter()
                .find(|source| source.id == feed)
                .map(|source| usize::try_from(source.unread).unwrap_or(0).min(50))
                .unwrap_or(50),
            None => 50,
        };
        Ok(cached < wanted.max(1))
    }

    /// Fetches one page for the opened view and keeps it; a server that can't be reached leaves the
    /// cache as it is, so the list still shows what this device has.
    async fn fetch_feed_page(&self, account_id: &str, request: &Value, read: Option<bool>) -> usize {
        let id = |key: &str| request.get(key).and_then(Value::as_i64);
        let Ok(client) = self.feed_client(account_id).await else { return 0 };
        let query = EntriesQuery {
            read,
            starred: request.get("starred").and_then(Value::as_bool).unwrap_or(false),
            feed_id: id("feedId"),
            category_id: id("categoryId"),
            search: None,
            after_entry_id: None,
            limit: 100,
            offset: 0,
        };
        match client.entries(&query).await {
            Ok(entries) => {
                if let Err(error) = self.inner.store.save_feed_entries(account_id, &entries) {
                    tracing::debug!("Couldn't keep the articles of {account_id}: {error}");
                    return 0;
                }
                entries.len()
            }
            Err(error) => {
                tracing::debug!("Couldn't fetch the articles of {account_id}: {error}");
                0
            }
        }
    }

    /// Takes over the unread counts the server reports; a failure leaves the numbers as they are.
    async fn refresh_feed_counts(&self, account_id: &str, client: &Miniflux) {
        if let Ok(counts) = client.unread_counts().await
            && let Err(error) = self.inner.store.set_feed_unread_counts(account_id, &counts)
        {
            tracing::debug!("Couldn't keep the feed counts of {account_id}: {error}");
        }
    }

    /// A signed-in client for one account, with the token from the keychain.
    async fn feed_client(&self, account_id: &str) -> Result<Miniflux> {
        let account = self.inner.store.feed_account(account_id)?;
        let secret = self
            .inner
            .secrets
            .get(&feed_secret_key(account_id))
            .map_err(|_| Error::auth("The Miniflux token is gone. Connect the server again."))?;
        let Secret::ApiKey { api_key } = secret else {
            return Err(Error::auth("The Miniflux token is gone. Connect the server again."));
        };
        Miniflux::new(&account.base_url, api_key)
    }
}

/// A data URL for an icon, with the type the bytes really are: Miniflux hands out PNG and ICO
/// (and occasionally SVG), and calling an ICO "png" makes every browser refuse to draw it.
fn data_url(bytes: &[u8]) -> String {
    let mime = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"\x00\x00\x01\x00") {
        "image/x-icon"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.starts_with(b"<svg") || bytes.windows(4).any(|w| w == b"<svg") {
        "image/svg+xml"
    } else {
        "image/png"
    };
    format!("data:{mime};base64,{}", base64(bytes))
}

/// Base64 for the icon data URLs (small PNGs, no dependency needed).
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Where a server's token is kept in the keychain.
fn feed_secret_key(account_id: &str) -> String {
    format!("feed:{account_id}")
}

/// What the settings page and the sidebar call a server: its host.
fn display_name(base_url: &str) -> String {
    base_url
        .split_once("://")
        .map(|(_, rest)| rest.trim_end_matches('/').to_string())
        .unwrap_or_else(|| base_url.to_string())
}

/// A new id for a feed account, in the shape the store uses.
fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
