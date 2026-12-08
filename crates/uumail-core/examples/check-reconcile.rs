//! Shows what a reconcile would do to a real database: local unread before, then after the server
//! says "none of these are unread".
use uumail_core::store::{FeedQuery, FeedScope, Store};

fn main() {
    let path = std::env::args().nth(1).expect("usage: check-reconcile <uumail.db> [feed_id]");
    let feed: i64 = std::env::args().nth(2).and_then(|id| id.parse().ok()).unwrap_or(35);
    let store = Store::open(std::path::Path::new(&path)).expect("open");
    let Some(account) = store.feed_accounts().expect("accounts").into_iter().next() else { return };
    let before = store.local_unread(&account.id, FeedScope::Feed(feed)).expect("count");
    let sources = store.feed_sources_of(&account.id).expect("sources");
    let name = sources.iter().find(|source| source.id == feed).map(|source| source.title.clone());
    println!("feed {feed} ({:?}): local unread = {before}", name);
    let changed = store.reconcile_seen(&account.id, FeedScope::Feed(feed), &[]).expect("reconcile");
    let after = store.local_unread(&account.id, FeedScope::Feed(feed)).expect("count");
    println!("reconcile with an empty server set changed {changed} rows; local unread now = {after}");
    let rows =
        store.feed_entries(&account.id, &FeedQuery { feed_id: Some(feed), limit: 5, ..Default::default() }).unwrap();
    for row in rows.iter().take(3) {
        println!("   {} | seen={}", row.title, row.seen);
    }
}
