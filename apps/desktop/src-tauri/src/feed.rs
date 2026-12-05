//! Feeds: a Miniflux server keeps them; these commands are the thin page-to-engine edge.

use serde_json::Value;
use tauri::State;

use uumail_core::Engine;

use crate::CommandResult;

/// The Miniflux accounts this device reads from.
#[tauri::command]
pub fn feed_accounts(engine: State<'_, Engine>) -> CommandResult<Value> {
    engine.feed_accounts()
}

/// Connects a server: its address and an API token. The token goes to the keychain.
#[tauri::command]
pub async fn feed_add_account(engine: State<'_, Engine>, base_url: String, token: String) -> CommandResult<Value> {
    engine.feed_add_account(&base_url, &token).await
}

/// Renames the server in the app (the address stays).
#[tauri::command]
pub fn feed_rename_account(engine: State<'_, Engine>, account_id: String, name: String) -> CommandResult<()> {
    engine.feed_rename_account(&account_id, &name)
}

/// Forgets a server; nothing changes on it.
#[tauri::command]
pub fn feed_remove_account(engine: State<'_, Engine>, account_id: String) -> CommandResult<()> {
    engine.feed_remove_account(&account_id)
}

/// The sidebar: categories and feeds with their unread counts.
#[tauri::command]
pub fn feed_tree(engine: State<'_, Engine>, account_id: String) -> CommandResult<Value> {
    engine.feed_tree(&account_id)
}

/// Fetches the tree and what is new on the server.
#[tauri::command]
pub async fn feed_sync(engine: State<'_, Engine>, account_id: String) -> CommandResult<Value> {
    engine.feed_sync(&account_id).await
}

/// One page of articles, from this device.
#[tauri::command]
pub async fn feed_entries(engine: State<'_, Engine>, account_id: String, request: Value) -> CommandResult<Value> {
    engine.feed_entries(&account_id, &request).await
}

/// One article, with its body fetched on first read.
#[tauri::command]
pub async fn feed_open(engine: State<'_, Engine>, account_id: String, entry_id: i64) -> CommandResult<Value> {
    engine.feed_open(&account_id, entry_id).await
}

/// Marks articles read or unread, books or unbooks them.
#[tauri::command]
pub async fn feed_mark(
    engine: State<'_, Engine>,
    account_id: String,
    entry_ids: Vec<i64>,
    read: Option<bool>,
    starred: Option<bool>,
) -> CommandResult<()> {
    engine.feed_mark(&account_id, &entry_ids, read, starred).await
}

/// Marks a whole feed, a whole category or everything as read. Returns how many changed.
#[tauri::command]
pub async fn feed_mark_all(engine: State<'_, Engine>, account_id: String, scope: Value) -> CommandResult<usize> {
    engine.feed_mark_all(&account_id, &scope).await
}

/// A summary of one article, from this device's AI provider.
#[tauri::command]
pub async fn feed_assist_summary(
    engine: State<'_, Engine>,
    account_id: String,
    entry_id: i64,
    language: Option<String>,
) -> CommandResult<Value> {
    engine.feed_assist_summary(&account_id, entry_id, language.as_deref()).await
}

/// One article translated into another language, from this device's AI provider.
#[tauri::command]
pub async fn feed_assist_translate(
    engine: State<'_, Engine>,
    account_id: String,
    entry_id: i64,
    target_language: String,
) -> CommandResult<Value> {
    engine.feed_assist_translate(&account_id, entry_id, &target_language).await
}

/// Asks the server to fetch all feeds now.
#[tauri::command]
pub async fn feed_refresh(engine: State<'_, Engine>, account_id: String) -> CommandResult<()> {
    engine.feed_refresh(&account_id).await
}
