//! Feeds, as a cache of what a Miniflux server says.
//!
//! Nothing here is authoritative: read marks, bookmarks and the weights of a feed live on the
//! server, and this table only remembers them so the reader can show a list before the server
//! answers, and so titles can be searched while offline. Deleting every row costs a sync, no more.

use rusqlite::{OptionalExtension, params, params_from_iter, types::Value};

use crate::feeds::{Category, Entry, Feed};
use crate::store::Store;
use crate::{Error, Result};

/// A Miniflux server this device reads from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedAccountRecord {
    pub id: String,
    /// "reader.example.org", what the sidebar shows.
    pub name: String,
    pub base_url: String,
    /// The server's user id, for "mark everything as read".
    pub user_id: Option<i64>,
    pub last_sync_at: Option<i64>,
    pub created_at: i64,
}

/// A category of the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedCategoryRecord {
    pub id: i64,
    pub title: String,
    pub unread: i64,
    pub feed_count: i64,
}

/// One subscription of the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedSourceRecord {
    pub id: i64,
    pub category_id: Option<i64>,
    pub title: String,
    pub site_url: Option<String>,
    pub feed_url: String,
    pub icon_id: Option<i64>,
    pub error: Option<String>,
    pub unread: i64,
    /// The feed's favicon as PNG bytes, once fetched.
    pub icon: Option<Vec<u8>>,
}

/// One article, as the list and the reader need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedEntryRecord {
    pub id: i64,
    pub feed_id: i64,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub published_at: i64,
    pub summary: String,
    /// `None` until the article has been read here once (the server sends it on demand).
    pub content_html: Option<String>,
    pub reading_time: i64,
    pub starred: bool,
    pub seen: bool,
    /// The feed's title, for the list.
    pub feed_title: String,
    /// The article's own address, when the feed carried a wrapper.
    pub resolved_url: Option<String>,
}

/// Which articles the reader asked for.
#[derive(Debug, Clone, Default)]
pub struct FeedQuery {
    /// Only unread (`Some(false)`), only read (`Some(true)`), or both.
    pub read: Option<bool>,
    pub starred: bool,
    pub feed_id: Option<i64>,
    pub category_id: Option<i64>,
    /// A search of the titles and summaries kept here.
    pub search: Option<String>,
    /// Newest first (the default) or oldest first.
    pub oldest_first: bool,
    /// Only articles older than this (published_at, id): the cursor for the next page, so paging
    /// costs the same however far down the list it goes.
    pub before: Option<(i64, i64)>,
    pub limit: usize,
    pub offset: usize,
}

impl Store {
    /// Remembers a server, replacing one with the same id.
    pub fn save_feed_account(&self, account: &FeedAccountRecord) -> Result<()> {
        self.conn().execute(
            "INSERT INTO feed_accounts (id, name, base_url, user_id, last_sync_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET name = ?2, base_url = ?3, user_id = ?4, last_sync_at = ?5",
            params![
                account.id,
                account.name,
                account.base_url,
                account.user_id,
                account.last_sync_at,
                account.created_at
            ],
        )?;
        Ok(())
    }

    pub fn feed_accounts(&self) -> Result<Vec<FeedAccountRecord>> {
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT id, name, base_url, user_id, last_sync_at, created_at FROM feed_accounts ORDER BY created_at",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(FeedAccountRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                base_url: row.get(2)?,
                user_id: row.get(3)?,
                last_sync_at: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn feed_account(&self, id: &str) -> Result<FeedAccountRecord> {
        self.feed_accounts()?
            .into_iter()
            .find(|account| account.id == id)
            .ok_or_else(|| Error::not_found("This Miniflux account is no longer set up."))
    }

    /// Gives a server the name the person picked; the address stays where it is.
    pub fn rename_feed_account(&self, id: &str, name: &str) -> Result<()> {
        self.conn().execute("UPDATE feed_accounts SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_feed_account(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM feed_accounts WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Replaces the categories and feeds of one server, and the unread counts that came with
    /// them. Articles are kept: a feed that is gone simply gets no new ones.
    pub fn save_feed_tree(&self, account_id: &str, categories: &[Category], feeds: &[Feed]) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM feed_categories WHERE account_id = ?1", [account_id])?;
        for category in categories {
            tx.execute(
                "INSERT INTO feed_categories (account_id, id, title, unread, feed_count)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![account_id, category.id, category.title, category.unread, category.feed_count],
            )?;
        }
        for feed in feeds {
            tx.execute(
                "INSERT INTO feeds (account_id, id, category_id, title, site_url, feed_url, icon_id, error, unread)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(account_id, id) DO UPDATE SET
                     category_id = ?3, title = ?4, site_url = ?5, feed_url = ?6,
                     icon_id = ?7, error = ?8, unread = ?9",
                params![
                    account_id,
                    feed.id,
                    feed.category_id,
                    feed.title,
                    feed.site_url,
                    feed.feed_url,
                    feed.icon_id,
                    feed.error,
                    feed.unread
                ],
            )?;
        }
        let known: Vec<i64> = feeds.iter().map(|feed| feed.id).collect();
        if !known.is_empty() {
            // A feed unsubscribed elsewhere: its articles go too, they can never come back.
            let placeholders = vec!["?"; known.len()].join(", ");
            let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
            values.extend(known.iter().map(|id| Value::Integer(*id)));
            tx.execute(
                &format!("DELETE FROM feed_entries WHERE account_id = ?1 AND feed_id NOT IN ({placeholders})"),
                params_from_iter(values),
            )?;
            self.forget_unlisted_feeds_in_fts(&tx, account_id, &known)?;
        }
        tx.execute("UPDATE feed_accounts SET last_sync_at = strftime('%s','now') WHERE id = ?1", [account_id])?;
        tx.commit()?;
        Ok(())
    }

    /// FTS rows are keyed by `feed_entries.rowid`, so removing an article means removing its row
    /// by the paths that are no longer there.
    fn forget_unlisted_feeds_in_fts(
        &self,
        tx: &rusqlite::Transaction<'_>,
        account_id: &str,
        feeds: &[i64],
    ) -> Result<()> {
        let placeholders = vec!["?"; feeds.len()].join(", ");
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        values.extend(feeds.iter().map(|id| Value::Integer(*id)));
        tx.execute(
            &format!(
                "DELETE FROM feed_entries_fts WHERE rowid NOT IN
                 (SELECT rowid FROM feed_entries WHERE account_id = ?1 AND feed_id IN ({placeholders}))"
            ),
            params_from_iter(values),
        )?;
        Ok(())
    }

    /// Adds or refreshes articles of one server. What the server says wins; the text kept here is
    /// left alone when the answer carries none (a list answer often does).
    pub fn save_feed_entries(&self, account_id: &str, entries: &[Entry]) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        // The search rows are written once for the whole batch: a hundred articles used to mean a
        // hundred small statements, which is where a page of a busy feed spent its time.
        let mut touched: Vec<i64> = Vec::with_capacity(entries.len());
        for entry in entries {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT rowid FROM feed_entries WHERE account_id = ?1 AND id = ?2",
                    params![account_id, entry.id],
                    |row| row.get(0),
                )
                .optional()?;
            let summary = summary_of(&entry.content);
            let content = (!entry.content.trim().is_empty()).then(|| entry.content.clone());
            match existing {
                Some(rowid) => {
                    tx.execute(
                        "UPDATE feed_entries SET feed_id = ?3, title = ?4, url = ?5, author = ?6,
                             published_at = ?7, summary = ?8, reading_time = ?9, starred = ?10, seen = ?11,
                             content_html = COALESCE(?12, content_html)
                         WHERE account_id = ?1 AND id = ?2",
                        params![
                            account_id,
                            entry.id,
                            entry.feed_id,
                            entry.title,
                            entry.url,
                            entry.author,
                            entry.published_at,
                            summary,
                            entry.reading_time,
                            entry.starred,
                            entry.read,
                            content
                        ],
                    )?;
                    touched.push(rowid);
                }
                None => {
                    tx.execute(
                        "INSERT INTO feed_entries (account_id, id, feed_id, title, url, author, published_at,
                             summary, content_html, reading_time, starred, seen)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                        params![
                            account_id,
                            entry.id,
                            entry.feed_id,
                            entry.title,
                            entry.url,
                            entry.author,
                            entry.published_at,
                            summary,
                            content,
                            entry.reading_time,
                            entry.starred,
                            entry.read
                        ],
                    )?;
                    touched.push(tx.last_insert_rowid());
                }
            }
        }
        if !touched.is_empty() {
            let marks = vec!["?"; touched.len()].join(", ");
            let mut values: Vec<Value> = touched.iter().map(|rowid| Value::Integer(*rowid)).collect();
            values.extend(touched.iter().map(|rowid| Value::Integer(*rowid)));
            tx.execute(
                &format!("DELETE FROM feed_entries_fts WHERE rowid IN ({marks})"),
                params_from_iter(values[..touched.len()].to_vec()),
            )?;
            tx.execute(
                &format!(
                    "INSERT INTO feed_entries_fts (rowid, title, summary, content)
                     SELECT rowid, title, summary, IFNULL(content_html, '') FROM feed_entries
                     WHERE rowid IN ({marks})"
                ),
                params_from_iter(values[touched.len()..].to_vec()),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The articles of one view, newest first.
    pub fn feed_entries(&self, account_id: &str, query: &FeedQuery) -> Result<Vec<FeedEntryRecord>> {
        let mut sql = String::from(
            "SELECT e.id, e.feed_id, e.title, e.url, e.author, e.published_at, e.summary,
                    e.content_html, e.reading_time, e.starred, e.seen, IFNULL(f.title, ''), e.resolved_url
             FROM feed_entries e LEFT JOIN feeds f ON f.account_id = e.account_id AND f.id = e.feed_id
             WHERE e.account_id = ?",
        );
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        if let Some(read) = query.read {
            sql.push_str(" AND e.seen = ?");
            values.push(Value::Integer(i64::from(read)));
        }
        if query.starred {
            sql.push_str(" AND e.starred = 1");
        }
        if let Some(feed) = query.feed_id {
            sql.push_str(" AND e.feed_id = ?");
            values.push(Value::Integer(feed));
        }
        if let Some(category) = query.category_id {
            sql.push_str(" AND e.feed_id IN (SELECT id FROM feeds WHERE account_id = ?1 AND category_id = ?)");
            values.push(Value::Integer(category));
        }
        if let Some((published, id)) = query.before {
            sql.push_str(" AND (e.published_at, e.id) < (?, ?)");
            values.push(Value::Integer(published));
            values.push(Value::Integer(id));
        }
        if let Some(search) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            if let Some(title) = search.strip_prefix("title:").map(str::trim) {
                sql.push_str(" AND e.title LIKE ? ESCAPE '\\'");
                values.push(Value::Text(like(title)));
            } else {
                sql.push_str(" AND e.rowid IN (SELECT rowid FROM feed_entries_fts WHERE feed_entries_fts MATCH ?)");
                values.push(Value::Text(fts_query(search)));
            }
        }
        sql.push_str(if query.oldest_first {
            " ORDER BY e.published_at ASC, e.id ASC LIMIT ? OFFSET ?"
        } else {
            " ORDER BY e.published_at DESC, e.id DESC LIMIT ? OFFSET ?"
        });
        let limit = if query.limit == 0 { 200 } else { query.limit.clamp(1, 500) };
        values.push(Value::Integer(i64::try_from(limit).unwrap_or(200)));
        values.push(Value::Integer(i64::try_from(query.offset).unwrap_or(0)));

        let conn = self.conn();
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), |row| {
            Ok(FeedEntryRecord {
                id: row.get(0)?,
                feed_id: row.get(1)?,
                title: row.get(2)?,
                url: row.get(3)?,
                author: row.get(4)?,
                published_at: row.get(5)?,
                summary: row.get(6)?,
                content_html: row.get(7)?,
                reading_time: row.get(8)?,
                starred: row.get(9)?,
                seen: row.get(10)?,
                feed_title: row.get(11)?,
                resolved_url: row.get(12)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// How many articles the view holds in all, for "12 of 340".
    pub fn feed_entries_total(&self, account_id: &str, query: &FeedQuery) -> Result<i64> {
        let mut sql = String::from("SELECT COUNT(*) FROM feed_entries e WHERE e.account_id = ?");
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        if let Some(read) = query.read {
            sql.push_str(" AND e.seen = ?");
            values.push(Value::Integer(i64::from(read)));
        }
        if query.starred {
            sql.push_str(" AND e.starred = 1");
        }
        if let Some(feed) = query.feed_id {
            sql.push_str(" AND e.feed_id = ?");
            values.push(Value::Integer(feed));
        }
        if let Some(category) = query.category_id {
            sql.push_str(" AND e.feed_id IN (SELECT id FROM feeds WHERE account_id = ?1 AND category_id = ?)");
            values.push(Value::Integer(category));
        }
        if let Some(search) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            if let Some(title) = search.strip_prefix("title:").map(str::trim) {
                sql.push_str(" AND e.title LIKE ? ESCAPE '\\'");
                values.push(Value::Text(like(title)));
            } else {
                sql.push_str(" AND e.rowid IN (SELECT rowid FROM feed_entries_fts WHERE feed_entries_fts MATCH ?)");
                values.push(Value::Text(fts_query(search)));
            }
        }
        let conn = self.conn();
        Ok(conn.query_row(&sql, params_from_iter(values), |row| row.get(0))?)
    }

    pub fn feed_entry(&self, account_id: &str, id: i64) -> Result<Option<FeedEntryRecord>> {
        self.feed_entries(account_id, &FeedQuery { limit: 1, ..Default::default() })?
            .into_iter()
            .find(|entry| entry.id == id)
            .map(Some)
            .ok_or(())
            .or_else(|_| {
                self.conn()
                    .query_row(
                        "SELECT e.id, e.feed_id, e.title, e.url, e.author, e.published_at, e.summary,
                                e.content_html, e.reading_time, e.starred, e.seen, IFNULL(f.title, ''), e.resolved_url
                         FROM feed_entries e LEFT JOIN feeds f ON f.account_id = e.account_id AND f.id = e.feed_id
                         WHERE e.account_id = ?1 AND e.id = ?2",
                        params![account_id, id],
                        |row| {
                            Ok(FeedEntryRecord {
                                id: row.get(0)?,
                                feed_id: row.get(1)?,
                                title: row.get(2)?,
                                url: row.get(3)?,
                                author: row.get(4)?,
                                published_at: row.get(5)?,
                                summary: row.get(6)?,
                                content_html: row.get(7)?,
                                reading_time: row.get(8)?,
                                starred: row.get(9)?,
                                seen: row.get(10)?,
                                feed_title: row.get(11)?,
                                resolved_url: row.get(12)?,
                            })
                        },
                    )
                    .optional()
                    .map_err(Error::from)
            })
    }

    /// Keeps an article's cleaned text, so reading it again needs no server.
    pub fn set_feed_entry_content(&self, account_id: &str, id: i64, content_html: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE feed_entries SET content_html = ?3 WHERE account_id = ?1 AND id = ?2",
            params![account_id, id, content_html],
        )?;
        let rowid: Option<i64> = self
            .conn()
            .query_row(
                "SELECT rowid FROM feed_entries WHERE account_id = ?1 AND id = ?2",
                params![account_id, id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(rowid) = rowid {
            let title: String =
                self.conn().query_row("SELECT title FROM feed_entries WHERE rowid = ?1", [rowid], |row| row.get(0))?;
            let summary: String =
                self.conn()
                    .query_row("SELECT summary FROM feed_entries WHERE rowid = ?1", [rowid], |row| row.get(0))?;
            self.conn().execute("DELETE FROM feed_entries_fts WHERE rowid = ?1", [rowid])?;
            self.conn().execute(
                "INSERT INTO feed_entries_fts (rowid, title, summary, content) VALUES (?1, ?2, ?3, ?4)",
                params![rowid, title, summary, content_html],
            )?;
        }
        Ok(())
    }

    /// Marks articles read or unread, and books or unbooks them.
    pub fn set_feed_entries_read(&self, account_id: &str, ids: &[i64], read: bool) -> Result<()> {
        let conn = self.conn();
        for id in ids {
            // Only a real change moves the feed's count, and only by one: the server's counters
            // are the truth, and a mail that is already where it is asked to be changes nothing.
            let was_unread: Option<bool> = conn
                .query_row(
                    "SELECT seen = 0 FROM feed_entries WHERE account_id = ?1 AND id = ?2",
                    params![account_id, id],
                    |row| row.get(0),
                )
                .optional()?;
            conn.execute(
                "UPDATE feed_entries SET seen = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, id, read],
            )?;
            if let Some(was_unread) = was_unread.filter(|was| *was == read) {
                let step = if was_unread { -1 } else { 1 };
                conn.execute(
                    "UPDATE feeds SET unread = MAX(0, unread + ?3)
                     WHERE account_id = ?1 AND id = (SELECT feed_id FROM feed_entries WHERE account_id = ?1 AND id = ?2)",
                    params![account_id, id, step],
                )?;
            }
        }
        self.sum_categories(&conn, account_id)?;
        Ok(())
    }

    pub fn set_feed_entries_starred(&self, account_id: &str, ids: &[i64], starred: bool) -> Result<()> {
        for id in ids {
            self.conn().execute(
                "UPDATE feed_entries SET starred = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, id, starred],
            )?;
        }
        Ok(())
    }

    /// Everything of a feed, a category or the whole account, read.
    pub fn mark_feed_entries_read(&self, account_id: &str, scope: MarkScope) -> Result<usize> {
        let conn = self.conn();
        // The server's counters are the truth, so a feed's number steps down by what was unread
        // here. Only the newest page per feed is cached, so a feed can keep a larger number on the
        // server; the next sync brings it.
        let step_down = |restriction: &str, values: &[Value]| -> Result<()> {
            let mut params: Vec<Value> = vec![Value::Text(account_id.to_string())];
            params.extend_from_slice(values);
            conn.execute(
                &format!(
                    "UPDATE feeds SET unread = MAX(0, unread - (
                         SELECT COUNT(*) FROM feed_entries e
                         WHERE e.account_id = feeds.account_id AND e.feed_id = feeds.id AND e.seen = 0
                     )) WHERE account_id = ?1{restriction}"
                ),
                params_from_iter(params),
            )?;
            Ok(())
        };
        let changed = match scope {
            MarkScope::Feed(feed) => {
                step_down(" AND id = ?2", &[Value::Integer(feed)])?;
                conn.execute(
                    "UPDATE feed_entries SET seen = 1 WHERE account_id = ?1 AND feed_id = ?2 AND seen = 0",
                    params![account_id, feed],
                )?
            }
            MarkScope::Category(category) => {
                step_down(" AND category_id = ?2", &[Value::Integer(category)])?;
                conn.execute(
                    "UPDATE feed_entries SET seen = 1 WHERE account_id = ?1 AND seen = 0
                     AND feed_id IN (SELECT id FROM feeds WHERE account_id = ?1 AND category_id = ?2)",
                    params![account_id, category],
                )?
            }
            MarkScope::All => {
                step_down("", &[])?;
                conn.execute("UPDATE feed_entries SET seen = 1 WHERE account_id = ?1 AND seen = 0", [account_id])?
            }
        };
        self.sum_categories(&conn, account_id)?;
        Ok(changed)
    }

    /// Feeds whose favicon should be looked at: never fetched, or fetched longer ago than
    /// `max_age_seconds`. Icons still missing come first, so a fresh list fills up in one sync.
    pub fn feed_icons_due(&self, account_id: &str, max_age_seconds: i64) -> Result<Vec<(i64, i64)>> {
        let now = chrono::Utc::now().timestamp();
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT id, icon_id FROM feeds
             WHERE account_id = ?1 AND icon_id IS NOT NULL
               AND (icon_checked_at IS NULL OR icon_checked_at < ?2)
             ORDER BY (icon IS NULL) DESC, unread DESC",
        )?;
        let rows =
            statement.query_map(params![account_id, now - max_age_seconds], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Stores a feed's favicon and when it was fetched; `None` keeps the old icon (the server has
    /// none to offer right now) but still marks the check.
    pub fn set_feed_icon(&self, account_id: &str, feed_id: i64, icon: Option<&[u8]>) -> Result<()> {
        let now = chrono::Utc::now().timestamp();
        match icon {
            Some(bytes) => self.conn().execute(
                "UPDATE feeds SET icon = ?3, icon_checked_at = ?4 WHERE account_id = ?1 AND id = ?2",
                params![account_id, feed_id, bytes, now],
            )?,
            None => self.conn().execute(
                "UPDATE feeds SET icon_checked_at = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, feed_id, now],
            )?,
        };
        Ok(())
    }

    /// Drops rows the server no longer has, with their search entries.
    pub fn delete_feed_entries(&self, account_id: &str, ids: &[i64]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let conn = self.conn();
        let marks = vec!["?"; ids.len()].join(", ");
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        values.extend(ids.iter().map(|id| Value::Integer(*id)));
        conn.execute(
            &format!("DELETE FROM feed_entries WHERE account_id = ? AND id IN ({marks})"),
            params_from_iter(values.clone()),
        )?;
        conn.execute(
            "DELETE FROM feed_entries_fts WHERE rowid NOT IN (SELECT rowid FROM feed_entries WHERE account_id = ?1)",
            params_from_iter(vec![Value::Text(account_id.to_string())]),
        )?;
        Ok(())
    }

    /// Keeps the article's real address, so it is looked up once.
    pub fn set_feed_entry_resolved_url(&self, account_id: &str, id: i64, url: Option<&str>) -> Result<()> {
        self.conn().execute(
            "UPDATE feed_entries SET resolved_url = ?3, resolve_tried = 1 WHERE account_id = ?1 AND id = ?2",
            params![account_id, id, url],
        )?;
        Ok(())
    }

    /// Articles of one page whose address is still a wrapper, with whether a look-up was tried.
    pub fn feed_entries_to_resolve(&self, account_id: &str, ids: &[i64]) -> Result<Vec<(i64, String)>> {
        let mut out = Vec::new();
        let conn = self.conn();
        for id in ids {
            let row: Option<(String, i64)> = conn
                .query_row(
                    "SELECT url, resolve_tried FROM feed_entries WHERE account_id = ?1 AND id = ?2",
                    params![account_id, id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((url, tried)) = row
                && tried == 0
            {
                out.push((*id, url));
            }
        }
        Ok(out)
    }

    /// The largest article id this device knows, for the sync cursor.
    pub fn newest_feed_entry_id(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row("SELECT MAX(id) FROM feed_entries WHERE account_id = ?1", [account_id], |row| row.get(0))?)
    }

    /// How many cached articles of a scope this device still calls unread.
    pub fn local_unread(&self, account_id: &str, scope: FeedScope) -> Result<i64> {
        let conn = self.conn();
        let (restriction, value) = match scope {
            FeedScope::All => ("", None),
            FeedScope::Feed(feed) => (" AND feed_id = ?2", Some(feed)),
            FeedScope::Category(category) => {
                (" AND feed_id IN (SELECT id FROM feeds WHERE account_id = ?1 AND category_id = ?2)", Some(category))
            }
        };
        let sql = format!("SELECT COUNT(*) FROM feed_entries WHERE account_id = ?1 AND seen = 0{restriction}");
        Ok(match value {
            Some(value) => conn.query_row(&sql, params![account_id, value], |row| row.get(0))?,
            None => conn.query_row(&sql, params![account_id], |row| row.get(0))?,
        })
    }

    /// Puts the local read marks right against the ids the server still calls unread: everything
    /// in the scope outside that set is read, everything inside it is unread.
    pub fn reconcile_seen(&self, account_id: &str, scope: FeedScope, unread: &[i64]) -> Result<usize> {
        let conn = self.conn();
        let mut changed = 0;
        // `?` placeholders throughout, in the order they appear: account, the scope's own value,
        // then the ids. Mixing numbered and anonymous placeholders is how the first version broke.
        let restriction = match scope {
            FeedScope::All => "",
            FeedScope::Feed(_) => " AND feed_id = ?",
            FeedScope::Category(_) => {
                " AND feed_id IN (SELECT id FROM feeds WHERE account_id = ?1 AND category_id = ?)"
            }
        };
        let scope_value = match scope {
            FeedScope::All => None,
            FeedScope::Feed(feed) => Some(feed),
            FeedScope::Category(category) => Some(category),
        };
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        if let Some(value) = scope_value {
            values.push(Value::Integer(value));
        }
        let in_list = |ids: &[i64]| {
            let marks = vec!["?"; ids.len()].join(", ");
            (marks, ids.iter().map(|id| Value::Integer(*id)).collect::<Vec<_>>())
        };

        // Read on the server: grey the rows here.
        let (marks, ids) = in_list(unread);
        let sql = if unread.is_empty() {
            format!("UPDATE feed_entries SET seen = 1 WHERE account_id = ?1 AND seen = 0{restriction}")
        } else {
            format!(
                "UPDATE feed_entries SET seen = 1 WHERE account_id = ?1 AND seen = 0{restriction} AND id NOT IN ({marks})"
            )
        };
        let mut bound = values.clone();
        bound.extend(ids);
        changed += conn.execute(&sql, params_from_iter(bound))?;

        // Unread on the server again (marked unread elsewhere): take the dots back.
        if !unread.is_empty() {
            let (marks, ids) = in_list(unread);
            let sql = format!(
                "UPDATE feed_entries SET seen = 0 WHERE account_id = ?1 AND seen = 1{restriction} AND id IN ({marks})"
            );
            let mut bound = values;
            bound.extend(ids);
            changed += conn.execute(&sql, params_from_iter(bound))?;
        }
        Ok(changed)
    }

    /// The same for bookmarks: the server's list is the truth, so the local one follows it.
    pub fn reconcile_starred(&self, account_id: &str, starred: &[i64]) -> Result<usize> {
        let conn = self.conn();
        let mut changed = 0;
        if starred.is_empty() {
            changed += conn
                .execute("UPDATE feed_entries SET starred = 0 WHERE account_id = ?1 AND starred = 1", [account_id])?;
            return Ok(changed);
        }
        let marks = vec!["?"; starred.len()].join(", ");
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        values.extend(starred.iter().map(|id| Value::Integer(*id)));
        changed += conn.execute(
            &format!("UPDATE feed_entries SET starred = 1 WHERE account_id = ?1 AND starred = 0 AND id IN ({marks})"),
            params_from_iter(values.clone()),
        )?;
        changed += conn.execute(
            &format!(
                "UPDATE feed_entries SET starred = 0 WHERE account_id = ?1 AND starred = 1 AND id NOT IN ({marks})"
            ),
            params_from_iter(values),
        )?;
        Ok(changed)
    }

    /// Removes feeds the server no longer lists, with their articles: a subscription cancelled
    /// elsewhere must not linger in the sidebar.
    pub fn delete_feeds_missing(&self, account_id: &str, keep: &[i64]) -> Result<usize> {
        let conn = self.conn();
        let sql = if keep.is_empty() {
            "DELETE FROM feeds WHERE account_id = ?1".to_string()
        } else {
            let marks = vec!["?"; keep.len()].join(", ");
            format!("DELETE FROM feeds WHERE account_id = ?1 AND id NOT IN ({marks})")
        };
        let mut values: Vec<Value> = vec![Value::Text(account_id.to_string())];
        values.extend(keep.iter().map(|id| Value::Integer(*id)));
        conn.execute(&sql, params_from_iter(values.clone()))?;
        // their articles go too: the feeds row is gone, the entries must not stay as orphans
        let sql = if keep.is_empty() {
            "DELETE FROM feed_entries WHERE account_id = ?1".to_string()
        } else {
            let marks = vec!["?"; keep.len()].join(", ");
            format!("DELETE FROM feed_entries WHERE account_id = ?1 AND feed_id NOT IN ({marks})")
        };
        Ok(conn.execute(&sql, params_from_iter(values))?)
    }

    /// How many bookmarked articles the device holds, for the collection's heading.
    pub fn starred_count(&self, account_id: &str) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT COUNT(*) FROM feed_entries WHERE account_id = ?1 AND starred = 1",
            [account_id],
            |row| row.get(0),
        )?)
    }

    /// Replaces the feeds' unread counts with the server's, then sums the categories again.
    pub fn set_feed_unread_counts(&self, account_id: &str, counts: &[(i64, i64)]) -> Result<()> {
        let conn = self.conn();
        for (feed, unread) in counts {
            conn.execute(
                "UPDATE feeds SET unread = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, feed, unread],
            )?;
        }
        self.sum_categories(&conn, account_id)
    }

    /// The categories' counts as the sum of their feeds'.
    fn sum_categories(&self, conn: &rusqlite::Connection, account_id: &str) -> Result<()> {
        conn.execute(
            "UPDATE feed_categories SET unread = (
                 SELECT IFNULL(SUM(unread), 0) FROM feeds
                 WHERE feeds.account_id = feed_categories.account_id AND feeds.category_id = feed_categories.id
             ) WHERE account_id = ?1",
            [account_id],
        )?;
        Ok(())
    }

    /// The counts from the server replace what is here; used after a sync or a count fetch.
    pub fn recount_feeds(&self, account_id: &str) -> Result<()> {
        let conn = self.conn();
        self.sum_categories(&conn, account_id)
    }

    /// The unread count of the whole account, for the sidebar badge.
    pub fn feed_unread(&self, account_id: &str) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT IFNULL(SUM(unread), 0) FROM feeds WHERE account_id = ?1",
            [account_id],
            |row| row.get(0),
        )?)
    }

    pub fn feed_categories_of(&self, account_id: &str) -> Result<Vec<FeedCategoryRecord>> {
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT id, title, unread, feed_count FROM feed_categories WHERE account_id = ?1 ORDER BY title COLLATE NOCASE",
        )?;
        let rows = statement.query_map([account_id], |row| {
            Ok(FeedCategoryRecord { id: row.get(0)?, title: row.get(1)?, unread: row.get(2)?, feed_count: row.get(3)? })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn feed_sources_of(&self, account_id: &str) -> Result<Vec<FeedSourceRecord>> {
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT id, category_id, title, site_url, feed_url, icon_id, error, unread, icon
             FROM feeds WHERE account_id = ?1 ORDER BY title COLLATE NOCASE",
        )?;
        let rows = statement.query_map([account_id], |row| {
            Ok(FeedSourceRecord {
                id: row.get(0)?,
                category_id: row.get(1)?,
                title: row.get(2)?,
                site_url: row.get(3)?,
                feed_url: row.get(4)?,
                icon_id: row.get(5)?,
                error: row.get(6)?,
                unread: row.get(7)?,
                icon: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }
}

/// Which articles a reconcile covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedScope {
    All,
    Feed(i64),
    Category(i64),
}

/// What "mark everything as read" covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkScope {
    Feed(i64),
    Category(i64),
    All,
}

/// A plain summary from an article's HTML: tags stripped, spaces collapsed, cut to two lines.
fn summary_of(html: &str) -> String {
    let mut text = String::with_capacity(html.len().min(2000));
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            character if !in_tag => text.push(character),
            _ => {}
        }
    }
    let unescaped = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let collapsed = unescaped.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(400).collect()
}

/// `LIKE` wants its wildcards escaped, and a search for `50%` means the text "50%".
fn like(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped}%")
}

/// A user's words as an FTS5 query: each word quoted, so punctuation can't break the match.
fn fts_query(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{}\"", word.replace('"', "")))
        .collect();
    if words.is_empty() { "\"\"".to_string() } else { words.join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::{Category, Entry, Feed};

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    fn account(store: &Store) {
        store
            .save_feed_account(&FeedAccountRecord {
                id: "f1".into(),
                name: "reader.example.org".into(),
                base_url: "https://reader.example.org".into(),
                user_id: Some(3),
                last_sync_at: None,
                created_at: 1,
            })
            .unwrap();
    }

    fn entry(id: i64, feed: i64, title: &str, day: i64, read: bool) -> Entry {
        Entry {
            id,
            feed_id: feed,
            title: title.into(),
            url: format!("https://example.org/{id}"),
            author: None,
            published_at: day,
            content: format!("<p>{title} body</p>"),
            reading_time: 2,
            starred: false,
            read,
        }
    }

    #[test]
    fn the_tree_and_its_articles_come_back_newest_first() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[Category { id: 1, title: "Tech".into(), unread: 2, feed_count: 1 }],
                &[Feed {
                    id: 7,
                    title: "Ars".into(),
                    feed_url: "https://ars/feed".into(),
                    site_url: None,
                    category_id: Some(1),
                    icon_id: None,
                    error: None,
                    unread: 2,
                }],
            )
            .unwrap();
        store.save_feed_entries("f1", &[entry(1, 7, "Older", 100, true), entry(2, 7, "Newer", 200, false)]).unwrap();

        let entries = store.feed_entries("f1", &FeedQuery::default()).unwrap();
        assert_eq!(entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Newer", "Older"]);
        assert_eq!(entries[0].feed_title, "Ars");
        assert_eq!(entries[0].summary, "Newer body");

        // The server counts the unread ones; marks made here step that number down by one each.
        assert_eq!(store.feed_unread("f1").unwrap(), 2, "as the server counted it");
        store.set_feed_entries_read("f1", &[2], true).unwrap();
        assert_eq!(store.feed_unread("f1").unwrap(), 1);
        assert_eq!(store.feed_sources_of("f1").unwrap()[0].unread, 1);
        assert_eq!(store.feed_categories_of("f1").unwrap()[0].unread, 1);
    }

    #[test]
    fn a_view_shows_only_what_was_asked_for() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[
                    Category { id: 1, title: "Tech".into(), unread: 0, feed_count: 1 },
                    Category { id: 2, title: "Design".into(), unread: 0, feed_count: 1 },
                ],
                &[
                    Feed {
                        id: 7,
                        title: "Ars".into(),
                        feed_url: "a".into(),
                        site_url: None,
                        category_id: Some(1),
                        icon_id: None,
                        error: None,
                        unread: 0,
                    },
                    Feed {
                        id: 8,
                        title: "Smash".into(),
                        feed_url: "b".into(),
                        site_url: None,
                        category_id: Some(2),
                        icon_id: None,
                        error: None,
                        unread: 0,
                    },
                ],
            )
            .unwrap();
        store.save_feed_entries("f1", &[entry(1, 7, "Kernel", 100, false), entry(2, 8, "Fonts", 200, true)]).unwrap();

        let unread = store.feed_entries("f1", &FeedQuery { read: Some(false), ..Default::default() }).unwrap();
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].title, "Kernel");

        let design = store.feed_entries("f1", &FeedQuery { category_id: Some(2), ..Default::default() }).unwrap();
        assert_eq!(design.len(), 1);
        assert_eq!(design[0].title, "Fonts");

        let by_feed = store.feed_entries("f1", &FeedQuery { feed_id: Some(7), ..Default::default() }).unwrap();
        assert_eq!(by_feed.len(), 1);

        assert!(store.feed_entries("f1", &FeedQuery { read: Some(true), ..Default::default() }).unwrap()[0].seen);
    }

    #[test]
    fn the_local_read_marks_follow_the_servers_unread_set() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[],
                &[
                    Feed {
                        id: 7,
                        title: "Ars".into(),
                        feed_url: "a".into(),
                        site_url: None,
                        category_id: None,
                        icon_id: None,
                        error: None,
                        unread: 0,
                    },
                    Feed {
                        id: 8,
                        title: "LWN".into(),
                        feed_url: "b".into(),
                        site_url: None,
                        category_id: None,
                        icon_id: None,
                        error: None,
                        unread: 0,
                    },
                ],
            )
            .unwrap();
        store
            .save_feed_entries(
                "f1",
                &[entry(1, 7, "One", 100, false), entry(2, 7, "Two", 200, false), entry(3, 8, "Three", 300, false)],
            )
            .unwrap();

        // The server says only article 2 is unread in that feed: the other row there is read.
        let changed = store.reconcile_seen("f1", FeedScope::Feed(7), &[2]).unwrap();
        assert_eq!(changed, 1, "one row turned read");
        let entries = store.feed_entries("f1", &FeedQuery { feed_id: Some(7), ..Default::default() }).unwrap();
        assert!(entries.iter().find(|e| e.id == 1).unwrap().seen, "read elsewhere");
        assert!(!entries.iter().find(|e| e.id == 2).unwrap().seen, "still unread");
        // Another feed is not touched by a reconcile of this one.
        assert!(!store.feed_entries("f1", &FeedQuery { feed_id: Some(8), ..Default::default() }).unwrap()[0].seen);

        // Marked unread again elsewhere: the dot comes back.
        store.set_feed_entries_read("f1", &[1], true).unwrap();
        store.reconcile_seen("f1", FeedScope::Feed(7), &[1, 2]).unwrap();
        assert!(!store.feed_entries("f1", &FeedQuery { feed_id: Some(7), ..Default::default() }).unwrap()[0].seen);
    }

    #[test]
    fn the_list_can_be_ordered_the_other_way_round() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[],
                &[Feed {
                    id: 7,
                    title: "Ars".into(),
                    feed_url: "a".into(),
                    site_url: None,
                    category_id: None,
                    icon_id: None,
                    error: None,
                    unread: 0,
                }],
            )
            .unwrap();
        store.save_feed_entries("f1", &[entry(1, 7, "Older", 100, true), entry(2, 7, "Newer", 200, true)]).unwrap();
        let newest = store.feed_entries("f1", &FeedQuery::default()).unwrap();
        assert_eq!(newest[0].title, "Newer");
        let oldest = store.feed_entries("f1", &FeedQuery { oldest_first: true, ..Default::default() }).unwrap();
        assert_eq!(oldest[0].title, "Older");
    }

    #[test]
    fn titles_and_bodies_are_searchable() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[],
                &[Feed {
                    id: 7,
                    title: "Ars".into(),
                    feed_url: "a".into(),
                    site_url: None,
                    category_id: None,
                    icon_id: None,
                    error: None,
                    unread: 0,
                }],
            )
            .unwrap();
        store
            .save_feed_entries("f1", &[entry(1, 7, "Kernel 6.19", 100, false), entry(2, 7, "Font pairing", 200, false)])
            .unwrap();

        let by_title =
            store.feed_entries("f1", &FeedQuery { search: Some("title:kernel".into()), ..Default::default() }).unwrap();
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].id, 1);
        // Only the title is searched with the prefix; the body text below is not in it.
        assert!(
            store
                .feed_entries("f1", &FeedQuery { search: Some("title:body".into()), ..Default::default() })
                .unwrap()
                .is_empty()
        );

        let full =
            store.feed_entries("f1", &FeedQuery { search: Some("pairing".into()), ..Default::default() }).unwrap();
        assert_eq!(full.len(), 1, "the body was found");
        // Several words mean all of them, as a reader expects of a search box.
        let both =
            store.feed_entries("f1", &FeedQuery { search: Some("font pairing".into()), ..Default::default() }).unwrap();
        assert_eq!(both.len(), 1);
        let missing = store
            .feed_entries("f1", &FeedQuery { search: Some("pairing zebra".into()), ..Default::default() })
            .unwrap();
        assert!(missing.is_empty());
        // Punctuation a person types must not break the match: this asks, and answers nothing.
        let punctuation = store
            .feed_entries("f1", &FeedQuery { search: Some("(pairing & co)*".into()), ..Default::default() })
            .unwrap();
        assert!(punctuation.len() <= 1);
    }

    #[test]
    fn marking_a_feed_or_a_category_read_sets_every_article() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[Category { id: 1, title: "Tech".into(), unread: 3, feed_count: 2 }],
                &[
                    Feed {
                        id: 7,
                        title: "Ars".into(),
                        feed_url: "a".into(),
                        site_url: None,
                        category_id: Some(1),
                        icon_id: None,
                        error: None,
                        unread: 2,
                    },
                    Feed {
                        id: 8,
                        title: "LWN".into(),
                        feed_url: "b".into(),
                        site_url: None,
                        category_id: Some(1),
                        icon_id: None,
                        error: None,
                        unread: 1,
                    },
                ],
            )
            .unwrap();
        store
            .save_feed_entries(
                "f1",
                &[entry(1, 7, "One", 100, false), entry(2, 7, "Two", 200, false), entry(3, 8, "Three", 300, false)],
            )
            .unwrap();

        assert_eq!(store.mark_feed_entries_read("f1", MarkScope::Feed(7)).unwrap(), 2);
        assert_eq!(store.feed_unread("f1").unwrap(), 1);
        assert_eq!(store.mark_feed_entries_read("f1", MarkScope::Category(1)).unwrap(), 1);
        assert_eq!(store.feed_unread("f1").unwrap(), 0);
    }

    #[test]
    fn a_feed_that_is_gone_takes_its_articles_with_it() {
        let store = store();
        account(&store);
        let feed = |id: i64, title: &str| Feed {
            id,
            title: title.into(),
            feed_url: "x".into(),
            site_url: None,
            category_id: None,
            icon_id: None,
            error: None,
            unread: 0,
        };
        store.save_feed_tree("f1", &[], &[feed(7, "Ars"), feed(8, "LWN")]).unwrap();
        store.save_feed_entries("f1", &[entry(1, 7, "One", 100, false), entry(2, 8, "Two", 200, false)]).unwrap();
        assert_eq!(store.feed_entries("f1", &FeedQuery::default()).unwrap().len(), 2);

        store.save_feed_tree("f1", &[], &[feed(7, "Ars")]).unwrap();
        let left = store.feed_entries("f1", &FeedQuery::default()).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].title, "One");
        // And its text is gone from the search too.
        assert!(
            store
                .feed_entries("f1", &FeedQuery { search: Some("Two".into()), ..Default::default() })
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_list_answer_keeps_the_text_fetched_earlier() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[],
                &[Feed {
                    id: 7,
                    title: "Ars".into(),
                    feed_url: "a".into(),
                    site_url: None,
                    category_id: None,
                    icon_id: None,
                    error: None,
                    unread: 0,
                }],
            )
            .unwrap();
        store.save_feed_entries("f1", &[entry(1, 7, "One", 100, false)]).unwrap();
        store.set_feed_entry_content("f1", 1, "<p>the whole story</p>").unwrap();

        // The list later comes back with a truncated content: what was read stays.
        let mut again = entry(1, 7, "One", 100, true);
        again.content = String::new();
        store.save_feed_entries("f1", &[again]).unwrap();
        let entry_now = store.feed_entry("f1", 1).unwrap().unwrap();
        assert_eq!(entry_now.content_html.as_deref(), Some("<p>the whole story</p>"));
        assert!(entry_now.seen, "the server's read mark still lands");
    }

    #[test]
    fn bookmarking_survives_and_is_listed() {
        let store = store();
        account(&store);
        store
            .save_feed_tree(
                "f1",
                &[],
                &[Feed {
                    id: 7,
                    title: "Ars".into(),
                    feed_url: "a".into(),
                    site_url: None,
                    category_id: None,
                    icon_id: None,
                    error: None,
                    unread: 0,
                }],
            )
            .unwrap();
        store.save_feed_entries("f1", &[entry(1, 7, "One", 100, false), entry(2, 7, "Two", 200, false)]).unwrap();
        store.set_feed_entries_starred("f1", &[2], true).unwrap();
        let starred = store.feed_entries("f1", &FeedQuery { starred: true, ..Default::default() }).unwrap();
        assert_eq!(starred.len(), 1);
        assert_eq!(starred[0].title, "Two");
    }
}
