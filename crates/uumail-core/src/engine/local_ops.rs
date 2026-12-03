//! Local folders (PC only): the encrypted vault's engine-side API.
//!
//! The vault is the source of truth for local mail. Metadata is mirrored into the
//! main store's `messages` table (under the reserved `__local__` account) so the
//! existing list/search/thread UI works unchanged; raw bytes stay in the vault.
//! The vault's own index DB is a portable copy from which the mirror can be rebuilt.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use serde::Deserialize;

use crate::error::{Error, ErrorCode, Result};
use crate::mime;
use crate::model::{Folder, FolderRole, MessageFlags};
use crate::{local, store::FolderInfo};

use super::Engine;

/// One line of the CLI migration manifest (`uumail-vault-cli migrate --manifest`).
#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct MigrationEntry {
    pub local_id: String,
    pub raw_block: u64,
    pub folder: String,
    pub subject: String,
    pub sender: String,
    pub date: i64,
    pub message_id: String,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
}

impl Engine {
    /// Where a local message's raw file lives: one directory per folder, so uids in
    /// different folders can't overwrite each other's .eml.
    pub(crate) fn local_mail_file(&self, folder_id: &str, uid: u32) -> PathBuf {
        self.inner.local_mail_dir.join(folder_id).join(format!("{uid}.eml"))
    }

    pub fn local_vault_path(&self) -> PathBuf {
        self.inner.vault_path.clone()
    }

    pub fn local_vault_ready(&self) -> bool {
        self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Whether local folders are usable: either the free plain store is on or the vault is unlocked.
    pub fn local_folders_ready(&self) -> bool {
        self.inner.local_plain.load(Ordering::Relaxed) || self.local_vault_ready()
    }

    /// Enable the FREE local folders (no license, no password). Raw mail is stored as
    /// one .eml per message under data_dir/local-mail; flags live in the main store.
    /// Safe to call repeatedly. Once enabled, encryption can be added later via setup_local_vault.
    pub fn setup_plain_local_folders(&self) -> Result<()> {
        std::fs::create_dir_all(&self.inner.local_mail_dir)
            .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
        self.inner.store.ensure_local_account()?;
        let acc = local::LOCAL_ACCOUNT_ID;
        for (path_name, role) in [
            ("INBOX", Some(FolderRole::Inbox)),
            ("Sent", Some(FolderRole::Sent)),
            ("Drafts", Some(FolderRole::Drafts)),
            ("Trash", Some(FolderRole::Trash)),
            ("Junk", Some(FolderRole::Junk)),
        ] {
            self.inner.store.upsert_folder(
                acc,
                &FolderInfo {
                    path: path_name,
                    name: path_name,
                    role,
                    delimiter: None,
                    selectable: true,
                    parent_ref: None,
                },
            )?;
        }
        self.inner.local_plain.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Create the local vault, gated by a signed license. Also ensures the reserved
    /// local account and its default folders exist in the main store.
    pub fn setup_local_vault(
        &self,
        password: &[u8],
        license: &[u8],
        public_key: &[u8; 32],
        machine_id: Option<&str>,
        now: i64,
    ) -> Result<()> {
        if self.local_vault_ready() {
            return Err(Error::new(ErrorCode::InvalidInput, "The local vault is already unlocked."));
        }
        let path = self.inner.vault_path.clone();
        let store = uumail_vault::VaultStore::create(&path, password, license, public_key, machine_id, now)
            .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;

        // Install the store first so the folder loop can write into its index.
        {
            let mut guard = self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(store);
        }
        // Reserve the local account and default folders in the main store.
        self.inner.store.ensure_local_account()?;
        let acc = local::LOCAL_ACCOUNT_ID;
        for (path_name, role) in [
            ("INBOX", Some(FolderRole::Inbox)),
            ("Sent", Some(FolderRole::Sent)),
            ("Drafts", Some(FolderRole::Drafts)),
            ("Trash", Some(FolderRole::Trash)),
        ] {
            let _id = self.inner.store.upsert_folder(
                acc,
                &FolderInfo {
                    path: path_name,
                    name: path_name,
                    role,
                    delimiter: None,
                    selectable: true,
                    parent_ref: None,
                },
            )?;
            // Mirror the folder into the vault index too.
            let mut guard = self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_mut()
                .unwrap()
                .index_mut()
                .execute(
                    "INSERT OR IGNORE INTO folders(id,name,parent_id,path) VALUES(?1,?2,NULL,?3)",
                    rusqlite_reparam(path_name, path_name),
                )
                .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
            drop(guard);
        }
        Ok(())
    }

    /// Unlock an existing local vault.
    pub fn unlock_local_vault(&self, password: &[u8]) -> Result<()> {
        if self.local_vault_ready() {
            return Ok(());
        }
        let path = self.inner.vault_path.clone();
        let store = uumail_vault::VaultStore::open(&path, password)
            .map_err(|e| Error::new(ErrorCode::AuthFailed, e.to_string()))?;
        self.inner.store.ensure_local_account()?;
        *self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner()) = Some(store);
        Ok(())
    }

    /// Lock the vault: drop the store so its key is zeroized.
    pub fn lock_local_vault(&self) {
        *self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Import a CLI migration manifest into the main store so migrated mail shows
    /// up in the normal folder list / search. Raw bytes stay in the vault; this
    /// only rebuilds the runtime mirror. Returns the number of messages mirrored.
    pub fn import_migration_manifest(&self, path: &std::path::Path) -> Result<usize> {
        if !self.local_vault_ready() {
            return Err(Error::new(ErrorCode::AuthFailed, "The encrypted vault is not unlocked."));
        }
        let text = std::fs::read_to_string(path).map_err(|e| Error::new(ErrorCode::InvalidInput, e.to_string()))?;
        self.inner.store.ensure_local_account()?;
        let acc = local::LOCAL_ACCOUNT_ID;
        let mut count = 0usize;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let entry: MigrationEntry = serde_json::from_str(line)
                .map_err(|e| Error::new(ErrorCode::InvalidInput, format!("bad manifest line: {e}")))?;
            // Ensure a main-store folder exists for this vault folder name.
            let folder_id = self.inner.store.upsert_folder(
                acc,
                &FolderInfo {
                    path: entry.folder.as_str(),
                    name: entry.folder.as_str(),
                    role: None,
                    delimiter: None,
                    selectable: true,
                    parent_ref: None,
                },
            )?;
            // Avoid double import.
            if self.inner.store.id_by_uid(&folder_id, entry.raw_block as u32)?.is_some() {
                continue; // already mirrored
            }

            let raw = {
                let guard = self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .as_ref()
                    .ok_or_else(|| Error::new(ErrorCode::AuthFailed, "vault locked"))?
                    .get_raw(entry.raw_block)
                    .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?
            };
            let parsed = mime::parse(&raw);
            let flags =
                MessageFlags { seen: entry.seen, flagged: entry.flagged, answered: entry.answered, draft: false };
            let inserted = self.inner.store.insert_message(
                acc,
                &folder_id,
                entry.raw_block as u32,
                flags,
                raw.len() as u64,
                Some(entry.date),
                &parsed,
            )?;
            if inserted.is_some() {
                count += 1;
            }
        }
        Ok(count)
    }

    /// List local folders from the main store (only when the vault exists).
    pub fn list_local_folders(&self) -> Result<Vec<Folder>> {
        if !self.local_folders_ready() {
            return Ok(Vec::new());
        }
        self.inner.store.folders(Some(local::LOCAL_ACCOUNT_ID))
    }

    /// Copy messages from any account into a local folder, fully offline.
    pub async fn copy_to_local(&self, message_ids: &[String], folder_id: &str) -> Result<Vec<String>> {
        self.local_copy(message_ids, folder_id, false).await
    }

    /// Move messages into a local folder: write them here first, then take them out of
    /// where they were, with no copy left behind (like Thunderbird's move).
    pub async fn move_to_local(&self, message_ids: &[String], folder_id: &str) -> Result<Vec<String>> {
        self.local_copy(message_ids, folder_id, true).await
    }

    /// Plain local folders store one .eml per message; the encrypted vault stores
    /// blocks. Returns the new local message ids.
    async fn local_copy(&self, message_ids: &[String], folder_id: &str, remove_source: bool) -> Result<Vec<String>> {
        if !self.local_folders_ready() {
            return Err(Error::new(ErrorCode::InvalidInput, "Local folders are not set up."));
        }
        let folder = self.inner.store.folder(folder_id)?;
        if folder.account_id != local::LOCAL_ACCOUNT_ID {
            return Err(Error::new(ErrorCode::InvalidInput, "Destination is not a local folder."));
        }
        let plain = self.inner.local_plain.load(Ordering::Relaxed);
        let vault_folder = folder.path.clone();
        let locations = self.inner.store.locations(message_ids)?;
        let mut out = Vec::with_capacity(locations.len());
        let mut left_behind: Vec<crate::store::MessageLocation> = Vec::new();
        let mut next_uid = if plain { self.inner.store.max_uid(folder_id)? + 1 } else { 0 };

        for loc in locations {
            let source = loc.clone();
            if local::is_local(&loc.account_id) {
                // Already here: moving between local folders only changes the row.
                if remove_source {
                    self.inner.relocate_local(&loc, folder_id)?;
                    out.push(loc.id.clone());
                }
                continue;
            }
            let raw = self.inner.raw_message(&loc).await?;
            let parsed = mime::parse(&raw);

            if plain {
                // Free store: one .eml file per message, named by its local uid.
                let path = self.local_mail_file(folder_id, next_uid);
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
                }
                std::fs::write(&path, &raw).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
                let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
                let id = self.inner.store.insert_message(
                    local::LOCAL_ACCOUNT_ID,
                    folder_id,
                    next_uid,
                    flags,
                    raw.len() as u64,
                    parsed.date,
                    &parsed,
                )?;
                if let Some(id) = id {
                    out.push(id);
                    left_behind.push(source);
                }
                next_uid += 1;
                continue;
            }

            // Encrypted store: raw becomes a vault block; metadata is mirrored into
            // the vault index keyed by folder path (same as the CLI migrator).
            let block = {
                let mut guard = self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
                let store = guard.as_mut().ok_or_else(|| Error::new(ErrorCode::AuthFailed, "vault locked"))?;
                let b = store.put_raw(&raw).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
                let subject = parsed.subject.clone();
                let sender = parsed.from.as_ref().map(|a| a.email.clone()).unwrap_or_default();
                store.index_mut()
                    .execute(
                        "INSERT INTO messages(id,folder_id,raw_block,subject,sender,snippet,date,seen,flagged,message_id,source_id,size)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                        rusqlite::params![
                            uuid::Uuid::new_v4().to_string(), vault_folder.as_str(), b as i64, subject, sender,
                            parsed.text.clone().unwrap_or_default().chars().take(200).collect::<String>(),
                            parsed.date.unwrap_or_default(), 1i32, 0i32, parsed.message_id.clone(), loc.id, raw.len() as i64
                        ],
                    )
                    .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
                b
            };
            let flags = MessageFlags { seen: true, flagged: false, answered: false, draft: false };
            let id = self.inner.store.insert_message(
                local::LOCAL_ACCOUNT_ID,
                folder_id,
                block as u32,
                flags,
                raw.len() as u64,
                parsed.date,
                &parsed,
            )?;
            if let Some(id) = id {
                out.push(id);
                left_behind.push(source);
            }
        }
        if !plain {
            let mut guard = self.inner.local_vault.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(store) = guard.as_mut() {
                let _ = store.save();
            }
        }
        if remove_source {
            self.take_out_of_origin(&left_behind).await;
        }
        Ok(out)
    }

    /// After a move into local folders, take each source out of its folder for good:
    /// no copy is left in the trash, as Thunderbird does when mail moves to a local folder.
    async fn take_out_of_origin(&self, source: &[crate::store::MessageLocation]) {
        if source.is_empty() {
            return;
        }
        if let Err(error) = self.inner.destroy_in_place(source).await {
            // The mail is safely in the local folder; the origin copy stays visible and a
            // second move can clean it up. Never lose the mail over this.
            tracing::warn!("Couldn't take moved mail out of its folder: {error}");
        }
    }
}

/// Params for the folder insert in the vault index.
fn rusqlite_reparam<'a>(id: &'a str, name: &'a str) -> [&'a str; 3] {
    [id, name, name]
}
