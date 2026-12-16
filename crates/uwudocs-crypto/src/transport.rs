//! Encryption between app and server on top of TLS (HPKE, RFC 9180: X25519, HKDF-SHA256,
//! ChaCha20-Poly1305). The app seals each request to the server's long-term public key, which it
//! pins on first contact; the reply is sealed with a key exported from that same HPKE context, so
//! only the app that sent the request can read it. A TLS-terminating proxy sees ciphertext only.

use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
use zeroize::Zeroizing;

use crate::{Error, Key};

type K = X25519HkdfSha256;
const INFO: &[u8] = b"uwudocs transport v1";
const ENC_LEN: usize = 32;
const REQUEST_AAD: &[u8] = b"request";
const RESPONSE_AAD: &[u8] = b"response";

/// An opened request: plaintext, the key for the reply, and the per-request encapsulated key.
pub type Opened = (Zeroizing<Vec<u8>>, ResponseKey, [u8; ENC_LEN]);

/// The server's long-term transport key pair.
pub struct ServerKey {
    sk: <K as Kem>::PrivateKey,
    pk: <K as Kem>::PublicKey,
}

impl ServerKey {
    pub fn generate() -> Self {
        let (sk, pk) = K::gen_keypair();
        Self { sk, pk }
    }

    pub fn from_secret_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let sk = <K as Kem>::PrivateKey::from_bytes(bytes).map_err(|_| Error::Format)?;
        let pk = K::sk_to_pk(&sk);
        Ok(Self { sk, pk })
    }

    pub fn secret_bytes(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(self.sk.to_bytes().to_vec())
    }

    pub fn public_bytes(&self) -> Vec<u8> {
        self.pk.to_bytes().to_vec()
    }

    /// Opens a request. Returns the plaintext, the key to seal the reply with, and the
    /// encapsulated key, which is unique per request (for replay detection).
    pub fn open_request(&self, wire: &[u8]) -> Result<Opened, Error> {
        if wire.len() < ENC_LEN {
            return Err(Error::Format);
        }
        let (enc_bytes, ct) = wire.split_at(ENC_LEN);
        let enc = <K as Kem>::EncappedKey::from_bytes(enc_bytes).map_err(|_| Error::Format)?;
        let mut ctx = hpke::setup_receiver::<ChaCha20Poly1305, HkdfSha256, K>(&OpModeR::Base, &self.sk, &enc, INFO)
            .map_err(|_| Error::Decrypt)?;
        let plain = ctx.open(ct, REQUEST_AAD).map_err(|_| Error::Decrypt)?;
        let mut rk = [0u8; 32];
        ctx.export(RESPONSE_AAD, &mut rk).map_err(|_| Error::Decrypt)?;
        Ok((Zeroizing::new(plain), ResponseKey(Key(rk)), enc_bytes.try_into().map_err(|_| Error::Format)?))
    }
}

/// Seals a request to the server's public key. Returns the bytes to send and the key that opens
/// the reply.
pub fn seal_request(server_public: &[u8], plaintext: &[u8]) -> Result<(Vec<u8>, ResponseKey), Error> {
    let pk = <K as Kem>::PublicKey::from_bytes(server_public).map_err(|_| Error::Format)?;
    let (enc, mut ctx) =
        hpke::setup_sender::<ChaCha20Poly1305, HkdfSha256, K>(&OpModeS::Base, &pk, INFO).map_err(|_| Error::Format)?;
    let ct = ctx.seal(plaintext, REQUEST_AAD).map_err(|_| Error::Format)?;
    let mut rk = [0u8; 32];
    ctx.export(RESPONSE_AAD, &mut rk).map_err(|_| Error::Format)?;
    Ok(([enc.to_bytes().as_slice(), &ct].concat(), ResponseKey(Key(rk))))
}

/// Seals and opens the one reply to one request.
#[derive(Debug)]
pub struct ResponseKey(Key);

impl ResponseKey {
    pub fn seal(&self, plaintext: &[u8]) -> Vec<u8> {
        self.0.encrypt_chunked(RESPONSE_AAD, plaintext)
    }

    pub fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.0.decrypt_chunked(RESPONSE_AAD, sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_and_response_roundtrip() {
        let server = ServerKey::from_secret_bytes(&ServerKey::generate().secret_bytes()).unwrap();
        let (wire, client_rk) = seal_request(&server.public_bytes(), b"GET /api/documents").unwrap();
        let (plain, server_rk, enc) = server.open_request(&wire).unwrap();
        assert_eq!(&**plain, b"GET /api/documents");
        assert_eq!(&enc[..], &wire[..ENC_LEN]);
        let reply = server_rk.seal(b"{\"documents\":[]}");
        assert_eq!(&**client_rk.open(&reply).unwrap(), b"{\"documents\":[]}");
    }

    #[test]
    fn other_server_or_tampering_fails() {
        let server = ServerKey::generate();
        let (mut wire, rk) = seal_request(&server.public_bytes(), b"x").unwrap();
        assert_eq!(ServerKey::generate().open_request(&wire).unwrap_err(), Error::Decrypt);
        let last = wire.len() - 1;
        wire[last] ^= 1;
        assert_eq!(server.open_request(&wire).unwrap_err(), Error::Decrypt);
        // A reply sealed for another request does not open.
        let (_, other) = seal_request(&server.public_bytes(), b"y").unwrap();
        assert!(rk.open(&other.seal(b"z")).is_err());
    }
}
