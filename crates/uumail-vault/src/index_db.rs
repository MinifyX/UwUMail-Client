//! The vault's index database: a small in-memory SQLite holding metadata and FTS,
//! serialized into one encrypted container block. Full message bodies/raw live in
//! separate blocks and are decrypted on demand.
//!
//! Keeping the index small (no body_html/body_text) is what makes the
//! serialize/deserialize approach cheap: memory stays in the low MBs regardless
//! of how many emails are in the vault.

use rusqlite::Connection;
use zeroize::Zeroizing;

use crate::container::Vault;
use crate::error::{Error, ErrorKind, Result};

/// Schema for the local-folder index. Deliberately lean: no full bodies.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS folders (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    parent_id TEXT,
    path TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    folder_id TEXT NOT NULL,
    raw_block INTEGER NOT NULL,
    subject TEXT NOT NULL DEFAULT '',
    sender TEXT NOT NULL DEFAULT '',
    recipients TEXT NOT NULL DEFAULT '',
    snippet TEXT NOT NULL DEFAULT '',
    date INTEGER NOT NULL,
    seen INTEGER NOT NULL DEFAULT 0,
    flagged INTEGER NOT NULL DEFAULT 0,
    answered INTEGER NOT NULL DEFAULT 0,
    keywords TEXT NOT NULL DEFAULT '',
    message_id TEXT,
    source_id TEXT,
    size INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS messages_by_folder ON messages(folder_id, date DESC);
CREATE INDEX IF NOT EXISTS messages_by_msgid ON messages(message_id);
-- NOTE: no FTS table here on purpose. Runtime search uses the main store mirror;
-- this index is a portable copy. A future rebuild feature will create FTS in the
-- main store. An empty FTS in every serialized block only wastes space.
";

/// An in-memory SQLite index backed by one encrypted block in the vault.
pub struct IndexDb {
    conn: Connection,
    /// Block id holding the serialized DB (0 until first save).
    block: u64,
}

impl IndexDb {
    /// Open the index from a vault block, or create an empty one when `block == 0`.
    pub fn open(vault: &Vault, block: u64) -> Result<Self> {
        let conn =
            Connection::open_in_memory().map_err(|e| Error::new(ErrorKind::Crypto("sqlite open"), e.to_string()))?;
        let mut db = Self { conn, block };
        if block != 0 {
            let bytes = vault.read_block(block)?;
            db.conn
                .deserialize_read_exact("main", &bytes[..], bytes.len(), false)
                .map_err(|e| Error::new(ErrorKind::Corrupt, e.to_string()))?;
            // Sanity: the expected table must be present.
            let ok: std::result::Result<i64, _> =
                db.conn.query_row("SELECT count(*) FROM sqlite_master WHERE name='messages'", [], |r| r.get(0));
            if !matches!(ok, Ok(1)) {
                return Err(Error::new(ErrorKind::Corrupt, "index block is not a UUMail vault index"));
            }
        } else {
            db.conn.execute_batch(SCHEMA).map_err(|e| Error::new(ErrorKind::Crypto("sqlite schema"), e.to_string()))?;
        }
        Ok(db)
    }

    /// Persist the index back into the vault as one encrypted block. Returns the
    /// (possibly new) block id; the caller stores it in the vault's root record.
    pub fn save(&mut self, vault: &mut Vault) -> Result<u64> {
        let bytes: Zeroizing<Vec<u8>> = {
            let data =
                self.conn.serialize("main").map_err(|e| Error::new(ErrorKind::Crypto("serialize"), e.to_string()))?;
            Zeroizing::new(data.to_vec()) // Data derefs to [u8]
        };
        let new_block = vault.write_block(&bytes)?;
        if self.block != 0 && self.block != new_block {
            let old = self.block;
            // Write new, then remove old: a crash between the two leaves an orphan block
            // (harmless, unreadable) but never loses the new index.
            self.block = new_block;
            vault.remove_block(old)?;
        } else {
            self.block = new_block;
        }
        vault.flush()?;
        Ok(self.block)
    }

    pub fn block(&self) -> u64 {
        self.block
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use tempfile::tempdir;
    use uumail_license::{self, Payload};

    fn vault_with_license(dir: &std::path::Path) -> (Vault, [u8; 32]) {
        let path = dir.join("vault");
        let seed = [21u8; 32];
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
        let license = uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap();
        let v = Vault::create_authorized(&path, b"pw", &license, &public, None, 1500).unwrap();
        (v, public)
    }

    #[test]
    fn index_roundtrips_through_encrypted_block() {
        let dir = tempdir().unwrap();
        let (mut vault, _) = vault_with_license(dir.path());
        let block = {
            let mut db = IndexDb::open(&vault, 0).unwrap();
            db.conn_mut()
                .execute("INSERT INTO folders(id,name,parent_id,path) VALUES('f1','Inbox',NULL,'/Inbox')", [])
                .unwrap();
            db.conn_mut()
                .execute(
                    "INSERT INTO messages(id,folder_id,raw_block,subject,sender,date) VALUES('m1','f1',9,'Hello','a@b.c',123)",
                    [],
                )
                .unwrap();
            db.save(&mut vault).unwrap()
        };
        assert!(block > 0);
        drop(vault);
        let vault = Vault::unlock(&dir.path().join("vault"), b"pw").unwrap();
        let db = IndexDb::open(&vault, block).unwrap();
        let subject: String =
            db.conn().query_row("SELECT subject FROM messages WHERE id='m1'", [], |r| r.get(0)).unwrap();
        assert_eq!(subject, "Hello");
        let count: i64 = db.conn().query_row("SELECT count(*) FROM folders", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn index_survives_reopen_after_resave() {
        let dir = tempdir().unwrap();
        let (mut vault, _) = vault_with_license(dir.path());
        let mut db = IndexDb::open(&vault, 0).unwrap();
        db.conn_mut()
            .execute("INSERT INTO folders(id,name,parent_id,path) VALUES('f1','Inbox',NULL,'/Inbox')", [])
            .unwrap();
        let b1 = db.save(&mut vault).unwrap();
        db.conn_mut()
            .execute("INSERT INTO folders(id,name,parent_id,path) VALUES('f2','Sent',NULL,'/Sent')", [])
            .unwrap();
        let b2 = db.save(&mut vault).unwrap();
        assert_ne!(b1, b2);
        let db2 = IndexDb::open(&vault, b2).unwrap();
        let count: i64 = db2.conn().query_row("SELECT count(*) FROM folders", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 2);
    }
}
