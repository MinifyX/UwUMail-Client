//! Signed-mail verification across the shapes seen in the wild: inline cleartext,
//! PGP/MIME with quoted-printable headers and body, and real Debian LTS notices
//! signed by subkeys. Each fixture is paired with its own key.

use uumail_core::pgp;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pgp-fixtures/");

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}{name}")).unwrap()
}

fn key(name: &str) -> pgp::PgpKey {
    pgp::parse_public_key(&String::from_utf8(fixture(name)).unwrap()).unwrap()
}

fn verified(status: pgp::PgpVerifyStatus) -> bool {
    matches!(status, pgp::PgpVerifyStatus::Verified { .. })
}

#[test]
fn generated_binary_mime_with_qp_verifies() {
    let raw = fixture("mime-qp-signed.eml");
    assert!(verified(pgp::verify_mime(&raw, &[key("mime-qp-key.asc")])));
}

#[test]
fn real_dla4954_pgp_mime_verifies() {
    let raw = fixture("dla4954.eml");
    let status = pgp::verify_mime(&raw, &[key("dla4954-key.asc")]);
    println!("DLA-4954: {:?}", status);
    assert!(verified(status));
}

#[test]
fn real_dla4952_inline_verifies() {
    let raw = fixture("dla4952.eml");
    let armor = pgp::armored_from_raw(&raw).unwrap();
    assert!(verified(pgp::verify(&armor, &[key("dla4952-key.asc")])));
}

#[test]
fn wrong_key_is_reported_as_unknown() {
    let raw = fixture("dla4954.eml");
    assert!(matches!(pgp::verify_mime(&raw, &[key("dla4952-key.asc")]), pgp::PgpVerifyStatus::UnknownKey { .. }));
}

#[test]
fn tampered_mime_body_is_invalid() {
    let mut raw = fixture("dla4954.eml");
    // Flip a byte in the signed first MIME part (inside the dashed advisory block).
    let at = raw.windows(b"Debian LTS Advisory".len()).position(|w| w == b"Debian LTS Advisory").unwrap();
    raw[at] = b'X';
    // Either Invalid or UnknownKey is acceptable; it must never be Verified.
    assert!(!verified(pgp::verify_mime(&raw, &[key("dla4954-key.asc")])));
}
