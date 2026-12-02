//! Cryptographic primitives: password KDF, vault-key wrapping, and block AEAD.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};
use rand::{RngCore, rngs::OsRng};
use zeroize::Zeroizing;

use crate::error::{Error, ErrorKind, Result};
use crate::header::{KdfParams, KeyLock};

fn argon2(params: &KdfParams) -> Result<Argon2<'static>> {
    let p = Params::new(params.memory_kib, params.time_cost, params.parallelism, Some(32))
        .map_err(|e| Error::new(ErrorKind::Crypto("argon2 params"), e.to_string()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, p))
}

/// Derive a 32-byte wrapping key from a password for a specific lock salt.
fn password_key(password: &[u8], salt: &[u8], params: &KdfParams) -> Result<[u8; 32]> {
    let mut key = [0u8; 32];
    argon2(params)?
        .hash_password_into(password, salt, &mut key)
        .map_err(|e| Error::new(ErrorKind::Crypto("argon2"), e.to_string()))?;
    Ok(key)
}

fn aead(key: &[u8; 32]) -> Result<XChaCha20Poly1305> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|_| Error::new(ErrorKind::Crypto("aead key"), "bad key length"))
}

fn random_nonce() -> [u8; 24] {
    let mut n = [0u8; 24];
    OsRng.fill_bytes(&mut n);
    n
}

/// Wrap the vault key for a password lock.
pub fn wrap_password(vault_key: &[u8; 32], password: &[u8], params: &KdfParams) -> Result<KeyLock> {
    let salt = {
        let mut s = vec![0u8; 16];
        OsRng.fill_bytes(&mut s);
        s
    };
    let key = Zeroizing::new(password_key(password, &salt, params)?);
    let nonce = random_nonce();
    let ciphertext = aead(&key)?
        .encrypt(XNonce::from_slice(&nonce), vault_key.as_slice())
        .map_err(|_| Error::new(ErrorKind::Crypto("wrap"), "could not wrap vault key"))?;
    Ok(KeyLock::Password { salt, nonce: nonce.to_vec(), ciphertext })
}

/// Unwrap a vault key from a password lock. Wrong password yields WrongPassword.
pub fn unwrap_password(lock: &KeyLock, password: &[u8], params: &KdfParams) -> Result<[u8; 32]> {
    let (salt, nonce, ciphertext) = match lock {
        KeyLock::Password { salt, nonce, ciphertext } => (salt, nonce, ciphertext),
        _ => return Err(Error::new(ErrorKind::InvalidContainer, "not a password lock")),
    };
    let key = Zeroizing::new(password_key(password, salt, params)?);
    let plain = aead(&key)?
        .decrypt(XNonce::from_slice(nonce), ciphertext.as_slice())
        .map_err(|_| Error::new(ErrorKind::WrongPassword, "wrong password"))?;
    let mut out = [0u8; 32];
    if plain.len() != 32 {
        return Err(Error::new(ErrorKind::WrongPassword, "wrong password"));
    }
    out.copy_from_slice(&plain);
    Ok(out)
}

/// Wrap/unwrap with an arbitrary 32-byte key (keyring / recovery lock).
pub fn wrap_raw(vault_key: &[u8; 32], wrapping_key: &[u8; 32]) -> Result<KeyLock> {
    let nonce = random_nonce();
    let ciphertext = aead(wrapping_key)?
        .encrypt(XNonce::from_slice(&nonce), vault_key.as_slice())
        .map_err(|_| Error::new(ErrorKind::Crypto("wrap"), "could not wrap vault key"))?;
    Ok(KeyLock::Keyring { nonce: nonce.to_vec(), ciphertext })
}

pub fn unwrap_raw(lock: &KeyLock, wrapping_key: &[u8; 32]) -> Result<[u8; 32]> {
    let (nonce, ciphertext) = match lock {
        KeyLock::Keyring { nonce, ciphertext } | KeyLock::Recovery { nonce, ciphertext } => (nonce, ciphertext),
        _ => return Err(Error::new(ErrorKind::InvalidContainer, "not a raw-key lock")),
    };
    let plain = aead(wrapping_key)?
        .decrypt(XNonce::from_slice(nonce), ciphertext.as_slice())
        .map_err(|_| Error::new(ErrorKind::WrongPassword, "could not unwrap vault key"))?;
    let mut out = [0u8; 32];
    if plain.len() != 32 {
        return Err(Error::new(ErrorKind::WrongPassword, "could not unwrap vault key"));
    }
    out.copy_from_slice(&plain);
    Ok(out)
}

/// Derive the key used to encrypt block contents from the vault key + salt.
pub fn block_key(vault_key: &[u8; 32], salt: &[u8]) -> Result<[u8; 32]> {
    use hkdf::Hkdf;
    use sha2::Sha512;
    let hk = Hkdf::<Sha512>::new(Some(salt), vault_key);
    let mut key = [0u8; 32];
    hk.expand(b"uumail-vault/block", &mut key)
        .map_err(|_| Error::new(ErrorKind::Crypto("hkdf"), "could not derive block key"))?;
    Ok(key)
}

/// Encrypt one block: XChaCha20-Poly1305 with a fresh random nonce.
pub fn encrypt_block(key: &[u8; 32], plaintext: &[u8]) -> Result<(Vec<u8> /*nonce*/, Vec<u8> /*ciphertext*/)> {
    let nonce = random_nonce();
    let ciphertext = aead(key)?
        .encrypt(XNonce::from_slice(&nonce), plaintext)
        .map_err(|_| Error::new(ErrorKind::Crypto("encrypt"), "could not encrypt block"))?;
    Ok((nonce.to_vec(), ciphertext))
}

/// Decrypt one block; failures (wrong key or tamper) are reported as Corrupt.
pub fn decrypt_block(key: &[u8; 32], nonce: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
    if nonce.len() != 24 {
        return Err(Error::new(ErrorKind::Corrupt, "bad nonce length"));
    }
    aead(key)?
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map_err(|_| Error::new(ErrorKind::Corrupt, "block authentication failed"))
}
