//! `uumail-vault` — an encrypted single-file container for UUMail's local folders.
//!
//! PC only. The container is one opaque file on disk; Maildir-like files and a
//! SQLite index live inside it as encrypted blocks, decrypted on demand in memory.

pub mod container;
pub mod crypto;
pub mod error;
pub mod header;
pub mod index_db;
pub mod migrate;
pub mod store;
pub use store::VaultStore;

pub use error::{Error, ErrorKind, Result};
