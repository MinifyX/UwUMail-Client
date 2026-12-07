//! Opens a database copy and reports what the feeds would show: proves a migration reached an
//! existing database, not only a fresh one.
use uumail_core::store::{FeedQuery, Store};

fn main() {
    let path = std::env::args().nth(1).expect("usage: check-feeds <uumail.db>");
    let store = Store::open(std::path::Path::new(&path)).expect("open");
    for account in store.feed_accounts().expect("accounts") {
        let entries = store.feed_entries(&account.id, &FeedQuery::default()).expect("entries");
        let resolved = entries.iter().filter(|entry| entry.resolved_url.is_some()).count();
        println!(
            "{} → {} articles ({} resolved), unread {}",
            account.name,
            entries.len(),
            resolved,
            store.feed_unread(&account.id).unwrap_or(-1)
        );
        for entry in entries.iter().take(2) {
            println!("   {} | {}", entry.title, entry.resolved_url.as_deref().unwrap_or(&entry.url));
        }
    }
}
