//! High-level vault store: ties the encrypted container, its root record, the
//! in-memory index database, and per-message raw blocks together.
//!
//! This is the API the local-folder engine will use. It deliberately does not
//! know about UUMail's account/model types yet (P1 wiring comes next).

use std::path::Path;

use crate::container::Vault;
use crate::error::{Error, ErrorKind, Result};
use crate::index_db::IndexDb;

/// An unlocked local-folder store.
pub struct VaultStore {
    vault: Vault,
    index: IndexDb,
}

impl VaultStore {
    /// Create a vault (license-gated) with an empty index, and persist the root record.
    pub fn create(
        path: &Path,
        password: &[u8],
        license_bytes: &[u8],
        public_key: &[u8; 32],
        machine_id: Option<&str>,
        now: i64,
    ) -> Result<Self> {
        let mut vault = Vault::create_authorized(path, password, license_bytes, public_key, machine_id, now)?;
        let mut index = IndexDb::open(&vault, 0)?;
        let index_block = index.save(&mut vault)?;
        vault.set_root_index_block(index_block)?;
        vault.flush()?;
        Ok(Self { vault, index })
    }

    /// Open an existing vault: unlock, then load the index block from the root record.
    pub fn open(path: &Path, password: &[u8]) -> Result<Self> {
        let vault = Vault::unlock(path, password)?;
        let root = vault.root_index_block()?;
        if root == 0 {
            return Err(Error::new(ErrorKind::Corrupt, "vault has no index"));
        }
        let index = IndexDb::open(&vault, root)?;
        Ok(Self { vault, index })
    }

    /// Persist the in-memory index back into the encrypted container.
    pub fn save(&mut self) -> Result<()> {
        let block = self.index.save(&mut self.vault)?;
        self.vault.set_root_index_block(block)?;
        self.vault.flush()
    }

    /// Store a full message (RFC822 raw) as an encrypted block; returns its block id.
    pub fn put_raw(&mut self, raw: &[u8]) -> Result<u64> {
        let id = self.vault.write_block(raw)?;
        Ok(id)
    }

    /// Read a message raw block.
    pub fn get_raw(&self, block: u64) -> Result<Vec<u8>> {
        self.vault.read_block(block)
    }

    /// Remove a raw block (used when a message is deleted).
    pub fn remove_raw(&mut self, block: u64) -> Result<()> {
        self.vault.remove_block(block)
    }

    pub fn index(&self) -> &rusqlite::Connection {
        self.index.conn()
    }

    pub fn index_mut(&mut self) -> &mut rusqlite::Connection {
        self.index.conn_mut()
    }

    /// List live raw block ids (for diagnostics / compaction).
    pub fn raw_blocks(&self) -> Vec<u64> {
        self.vault.list_blocks()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use tempfile::tempdir;
    use uumail_license::{self, Payload};

    fn license() -> ([u8; 32], Vec<u8>) {
        let seed = [31u8; 32];
        let signing = SigningKey::from_bytes(&seed);
        let public = signing.verifying_key().to_bytes();
        let payload = Payload {
            v: 1,
            id: "T".into(),
            customer: "C".into(),
            edition: "pro".into(),
            features: vec![uumail_license::FEATURE_LOCAL_VAULT.into()],
            issued_at: 1000,
            expires_at: 2000,
            machine: String::new(),
        };
        (public, uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap())
    }

    #[test]
    fn store_roundtrip_with_raw_and_index() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        let (public, lic) = license();
        let raw = b"From: a@b.c\r\nSubject: Hi\r\n\r\nbody";
        let block = {
            let mut store = VaultStore::create(&path, b"pw", &lic, &public, None, 1500).unwrap();
            let b = store.put_raw(raw).unwrap();
            store
                .index_mut()
                .execute("INSERT INTO folders(id,name,parent_id,path) VALUES('f','Inbox',NULL,'/Inbox')", [])
                .unwrap();
            store
                .index_mut()
                .execute(
                    "INSERT INTO messages(id,folder_id,raw_block,subject,sender,date) VALUES('m','f',?1,'Hi','a@b.c',1)",
                    [b as i64],
                )
                .unwrap();
            store.save().unwrap();
            b
        };
        let _ = block;
        let store = VaultStore::open(&path, b"pw").unwrap();
        assert_eq!(store.get_raw(block).unwrap(), raw);
        let subject: String =
            store.index().query_row("SELECT subject FROM messages WHERE id='m'", [], |r| r.get(0)).unwrap();
        assert_eq!(subject, "Hi");
    }

    #[test]
    fn corrupt_root_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        let (public, lic) = license();
        {
            let mut store = VaultStore::create(&path, b"pw", &lic, &public, None, 1500).unwrap();
            store.save().unwrap();
        }
        // Remove the root block by appending a tombstone via a raw Vault unlock.
        {
            let mut v = Vault::unlock(&path, b"pw").unwrap();
            v.remove_block(Vault::ROOT_BLOCK).unwrap();
            v.flush().unwrap();
        }
        assert!(VaultStore::open(&path, b"pw").is_err());
    }
}

// P1 note: each `save()` appends a fresh index block and root block (old ones become
// tombstones). This is correct and crash-safe but grows the file over time. P2 will
// add compaction that reclaims tombstoned blocks; compression keeps this cheap until then.
