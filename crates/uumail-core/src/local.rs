//! The device-local folder account (PC only).
//!
//! Local folders are not an IMAP/JMAP account: their data lives in the encrypted
//! vault on this device. In the store they occupy one reserved account row whose
//! id is [`LOCAL_ACCOUNT_ID`]. `Store::accounts()` hides it from all the normal
//! account loops (sync, push, calendars, contacts, …), so no code ever tries to
//! connect to it. The UI adds it explicitly via `Engine::list_accounts()`.

/// Reserved id of the local-folders pseudo-account.
pub const LOCAL_ACCOUNT_ID: &str = "__local__";

pub fn is_local(account_id: &str) -> bool {
    account_id == LOCAL_ACCOUNT_ID
}
