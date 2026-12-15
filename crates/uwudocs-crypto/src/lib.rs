//! Encryption at rest for UwUDocs.
//!
//! Every user has one random data key. It is stored only wrapped: once under a key derived from
//! the password (Argon2id), once under the printed recovery key. Documents are encrypted with the
//! data key in chunks (STREAM construction over XChaCha20-Poly1305), metadata in one piece.

pub mod transport;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
/// Plaintext bytes per chunk of an encrypted document.
pub const CHUNK: usize = 64 * 1024;
/// 19 random bytes, then the chunk counter (4 bytes, big endian), then 1 if it is the last chunk.
const PREFIX_LEN: usize = 19;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Wrong password or key, or the data was changed.
    Decrypt,
    /// Not something this crate wrote.
    Format,
    /// Argon2 parameters out of range.
    Params,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Error::Decrypt => "decryption failed",
            Error::Format => "malformed ciphertext",
            Error::Params => "invalid key derivation parameters",
        })
    }
}

impl std::error::Error for Error {}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system random number generator");
    b
}

fn cipher(key: &[u8; 32]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new_from_slice(key).expect("32-byte key")
}

/// A 256-bit secret key. Wiped from memory when dropped.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Key([u8; 32]);

// Never print key bytes, also not in a panic message.
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Key {
    pub fn generate() -> Self {
        Self(random())
    }

    /// A key from 32 full-entropy bytes, such as a hash of a random session token.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        key_from(bytes)
    }

    /// Encrypts another key, bound to `aad`.
    pub fn wrap(&self, aad: &[u8], key: &Key) -> Vec<u8> {
        self.seal(aad, &key.0)
    }

    pub fn unwrap(&self, aad: &[u8], sealed: &[u8]) -> Result<Key, Error> {
        key_from(&self.open(aad, sealed)?)
    }

    /// Encrypts one value (metadata, a wrapped key). `aad` binds it to where it belongs, e.g. the
    /// document id, so a ciphertext copied elsewhere does not decrypt.
    pub fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let nonce: [u8; NONCE_LEN] = random();
        let ct = cipher(&self.0)
            .encrypt(&XNonce::from(nonce), Payload { msg: plaintext, aad })
            .expect("encryption of in-memory data");
        [nonce.as_slice(), &ct].concat()
    }

    pub fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        if sealed.len() < NONCE_LEN + TAG_LEN {
            return Err(Error::Format);
        }
        let (nonce, ct) = sealed.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| Error::Format)?;
        cipher(&self.0)
            .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
            .map(Zeroizing::new)
            .map_err(|_| Error::Decrypt)
    }

    /// Encrypts a document in chunks; truncation, reordering and appending are detected.
    // shortcut: whole document in memory; switch to a streaming writer once uploads get large.
    pub fn encrypt_chunked(&self, aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let prefix: [u8; PREFIX_LEN] = random();
        let c = cipher(&self.0);
        let chunks: Vec<&[u8]> = if plaintext.is_empty() { vec![&[]] } else { plaintext.chunks(CHUNK).collect() };
        let mut out = Vec::with_capacity(PREFIX_LEN + plaintext.len() + chunks.len() * TAG_LEN);
        out.extend_from_slice(&prefix);
        for (i, chunk) in chunks.iter().enumerate() {
            let nonce = chunk_nonce(&prefix, i, i + 1 == chunks.len()).expect("fewer than 2^32 chunks");
            out.extend(c.encrypt(&nonce, Payload { msg: chunk, aad }).expect("encryption of in-memory data"));
        }
        out
    }

    pub fn decrypt_chunked(&self, aad: &[u8], data: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        if data.len() < PREFIX_LEN + TAG_LEN {
            return Err(Error::Format);
        }
        let (prefix, body) = data.split_at(PREFIX_LEN);
        let prefix: [u8; PREFIX_LEN] = prefix.try_into().map_err(|_| Error::Format)?;
        let c = cipher(&self.0);
        let chunks: Vec<&[u8]> = body.chunks(CHUNK + TAG_LEN).collect();
        let mut out = Zeroizing::new(Vec::with_capacity(body.len()));
        for (i, chunk) in chunks.iter().enumerate() {
            let nonce = chunk_nonce(&prefix, i, i + 1 == chunks.len()).ok_or(Error::Format)?;
            let plain = c.decrypt(&nonce, Payload { msg: chunk, aad }).map_err(|_| Error::Decrypt)?;
            out.extend_from_slice(&plain);
        }
        Ok(out)
    }
}

fn chunk_nonce(prefix: &[u8; PREFIX_LEN], index: usize, last: bool) -> Option<XNonce> {
    let mut n = [0u8; NONCE_LEN];
    n[..PREFIX_LEN].copy_from_slice(prefix);
    n[PREFIX_LEN..PREFIX_LEN + 4].copy_from_slice(&u32::try_from(index).ok()?.to_be_bytes());
    n[NONCE_LEN - 1] = u8::from(last);
    Some(XNonce::from(n))
}

/// Argon2id cost, stored next to each password-wrapped key so it can be raised later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    /// OWASP's recommendation for Argon2id (2025): 19 MiB, 2 passes.
    pub const DEFAULT: Self = Self { m_kib: 19 * 1024, t: 2, p: 1 };
    /// Only for tests.
    pub const INSECURE_FAST: Self = Self { m_kib: 8, t: 1, p: 1 };
}

/// A data key wrapped under a password.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasswordWrapped {
    pub kdf: KdfParams,
    pub salt: [u8; 16],
    pub sealed: Vec<u8>,
}

const WRAP_AAD: &[u8] = b"uwudocs data key v1";

fn derive(password: &[u8], salt: &[u8; 16], kdf: KdfParams) -> Result<Key, Error> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32)).map_err(|_| Error::Params)?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, &mut out)
        .map_err(|_| Error::Params)?;
    let key = Key(out);
    out.zeroize();
    Ok(key)
}

impl PasswordWrapped {
    pub fn wrap(data_key: &Key, password: &[u8], kdf: KdfParams) -> Result<Self, Error> {
        let salt = random();
        let kek = derive(password, &salt, kdf)?;
        Ok(Self { kdf, salt, sealed: kek.seal(WRAP_AAD, &data_key.0) })
    }

    pub fn unwrap(&self, password: &[u8]) -> Result<Key, Error> {
        let kek = derive(password, &self.salt, self.kdf)?;
        key_from(&kek.open(WRAP_AAD, &self.sealed)?)
    }
}

fn key_from(bytes: &[u8]) -> Result<Key, Error> {
    Ok(Key(bytes.try_into().map_err(|_| Error::Format)?))
}

/// The printed recovery key: 256 random bits, shown as Base32 in groups of four.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct RecoveryKey(Key);

impl RecoveryKey {
    pub fn generate() -> Self {
        Self(Key::generate())
    }

    pub fn to_display(&self) -> Zeroizing<String> {
        let b32 = Zeroizing::new(data_encoding::BASE32_NOPAD.encode(&self.0.0));
        let groups: Vec<&str> = b32.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).expect("ascii")).collect();
        Zeroizing::new(groups.join("-"))
    }

    /// Accepts what a person types: any case, with or without dashes and spaces.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let clean: Zeroizing<String> =
            Zeroizing::new(text.chars().filter(|c| !matches!(c, '-' | ' ')).flat_map(char::to_uppercase).collect());
        let bytes = Zeroizing::new(data_encoding::BASE32_NOPAD.decode(clean.as_bytes()).map_err(|_| Error::Format)?);
        Ok(Self(key_from(&bytes)?))
    }

    /// The recovery key is full-entropy, so it encrypts the data key directly.
    pub fn wrap(&self, data_key: &Key) -> Vec<u8> {
        self.0.seal(WRAP_AAD, &data_key.0)
    }

    pub fn unwrap(&self, sealed: &[u8]) -> Result<Key, Error> {
        key_from(&self.0.open(WRAP_AAD, sealed)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_roundtrip_and_aad_binding() {
        let k = Key::generate();
        let s = k.seal(b"doc-1", b"Rechnung 42,00 EUR");
        assert_eq!(&**k.open(b"doc-1", &s).unwrap(), b"Rechnung 42,00 EUR");
        assert_eq!(k.open(b"doc-2", &s).unwrap_err(), Error::Decrypt);
        assert_eq!(Key::generate().open(b"doc-1", &s).unwrap_err(), Error::Decrypt);
        assert_eq!(k.open(b"doc-1", &s[..10]).unwrap_err(), Error::Format);
    }

    #[test]
    fn chunked_roundtrip_at_boundaries() {
        let k = Key::generate();
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK] {
            let data: Vec<u8> = (0..len).map(|i| i as u8).collect();
            let ct = k.encrypt_chunked(b"d", &data);
            assert_eq!(&**k.decrypt_chunked(b"d", &ct).unwrap(), &data[..], "len {len}");
        }
    }

    #[test]
    fn chunked_detects_truncation_and_tampering() {
        let k = Key::generate();
        let data = vec![7u8; 2 * CHUNK + 5];
        let ct = k.encrypt_chunked(b"d", &data);
        // Dropping the last chunk leaves a full-looking stream whose last chunk is not marked last.
        let truncated = &ct[..PREFIX_LEN + 2 * (CHUNK + TAG_LEN)];
        assert_eq!(k.decrypt_chunked(b"d", truncated).unwrap_err(), Error::Decrypt);
        let mut flipped = ct.clone();
        flipped[PREFIX_LEN + 3] ^= 1;
        assert_eq!(k.decrypt_chunked(b"d", &flipped).unwrap_err(), Error::Decrypt);
        assert_eq!(k.decrypt_chunked(b"other", &ct).unwrap_err(), Error::Decrypt);
    }

    #[test]
    fn password_wrap() {
        let dk = Key::generate();
        let w = PasswordWrapped::wrap(&dk, b"hunter2", KdfParams::INSECURE_FAST).unwrap();
        assert_eq!(w.unwrap(b"hunter2").unwrap().0, dk.0);
        assert_eq!(w.unwrap(b"hunter3").unwrap_err(), Error::Decrypt);
    }

    #[test]
    fn recovery_key_roundtrip_through_typing() {
        let dk = Key::generate();
        let rk = RecoveryKey::generate();
        let sealed = rk.wrap(&dk);
        let typed = rk.to_display().to_lowercase().replace('-', " ");
        assert_eq!(RecoveryKey::parse(&typed).unwrap().unwrap(&sealed).unwrap().0, dk.0);
        assert!(RecoveryKey::parse("ABCD-EFGH").is_err());
        assert_eq!(RecoveryKey::generate().unwrap(&sealed).unwrap_err(), Error::Decrypt);
    }
}
