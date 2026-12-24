//! The UwUMail mail engine.
//!
//! Plain library without any UI or Tauri dependency: accounts and secrets,
//! server discovery, IMAP sync into a local SQLite store, SMTP sending and
//! full-text search.

pub mod assist;
pub mod attachments;
pub mod autoconfig;
pub mod birthdays;
pub mod calendar;
pub mod categories;
pub mod cloud;
pub mod contacts;
pub mod engine;
pub mod error;
pub mod folders;
pub mod image_size;
pub mod imap;
pub mod internal_only;
pub mod jmap;
pub mod jmap_backups;
pub mod jmap_masked;
pub mod jmap_mcp;
pub mod jmap_news;
pub mod jmap_prm;
pub mod jmap_profile;
pub mod jmap_push;
pub mod jmap_receipts;
pub mod jmap_scheduled;
pub mod jmap_settings;
pub mod jmap_shipments;
pub mod jmap_shipments_manual;
pub mod jmap_sieve;
pub mod jmap_signatures;
pub mod jmap_space;
pub mod jmap_spam;
pub mod jmap_sync;
pub mod jmap_uwudocs;
pub mod jmap_verification;
pub mod links;
pub mod mail_dates;
pub mod mail_images;
pub mod mailto;
pub mod mime;
pub mod model;
pub mod notify;
pub mod oauth;
pub mod ocr;
pub mod phishing;
pub mod pictures;
pub mod reports;
pub mod search_query;
pub mod secrets;
pub mod send_later;
pub mod settings_sync;
pub mod shared;
pub mod shipments;
pub mod sieve_rules;
pub mod smtp;
pub mod store;
pub mod tls;
pub mod tnef;
pub mod uwumail_login;
pub mod vacation;

pub use engine::{Engine, EngineOptions, SNOOZED_FOLDER, SnoozedMessage, UnsnoozeOutcome};
pub use error::{Error, ErrorCode, Result};
pub use ocr::TextRecognizer;
