//! Container header: plain metadata + encrypted vault-key entries + HMAC.
//!
//! Layout on disk (all multi-byte integers little-endian):
//!
//! ```text
//! MAGIC[8] | HEADER_LEN u32 | HEADER_JSON[HEADER_LEN] | HEADER_HMAC[16]
//! ```
//!
//! The header JSON holds the KDF parameters, salt, and one encrypted copy of the
//! vault key per "lock" (password, keyring, recovery key). The HMAC authenticates
//! the header with a key derived from the vault key, so tampering with parameters
//! or salt is detected. The JSON has no secret in cleartext.

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::{Error, ErrorKind, Result};

// FORMAT NOTE (P2-4): block ciphertext is not bound to its id/offset via AEAD AAD,
// and old root/index blocks remain on disk. Both need a v2 container format; do
// AAD and compaction together in one upgrade (header.version is the hook). Never
// add AAD to v1 in isolation.

pub const MAGIC: &[u8; 8] = b"UUVAULT1";
pub const HEADER_MAC_LEN: usize = 16;

/// How the vault key is unlocked for one principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyLock {
    /// Vault key encrypted with a key derived from a user password via Argon2id.
    Password {
        /// Per-lock salt for Argon2id (different from the container salt).
        salt: Vec<u8>,
        nonce: Vec<u8>,
        ciphertext: Vec<u8>,
    },
    /// Vault key encrypted with a key held by the OS keyring / hardware.
    Keyring { nonce: Vec<u8>, ciphertext: Vec<u8> },
    /// A one-time recovery key, shown to the user when the vault is created.
    Recovery { nonce: Vec<u8>, ciphertext: Vec<u8> },
}

/// Argon2id parameters, stored so they can be raised over time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub time_cost: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        // OWASP-ish interactive baseline; enterprise policy can raise it.
        Self { memory_kib: 64 * 1024, time_cost: 3, parallelism: 1 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub version: u32,
    /// Salt used to derive the header HMAC key and block subkeys from the vault key.
    pub salt: Vec<u8>,
    pub kdf: KdfParams,
    pub locks: Vec<KeyLock>,
}

impl Header {
    /// Reject headers whose KDF parameters would let a hostile file exhaust memory
    /// or stall unlock (each password lock runs a full Argon2id).
    pub fn validate(&self) -> Result<()> {
        let p = &self.kdf;
        if !(8..=1_048_576).contains(&p.memory_kib)
            || !(1..=16).contains(&p.time_cost)
            || !(1..=16).contains(&p.parallelism)
        {
            return Err(Error::new(ErrorKind::InvalidContainer, "out-of-range KDF parameters"));
        }
        if self.locks.len() > 8 {
            return Err(Error::new(ErrorKind::InvalidContainer, "too many key locks"));
        }
        Ok(())
    }

    pub fn new(salt: Vec<u8>) -> Self {
        Self { version: 1, salt, kdf: KdfParams::default(), locks: Vec::new() }
    }
}

/// Derive the 32-byte key that authenticates the header from the vault key.
pub fn header_mac_key(vault_key: &[u8; 32], salt: &[u8]) -> Result<[u8; 32]> {
    use hkdf::Hkdf;
    use sha2::Sha512;
    let hk = Hkdf::<Sha512>::new(Some(salt), vault_key);
    let mut key = [0u8; 32];
    hk.expand(b"uumail-vault/header-mac", &mut key)
        .map_err(|_| Error::new(ErrorKind::Crypto("hkdf failed"), "could not derive header key"))?;
    Ok(key)
}

/// Compute the header HMAC over the serialized header JSON.
pub fn compute_header_mac(json: &[u8], vault_key: &[u8; 32], salt: &[u8]) -> Result<[u8; HEADER_MAC_LEN]> {
    let key = header_mac_key(vault_key, salt)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key)
        .map_err(|_| Error::new(ErrorKind::Crypto("hmac key"), "could not create header mac"))?;
    mac.update(json);
    let full = mac.finalize().into_bytes();
    let mut out = [0u8; HEADER_MAC_LEN];
    out.copy_from_slice(&full[..HEADER_MAC_LEN]);
    Ok(out)
}

/// Verify the stored (truncated) header HMAC in constant time.
pub fn verify_header_mac(json: &[u8], stored: &[u8; HEADER_MAC_LEN], vault_key: &[u8; 32], salt: &[u8]) -> Result<()> {
    let mut verifier = Hmac::<Sha256>::new_from_slice(&header_mac_key(vault_key, salt)?)
        .map_err(|_| Error::new(ErrorKind::Crypto("hmac key"), "could not create header mac"))?;
    verifier.update(json);
    let full = verifier.finalize().into_bytes();
    // compute_header_mac stores the first HEADER_MAC_LEN bytes of the tag.
    let mut expected = [0u8; HEADER_MAC_LEN];
    expected.copy_from_slice(&full[..HEADER_MAC_LEN]);
    use subtle::ConstantTimeEq;
    if expected.ct_eq(stored).into() {
        Ok(())
    } else {
        Err(Error::new(ErrorKind::WrongPassword, "wrong password or tampered header"))
    }
}

/// Serialize the header JSON (canonical: field order fixed by the struct).
pub fn header_to_json(header: &Header) -> Result<Vec<u8>> {
    serde_json::to_vec(header).map_err(|e| Error::new(ErrorKind::Crypto("json"), e.to_string()))
}

pub fn header_from_json(bytes: &[u8]) -> Result<Header> {
    serde_json::from_slice(bytes).map_err(|e| Error::new(ErrorKind::InvalidContainer, e.to_string()))
}

/// A vault key held in memory; zeroized on drop.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct VaultKey(pub [u8; 32]);

impl VaultKey {
    pub fn generate() -> Self {
        use rand::RngCore;
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    pub fn to_zeroizing_vec(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(self.0.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_kdf_params_rejected() {
        let mut header = Header::new(vec![1u8; 32]);
        header.kdf.memory_kib = 3_000_000;
        assert!(header.validate().is_err());
        let mut header = Header::new(vec![1u8; 32]);
        header.kdf.time_cost = 100;
        assert!(header.validate().is_err());
        let mut header = Header::new(vec![1u8; 32]);
        header.locks = (0..9).map(|_| KeyLock::Keyring { nonce: vec![0; 24], ciphertext: vec![0; 32] }).collect();
        assert!(header.validate().is_err());
    }

    #[test]
    fn mac_roundtrip_with_recovered_key() {
        let salt = vec![1u8; 32];
        let key = [42u8; 32];
        let header = Header::new(salt.clone());
        let json = header_to_json(&header).unwrap();
        let mac = compute_header_mac(&json, &key, &salt).unwrap();
        verify_header_mac(&json, &mac, &key, &salt).unwrap();
    }
}
