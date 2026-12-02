//! Signed, offline-verifiable license files for UUMail enterprise features.
//!
//! A license is a small JSON document:
//! ```json
//! {"payload": {...}, "sig": "<base64 of 64-byte Ed25519 signature>"}
//! ```
//! The signature covers the exact bytes of the `payload` object as serialized by
//! this crate (field order fixed by the struct). Verification never calls home.

pub mod error;

use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::error::{Error, ErrorKind, Result};

/// Feature names a license can grant. Unknown names are ignored (forward compatible),
/// but `allows` only ever returns true for features we actually implement.
pub const FEATURE_LOCAL_VAULT: &str = "local_vault";
pub const FEATURE_RECOVERY_KEY: &str = "recovery_key";
pub const FEATURE_AUDIT: &str = "audit";

/// The signed part of a license.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payload {
    pub v: u32,
    /// Opaque license id.
    pub id: String,
    /// Customer / organization name.
    pub customer: String,
    /// Edition label, e.g. "pro" or "enterprise".
    pub edition: String,
    /// Granted features.
    pub features: Vec<String>,
    /// Unix seconds when issued (trusted: signed by us).
    pub issued_at: i64,
    /// Unix seconds when the subscription ends. 0 = no expiry.
    pub expires_at: i64,
    /// Optional machine binding. Empty = not bound.
    #[serde(default)]
    pub machine: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseFile {
    pub payload: Payload,
    /// Base64 (standard alphabet, padded) of the 64-byte Ed25519 signature.
    pub sig: String,
}

/// A verified license. Construct only via [`verify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct License {
    pub payload: Payload,
}

impl License {
    /// Whether a feature is granted and the license is unexpired at `now`.
    pub fn allows(&self, feature: &str, now: i64) -> bool {
        if self.payload.expires_at != 0 && now > self.payload.expires_at {
            return false;
        }
        self.payload.features.iter().any(|f| f == feature)
    }

    pub fn expired(&self, now: i64) -> bool {
        self.payload.expires_at != 0 && now > self.payload.expires_at
    }
}

/// Verify a license file against the built-in public key.
///
/// `machine_id`: if the license is hardware-bound, this must match its `machine`
/// field. Pass `None` to skip the check (used by the offline activation flow
/// before binding, and by tests).
pub fn verify(bytes: &[u8], public_key: &[u8; 32], machine_id: Option<&str>, now: i64) -> Result<License> {
    let file: LicenseFile =
        serde_json::from_slice(bytes).map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    if file.payload.v != 1 {
        return Err(Error::new(ErrorKind::Malformed, "unsupported license version"));
    }
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(&file.sig)
        .map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    let sig_array: [u8; 64] =
        sig_bytes.try_into().map_err(|_| Error::new(ErrorKind::Malformed, "bad signature length"))?;
    let verifying =
        VerifyingKey::from_bytes(public_key).map_err(|_| Error::new(ErrorKind::BadSignature, "bad public key"))?;
    let signed = serde_json::to_vec(&file.payload).map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    verifying
        .verify(&signed, &Signature::from_bytes(&sig_array))
        .map_err(|_| Error::new(ErrorKind::BadSignature, "license signature did not verify"))?;

    if !file.payload.machine.is_empty()
        && let Some(id) = machine_id
        && file.payload.machine != id
    {
        return Err(Error::new(ErrorKind::WrongMachine, "license is bound to another machine"));
    }

    let license = License { payload: file.payload };
    if license.expired(now) {
        return Err(Error::new(ErrorKind::Expired, "license has expired"));
    }
    Ok(license)
}

/// Verify a license and return it even if expired, for the read-only downgrade path.
/// Signature and machine binding are still checked; only expiry is ignored.
pub fn verify_allowing_expired(bytes: &[u8], public_key: &[u8; 32], machine_id: Option<&str>) -> Result<License> {
    let file: LicenseFile =
        serde_json::from_slice(bytes).map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    if file.payload.v != 1 {
        return Err(Error::new(ErrorKind::Malformed, "unsupported license version"));
    }
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(&file.sig)
        .map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    let sig_array: [u8; 64] =
        sig_bytes.try_into().map_err(|_| Error::new(ErrorKind::Malformed, "bad signature length"))?;
    let verifying =
        VerifyingKey::from_bytes(public_key).map_err(|_| Error::new(ErrorKind::BadSignature, "bad public key"))?;
    let signed = serde_json::to_vec(&file.payload).map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    verifying
        .verify(&signed, &Signature::from_bytes(&sig_array))
        .map_err(|_| Error::new(ErrorKind::BadSignature, "license signature did not verify"))?;
    if !file.payload.machine.is_empty()
        && let Some(id) = machine_id
        && file.payload.machine != id
    {
        return Err(Error::new(ErrorKind::WrongMachine, "license is bound to another machine"));
    }
    Ok(License { payload: file.payload })
}

/// Sign a payload into a license file. Only for the离线签发 tool; the desktop
/// app never calls this (it has no signing key).
pub fn sign(payload: &Payload, signing_key: &[u8; 32]) -> Result<LicenseFile> {
    let key = SigningKey::from_bytes(signing_key);
    let signed = serde_json::to_vec(payload).map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))?;
    let sig = key.sign(&signed);
    Ok(LicenseFile { payload: payload.clone(), sig: base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()) })
}

/// Serialize a license file to JSON bytes (for writing to disk).
pub fn to_bytes(file: &LicenseFile) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(file).map_err(|e| Error::new(ErrorKind::Malformed, e.to_string()))
}

/// Public key compiled into the shipping product at build time. `None` means the
/// build has no license key configured (local-folder creation is then disabled).
/// Inject with `UUMAIL_LICENSE_PUBLIC_KEY=<64 hex chars>` in the release build env.
pub fn built_in_public_key() -> Option<[u8; 32]> {
    const HEX: Option<&str> = option_env!("UUMAIL_LICENSE_PUBLIC_KEY");
    let hex = HEX?;
    if hex.len() != 64 {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, chunk) in (0..hex.len()).step_by(2).enumerate() {
        key[i] = u8::from_str_radix(&hex[chunk..chunk + 2], 16).ok()?;
    }
    Some(key)
}

/// The machine id used for hardware-bound licenses on this device (PC only).
pub fn machine_id() -> String {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default()
    }
    #[cfg(not(target_os = "linux"))]
    {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keypair() -> ([u8; 32], [u8; 32]) {
        let seed = [7u8; 32];
        let signing = SigningKey::from_bytes(&seed);
        (seed, signing.verifying_key().to_bytes())
    }

    fn sample_payload(features: &[&str], expires_at: i64, machine: &str) -> Payload {
        Payload {
            v: 1,
            id: "LIC-001".into(),
            customer: "ACME".into(),
            edition: "enterprise".into(),
            features: features.iter().map(|s| s.to_string()).collect(),
            issued_at: 1000,
            expires_at,
            machine: machine.into(),
        }
    }

    #[test]
    fn valid_license_verifies_and_allows_feature() {
        let (seed, public) = keypair();
        let file = sign(&sample_payload(&[FEATURE_LOCAL_VAULT], 2000, ""), &seed).unwrap();
        let bytes = to_bytes(&file).unwrap();
        let license = verify(&bytes, &public, None, 1500).unwrap();
        assert!(license.allows(FEATURE_LOCAL_VAULT, 1500));
        assert!(!license.allows(FEATURE_AUDIT, 1500));
        assert!(!license.expired(1500));
    }

    #[test]
    fn tampered_payload_is_rejected() {
        let (seed, public) = keypair();
        let mut file = sign(&sample_payload(&[FEATURE_LOCAL_VAULT], 2000, ""), &seed).unwrap();
        file.payload.customer = "EVIL".into();
        let bytes = to_bytes(&file).unwrap();
        match verify(&bytes, &public, None, 1500) {
            Err(e) => assert_eq!(e.kind, ErrorKind::BadSignature),
            Ok(_) => panic!("tampered license accepted"),
        }
    }

    #[test]
    fn wrong_key_is_rejected() {
        let (seed, _) = keypair();
        let other_public = SigningKey::from_bytes(&[3u8; 32]).verifying_key().to_bytes();
        let file = sign(&sample_payload(&[FEATURE_LOCAL_VAULT], 2000, ""), &seed).unwrap();
        let bytes = to_bytes(&file).unwrap();
        assert!(matches!(verify(&bytes, &other_public, None, 1500), Err(e) if e.kind == ErrorKind::BadSignature));
    }

    #[test]
    fn expired_license_rejected_by_verify_but_allowed_for_readonly() {
        let (seed, public) = keypair();
        let file = sign(&sample_payload(&[FEATURE_LOCAL_VAULT], 2000, ""), &seed).unwrap();
        let bytes = to_bytes(&file).unwrap();
        assert!(matches!(verify(&bytes, &public, None, 2500), Err(e) if e.kind == ErrorKind::Expired));
        // The read-only downgrade path still verifies the signature and loads the license.
        let ro = verify_allowing_expired(&bytes, &public, None).unwrap();
        assert!(ro.expired(2500));
        assert!(!ro.allows(FEATURE_LOCAL_VAULT, 2500)); // write gate closed
    }

    #[test]
    fn machine_binding_enforced() {
        let (seed, public) = keypair();
        let file = sign(&sample_payload(&[FEATURE_LOCAL_VAULT], 2000, "MACHINE-A"), &seed).unwrap();
        let bytes = to_bytes(&file).unwrap();
        assert!(verify(&bytes, &public, Some("MACHINE-A"), 1500).is_ok());
        assert!(
            matches!(verify(&bytes, &public, Some("MACHINE-B"), 1500), Err(e) if e.kind == ErrorKind::WrongMachine)
        );
        // None skips the check (offline activation flow).
        assert!(verify(&bytes, &public, None, 1500).is_ok());
    }

    #[test]
    fn malformed_input_rejected() {
        let (_, public) = keypair();
        assert!(matches!(verify(b"not json", &public, None, 1500), Err(e) if e.kind == ErrorKind::Malformed));
    }
}
