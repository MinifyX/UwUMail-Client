//! The container: a single file holding an authenticated header and encrypted blocks.
//!
//! File layout:
//! ```text
//! MAGIC[8] | HEADER_LEN u32 | HEADER_JSON | HEADER_MAC[16] | BLOCK BLOCK BLOCK ...
//! ```
//!
//! Each block:
//! ```text
//! "BLK1" | id u64 | nonce[24] | flags u8 | orig_len u32 | ct_len u32 | ciphertext
//! ```
//! flags bit 0 = payload was zstd-compressed before encryption; bit 1 = tombstone
//! (block deleted). On unlock we scan the block area once to build `id -> offset`.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;

use rand::RngCore;
use rand::rngs::OsRng;
use zeroize::Zeroize;

use crate::crypto;
use crate::error::{Error, ErrorKind, Result};
use crate::header::{self, HEADER_MAC_LEN, Header, KeyLock, MAGIC, VaultKey};

const BLOCK_MAGIC: &[u8; 4] = b"BLK1";
const BLOCK_OVERHEAD: usize = 4 + 8 + 24 + 1 + 4 + 4; // 45 bytes before ciphertext
const FLAG_COMPRESSED: u8 = 0x01;
const FLAG_TOMBSTONE: u8 = 0x02;
const ZSTD_LEVEL: i32 = 3;

/// An unlocked vault. The vault key lives only here and is zeroized on drop.
pub struct Vault {
    file: File,
    /// Held for its Drop impl: the vault key is zeroized when the vault closes.
    #[allow(dead_code)]
    key: VaultKey,
    block_key: [u8; 32],
    /// Logical block id -> byte offset of the block record in the file.
    index: HashMap<u64, u64>,
    /// Byte offset where the block area starts (right after the header MAC).
    data_start: u64,
    next_id: u64,
    dirty: bool,
    /// Serializes seek+read/write on the shared file handle.
    io_lock: Mutex<()>,
}

impl Vault {
    /// Create a new container at `path`, protected by `password`, only when a valid
    /// license grants `local_vault`. This is the ONLY public creation path used by
    /// the app: without authorization no encrypted folder can be made.
    pub fn create_authorized(
        path: &Path,
        password: &[u8],
        license_bytes: &[u8],
        public_key: &[u8; 32],
        machine_id: Option<&str>,
        now: i64,
    ) -> Result<Self> {
        let license = uumail_license::verify(license_bytes, public_key, machine_id, now)
            .map_err(|e| Error::new(ErrorKind::Conflict, format!("license: {}", e.message)))?;
        if !license.allows(uumail_license::FEATURE_LOCAL_VAULT, now) {
            return Err(Error::new(ErrorKind::Conflict, "license does not allow local_vault"));
        }
        Self::create_unchecked(path, password)
    }

    /// Create without a license check. For tests and the license-signing tool only;
    /// the desktop app must call `create_authorized`.
    pub(crate) fn create_unchecked(path: &Path, password: &[u8]) -> Result<Self> {
        if path.exists() {
            return Err(Error::new(ErrorKind::Conflict, "container already exists"));
        }
        let vault_key = VaultKey::generate();
        let mut salt = [0u8; 32];
        OsRng.fill_bytes(&mut salt);
        let mut header = Header::new(salt.to_vec());
        header.locks.push(crypto::wrap_password(&vault_key.0, password, &header.kdf)?);

        let json = header::header_to_json(&header)?;
        let mac = header::compute_header_mac(&json, &vault_key.0, &salt)?;

        let mut file = OpenOptions::new().read(true).write(true).create_new(true).open(path)?;
        file.write_all(MAGIC)?;
        file.write_all(&(json.len() as u32).to_le_bytes())?;
        file.write_all(&json)?;
        file.write_all(&mac)?;
        file.flush()?;
        let data_start = file.stream_position()?;

        let block_key = crypto::block_key(&vault_key.0, &salt)?;
        Ok(Self {
            file,
            key: vault_key,
            block_key,
            index: HashMap::new(),
            data_start,
            next_id: 2,
            dirty: false,
            io_lock: Mutex::new(()),
        })
    }

    /// Unlock an existing container with a password.
    pub fn unlock(path: &Path, password: &[u8]) -> Result<Self> {
        let mut file = OpenOptions::new().read(true).write(true).open(path)?;
        let mut magic = [0u8; 8];
        file.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(Error::new(ErrorKind::InvalidContainer, "bad magic"));
        }
        let mut len_buf = [0u8; 4];
        file.read_exact(&mut len_buf)?;
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > 16 * 1024 * 1024 {
            return Err(Error::new(ErrorKind::InvalidContainer, "bad header length"));
        }
        let mut json = vec![0u8; len];
        file.read_exact(&mut json)?;
        let mut mac = [0u8; HEADER_MAC_LEN];
        file.read_exact(&mut mac)?;
        let data_start = file.stream_position()?;

        let header = header::header_from_json(&json)?;
        if header.version != 1 {
            return Err(Error::new(ErrorKind::InvalidContainer, "unsupported container version"));
        }
        header.validate()?;
        // Try each password lock.
        let mut unwrapped: Option<[u8; 32]> = None;
        for lock in &header.locks {
            if let KeyLock::Password { .. } = lock
                && let Ok(key) = crypto::unwrap_password(lock, password, &header.kdf)
            {
                unwrapped = Some(key);
                break;
            }
        }
        let key_bytes = unwrapped.ok_or_else(|| Error::new(ErrorKind::WrongPassword, "wrong password"))?;
        // Verify header integrity with the recovered key.
        header::verify_header_mac(&json, &mac, &key_bytes, &header.salt)?;

        let vault_key = VaultKey(key_bytes);
        let block_key = crypto::block_key(&vault_key.0, &header.salt)?;
        let mut vault = Self {
            file,
            key: vault_key,
            block_key,
            index: HashMap::new(),
            data_start,
            next_id: 2,
            dirty: false,
            io_lock: Mutex::new(()),
        };
        vault.scan_blocks()?;
        Ok(vault)
    }

    /// Scan the block area once to build the id -> offset index. Skips tombstones.
    fn scan_blocks(&mut self) -> Result<()> {
        let _io = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.file.seek(SeekFrom::Start(self.data_start))?;
        let file_len = self.file.metadata()?.len();
        while self.file.stream_position()? + BLOCK_OVERHEAD as u64 <= file_len {
            let offset = self.file.stream_position()?;
            let mut magic = [0u8; 4];
            if self.file.read_exact(&mut magic).is_err() {
                break;
            }
            if &magic != BLOCK_MAGIC {
                break;
            }
            let mut id_buf = [0u8; 8];
            self.file.read_exact(&mut id_buf)?;
            let id = u64::from_le_bytes(id_buf);
            let mut nonce = [0u8; 24];
            self.file.read_exact(&mut nonce)?;
            let mut flags = [0u8; 1];
            self.file.read_exact(&mut flags)?;
            let mut orig_len = [0u8; 4];
            self.file.read_exact(&mut orig_len)?;
            let mut ct_len = [0u8; 4];
            self.file.read_exact(&mut ct_len)?;
            let ct_len = u32::from_le_bytes(ct_len) as usize;
            // Skip ciphertext.
            self.file.seek(SeekFrom::Current(ct_len as i64))?;
            if flags[0] & FLAG_TOMBSTONE == 0 {
                self.index.insert(id, offset);
                self.next_id = self.next_id.max(id + 1);
            }
        }
        Ok(())
    }

    /// The reserved block id holding the root record (index block id, etc.).
    pub const ROOT_BLOCK: u64 = 1;

    /// Read the root record. Returns 0 if the vault has no index yet.
    pub fn root_index_block(&self) -> Result<u64> {
        match self.read_block(Self::ROOT_BLOCK) {
            Ok(bytes) => {
                let v: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| Error::new(ErrorKind::Corrupt, e.to_string()))?;
                Ok(v.get("index_block").and_then(|x| x.as_u64()).unwrap_or(0))
            }
            Err(e) if e.kind == ErrorKind::NotFound => Ok(0),
            Err(e) => Err(e),
        }
    }

    /// (Re)write the root record.
    pub fn set_root_index_block(&mut self, block: u64) -> Result<()> {
        let json = serde_json::json!({ "index_block": block });
        let bytes = serde_json::to_vec(&json).map_err(|e| Error::new(ErrorKind::Crypto("json"), e.to_string()))?;
        // Append a new record with the reserved root id. The index keeps the latest
        // offset for id 1; older records are unreachable (and zeroized-equivalent when
        // the block is eventually compacted). A crash mid-write leaves the old root
        // intact, so the vault always opens with the previous index state.
        self.write_block_with_id(Self::ROOT_BLOCK, &bytes)?;
        Ok(())
    }

    /// Write a logical block. Returns its id. Compresses then encrypts; if compression
    /// doesn't help, stores the raw bytes.
    pub fn write_block(&mut self, plaintext: &[u8]) -> Result<u64> {
        let id = self.next_id;
        self.next_id += 1;
        self.write_block_with_id(id, plaintext)?;
        Ok(id)
    }

    fn write_block_with_id(&mut self, id: u64, plaintext: &[u8]) -> Result<()> {
        let _io = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (payload, compressed) = {
            let enc = zstd::encode_all(plaintext, ZSTD_LEVEL)
                .map_err(|e| Error::new(ErrorKind::Crypto("zstd"), e.to_string()))?;
            if enc.len() < plaintext.len().saturating_sub(plaintext.len() / 20) {
                (enc, true) // at least 5% smaller
            } else {
                (plaintext.to_vec(), false)
            }
        };
        let (nonce, ciphertext) = crypto::encrypt_block(&self.block_key, &payload)?;

        self.file.seek(SeekFrom::End(0))?;
        let offset = self.file.stream_position()?;
        let mut flags = 0u8;
        if compressed {
            flags |= FLAG_COMPRESSED;
        }
        self.file.write_all(BLOCK_MAGIC)?;
        self.file.write_all(&id.to_le_bytes())?;
        self.file.write_all(&nonce)?;
        self.file.write_all(&[flags])?;
        self.file.write_all(&(plaintext.len() as u32).to_le_bytes())?; // original plaintext length
        self.file.write_all(&(ciphertext.len() as u32).to_le_bytes())?;
        self.file.write_all(&ciphertext)?;
        self.file.flush()?;

        self.index.insert(id, offset);
        self.dirty = true;
        Ok(())
    }

    /// Read a logical block by id.
    pub fn read_block(&self, id: u64) -> Result<Vec<u8>> {
        let _io = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let &offset = self.index.get(&id).ok_or_else(|| Error::new(ErrorKind::NotFound, "no such block"))?;
        let mut file = &self.file;
        file.seek(SeekFrom::Start(offset))?;
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)?;
        if &magic != BLOCK_MAGIC {
            return Err(Error::new(ErrorKind::Corrupt, "bad block magic"));
        }
        let mut id_buf = [0u8; 8];
        file.read_exact(&mut id_buf)?;
        let mut nonce = [0u8; 24];
        file.read_exact(&mut nonce)?;
        let mut flags = [0u8; 1];
        file.read_exact(&mut flags)?;
        if flags[0] & FLAG_TOMBSTONE != 0 {
            return Err(Error::new(ErrorKind::NotFound, "block deleted"));
        }
        let mut orig_len = [0u8; 4];
        file.read_exact(&mut orig_len)?;
        let mut ct_len = [0u8; 4];
        file.read_exact(&mut ct_len)?;
        let ct_len = u32::from_le_bytes(ct_len) as usize;
        let mut ciphertext = vec![0u8; ct_len];
        file.read_exact(&mut ciphertext)?;

        let payload = crypto::decrypt_block(&self.block_key, &nonce, &ciphertext)?;
        let plain = if flags[0] & FLAG_COMPRESSED != 0 {
            zstd::decode_all(payload.as_slice()).map_err(|e| Error::new(ErrorKind::Corrupt, e.to_string()))?
        } else {
            payload
        };
        if plain.len() != u32::from_le_bytes(orig_len) as usize {
            return Err(Error::new(ErrorKind::Corrupt, "bad plaintext length"));
        }
        Ok(plain)
    }

    /// List all live block ids.
    pub fn list_blocks(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.index.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Delete a block by writing a tombstone flag over its record in place.
    ///
    /// P0 note: the ciphertext bytes remain on disk (unreadable without the key, but still
    /// present). P1/P2 will add secure erasure / compaction for deleted blocks if the
    /// enterprise threat model requires it.
    pub fn remove_block(&mut self, id: u64) -> Result<()> {
        let _io = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let &offset = self.index.get(&id).ok_or_else(|| Error::new(ErrorKind::NotFound, "no such block"))?;
        self.file.seek(SeekFrom::Start(offset + 4 + 8 + 24))?; // id + nonce
        self.file.write_all(&[FLAG_TOMBSTONE])?;
        self.file.flush()?;
        self.index.remove(&id);
        self.dirty = true;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        self.file.flush()?;
        // Durability: a crash must not lose a committed root/index block.
        self.file.sync_all()?;
        self.dirty = false;
        Ok(())
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        // Best effort: leave no dirty state; key is zeroized by VaultKey's Drop.
        let _ = self.file.flush();
        self.block_key.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn create_unlock_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault.uumailvault");
        let pw = b"correct horse battery staple";
        {
            let mut v = Vault::create_unchecked(&path, pw).unwrap();
            let id = v.write_block(b"hello world").unwrap();
            assert_eq!(v.read_block(id).unwrap(), b"hello world");
            v.flush().unwrap();
        }
        {
            let v = Vault::unlock(&path, pw).unwrap();
            let ids = v.list_blocks();
            assert_eq!(ids.len(), 1);
            assert_eq!(v.read_block(ids[0]).unwrap(), b"hello world");
        }
    }

    #[test]
    fn wrong_password_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut v = Vault::create_unchecked(&path, b"right").unwrap();
        v.write_block(b"secret").unwrap();
        v.flush().unwrap();
        drop(v);
        match Vault::unlock(&path, b"wrong") {
            Err(e) => assert_eq!(e.kind, ErrorKind::WrongPassword),
            Ok(_) => panic!("expected WrongPassword"),
        }
    }

    #[test]
    fn compression_transparent_for_large_text() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut v = Vault::create_unchecked(&path, b"pw").unwrap();
        let text = "The quick brown fox jumps over the lazy dog. ".repeat(200);
        let id = v.write_block(text.as_bytes()).unwrap();
        assert_eq!(v.read_block(id).unwrap(), text.as_bytes());
    }

    #[test]
    fn random_binary_not_compressed_but_roundtrips() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut v = Vault::create_unchecked(&path, b"pw").unwrap();
        let mut data = vec![0u8; 4096];
        OsRng.fill_bytes(&mut data);
        let id = v.write_block(&data).unwrap();
        assert_eq!(v.read_block(id).unwrap(), data);
    }

    #[test]
    fn delete_block_is_gone_after_reopen() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        {
            let mut v = Vault::create_unchecked(&path, b"pw").unwrap();
            let a = v.write_block(b"keep").unwrap();
            let b = v.write_block(b"remove").unwrap();
            v.remove_block(b).unwrap();
            v.flush().unwrap();
            assert_eq!(v.read_block(a).unwrap(), b"keep");
            assert!(matches!(v.read_block(b), Err(e) if e.kind == ErrorKind::NotFound));
        }
        {
            let v = Vault::unlock(&path, b"pw").unwrap();
            assert_eq!(v.list_blocks().len(), 1);
            let only = v.list_blocks()[0];
            assert_eq!(v.read_block(only).unwrap(), b"keep");
        }
    }

    #[test]
    fn tampered_header_is_detected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        {
            let mut v = Vault::create_unchecked(&path, b"pw").unwrap();
            v.write_block(b"data").unwrap();
            v.flush().unwrap();
        }
        // Flip a byte in the header JSON (after MAGIC[8] + LEN[4]).
        let mut bytes = fs::read(&path).unwrap();
        bytes[20] ^= 0x01;
        fs::write(&path, &bytes).unwrap();
        match Vault::unlock(&path, b"pw") {
            Err(e) => assert!(matches!(e.kind, ErrorKind::WrongPassword | ErrorKind::InvalidContainer)),
            Ok(_) => panic!("expected tamper detection"),
        }
    }

    #[test]
    fn tampered_ciphertext_is_detected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        {
            let mut v = Vault::create_unchecked(&path, b"pw").unwrap();
            v.write_block(b"important").unwrap();
            v.flush().unwrap();
        }
        let v = Vault::unlock(&path, b"pw").unwrap();
        let id = v.list_blocks()[0];
        let offset = *v.index.get(&id).unwrap();
        drop(v);
        // Flip a ciphertext byte: block starts at offset, ciphertext at offset + BLOCK_OVERHEAD.
        let mut bytes = fs::read(&path).unwrap();
        bytes[(offset + BLOCK_OVERHEAD as u64) as usize] ^= 0x01;
        fs::write(&path, &bytes).unwrap();
        let v = Vault::unlock(&path, b"pw").unwrap();
        match v.read_block(id) {
            Err(e) => assert_eq!(e.kind, ErrorKind::Corrupt),
            Ok(_) => panic!("expected Corrupt"),
        }
    }

    #[test]
    fn duplicate_create_fails() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault");
        Vault::create_unchecked(&path, b"pw").unwrap();
        assert!(matches!(Vault::create_unchecked(&path, b"pw"), Err(e) if e.kind == ErrorKind::Conflict));
    }
}
#[cfg(test)]
mod license_tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use uumail_license::{self, Payload};

    fn fixture() -> ([u8; 32], [u8; 32], Vec<u8>) {
        let seed = [11u8; 32];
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
        let file = uumail_license::sign(&payload, &seed).unwrap();
        (seed, public, uumail_license::to_bytes(&file).unwrap())
    }

    #[test]
    fn authorized_creation_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let (_, public, license) = fixture();
        assert!(Vault::create_authorized(&path, b"pw", &license, &public, None, 1500).is_ok());
    }

    #[test]
    fn creation_without_license_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let (_, public, _) = fixture();
        assert!(Vault::create_authorized(&path, b"pw", b"garbage", &public, None, 1500).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn creation_with_expired_license_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let (_, public, license) = fixture();
        assert!(Vault::create_authorized(&path, b"pw", &license, &public, None, 2500).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn creation_with_wrong_machine_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let seed = [11u8; 32];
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
            machine: "MACHINE-A".into(),
        };
        let license = uumail_license::to_bytes(&uumail_license::sign(&payload, &seed).unwrap()).unwrap();
        assert!(Vault::create_authorized(&path, b"pw", &license, &public, Some("MACHINE-B"), 1500).is_err());
        assert!(Vault::create_authorized(&path, b"pw", &license, &public, Some("MACHINE-A"), 1500).is_ok());
    }

    #[test]
    fn expired_license_still_unlocks_existing_vault() {
        // Red line: an expired license must never lock the user out of their data.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let (_, public, license) = fixture();
        {
            let mut v = Vault::create_authorized(&path, b"pw", &license, &public, None, 1500).unwrap();
            let id = v.write_block(b"my mail").unwrap();
            v.flush().unwrap();
            assert_eq!(v.read_block(id).unwrap(), b"my mail");
        }
        // Now "time" is past expiry: unlock must still work (no license is consulted).
        let v = Vault::unlock(&path, b"pw").unwrap();
        let only = v.list_blocks()[0];
        assert_eq!(v.read_block(only).unwrap(), b"my mail");
    }
}
