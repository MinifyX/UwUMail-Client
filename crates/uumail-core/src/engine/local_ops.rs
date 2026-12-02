//! Local folders (PC only): the encrypted vault's engine-side API.
//!
//! The vault is the source of truth for local mail. Metadata is mirrored into the
//! main store's `messages` table (under the reserved `__local__` account) so the
//! existing list/search/thread UI works unchanged; raw bytes stay in the vault.
//! The vault's own index DB is a portable copy from which the mirror can be rebuilt.

use std::path::PathBuf;

use crate::error::{Error, ErrorCode, Result};
use crate::model::{Folder, FolderRole};
use crate::{local, store::FolderInfo};

use super::Engine;

impl Engine {
    pub fn local_vault_path(&self) -> PathBuf {
        self.inner.vault_path.clone()
    }

    pub fn local_vault_ready(&self) -> bool {
        self.inner.local_vault.lock().unwrap().is_some()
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
            let mut guard = self.inner.local_vault.lock().unwrap();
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
            let id = self.inner.store.upsert_folder(
                acc,
                &FolderInfo { path: path_name, name: path_name, role, delimiter: None, selectable: true, parent_ref: None },
            )?;
            // Mirror the folder into the vault index too.
            let mut guard = self.inner.local_vault.lock().unwrap();
            guard.as_mut().unwrap().index_mut()
                .execute(
                    "INSERT OR IGNORE INTO folders(id,name,parent_id,path) VALUES(?1,?2,NULL,?3)",
                    rusqlite_reparam(&id, path_name),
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
        *self.inner.local_vault.lock().unwrap() = Some(store);
        Ok(())
    }

    /// Lock the vault: drop the store so its key is zeroized.
    pub fn lock_local_vault(&self) {
        *self.inner.local_vault.lock().unwrap() = None;
    }

    /// List local folders from the main store (only when the vault exists).
    pub fn list_local_folders(&self) -> Result<Vec<Folder>> {
        if !self.local_vault_ready() {
            return Ok(Vec::new());
        }
        self.inner.store.folders(Some(local::LOCAL_ACCOUNT_ID))
    }
}

/// Params for the folder insert in the vault index.
fn rusqlite_reparam<'a>(id: &'a str, name: &'a str) -> [&'a str; 3] {
    [id, name, name]
}
