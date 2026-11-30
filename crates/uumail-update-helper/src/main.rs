//! Password-free installer for signed UUMail .deb updates. See README.md.
//!
//! This program is invoked by polkit as root. It treats every argument and every byte
//! of its environment as hostile: only a signed .deb in this user's private updates
//! folder with a newer version than the installed package is accepted.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use base64::Engine as _;

/// UUMail's updater public key (the same one in tauri.conf.json and release-feeds.mjs).
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDVCMkU2NzFBNzFBMTRGREQKUldUZFQ2RnhHbWN1VzRVNitxYmd2Z3BLbnNaNkhUVVZ6ZW0xRkg0Z1NIc1lxUk0wRXZaOEt5STcK";
const ARCH: &str = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
const UPDATE_DIR_PREFIX: &str = "/var/tmp/uumail-update-";

fn fail(message: &str) -> ExitCode {
    eprintln!("uumail-update-helper: {message}");
    ExitCode::FAILURE
}

fn decode(text: &str) -> Option<String> {
    let raw = base64::engine::general_purpose::STANDARD.decode(text.trim()).ok()?;
    String::from_utf8(raw).ok()
}

/// The version parsed from a signed file name `UUMail-<version>-linux-<arch>.deb`.
fn version_from_name(name: &str) -> Option<(String, String)> {
    let file = name.strip_prefix("UUMail-")?.strip_suffix(&format!("-linux-{ARCH}.deb"))?;
    if file.is_empty() || file.len() > 40 || file.chars().any(|c| c.is_control()) {
        return None;
    }
    // Accept the same shape as the app's semver check: digits.digits.digits, optional suffix.
    let core = file.split('-').next().unwrap_or_default();
    let mut parts = core.split('.');
    let (Some(a), Some(b), Some(c), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    if [a, b, c].iter().any(|p| p.is_empty() || !p.chars().all(|ch| ch.is_ascii_digit())) {
        return None;
    }
    let key = format!("{a}.{b}.{c}");
    let suffix = file.strip_prefix(&key).unwrap_or_default().trim_start_matches('-');
    Some((key, suffix.to_string()))
}

fn installed_version() -> Option<String> {
    let out =
        std::process::Command::new("/usr/bin/dpkg-query").args(["-W", "-f=${Version}", "uumail"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    // Debian versions can carry a revision (`0.12.1-1`); we compare only the upstream part.
    let raw = String::from_utf8(out.stdout).ok()?;
    let upstream = raw.split('-').next().unwrap_or_default().to_string();
    (!upstream.is_empty()).then_some(upstream)
}

fn newer(candidate: &str, installed: &str) -> bool {
    let nums = |v: &str| -> Vec<u64> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (a, b) = (nums(candidate), nums(installed));
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

fn verify(file: &Path, signature: &str) -> Option<String> {
    let pubkey = decode(PUBKEY)?;
    // The app writes the decoded minisign text next to the .deb; `Signature::decode`
    // takes that text (comment lines + base64 blocks), not another base64 layer.
    let key = minisign_verify::PublicKey::decode(&pubkey).ok()?;
    let sig = minisign_verify::Signature::decode(signature).ok()?;
    let bytes = std::fs::read(file).ok()?;
    key.verify(&bytes, &sig, false).ok()?;
    // The trusted comment binds the signature to a versioned file name. The app's
    // release-feeds.mjs signs a copy under exactly that name.
    let trusted = sig.trusted_comment();
    let name = trusted.split('\t').find_map(|part| part.strip_prefix("file:"))?;
    let (version, _suffix) = version_from_name(name)?;
    let installed = installed_version()?;
    newer(&version, &installed).then_some(version)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        return fail("expected <signed.deb> <signature>");
    }
    let file = PathBuf::from(&args[0]);
    let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
        return fail("bad file name");
    };
    if version_from_name(name).is_none() {
        return fail("bad update file name");
    }

    // Only an update staged by this user in its own private folder, never an arbitrary .deb.
    let Ok(uid) = std::env::var("PKEXEC_UID") else {
        return fail("only the update helper (via polkit) may install updates");
    };
    if !uid.chars().all(|c| c.is_ascii_digit()) {
        return fail("bad caller uid");
    }
    let allowed = Path::new(UPDATE_DIR_PREFIX).join(uid).join(name);
    if file != allowed {
        return fail("the update must be in this user's private updates folder");
    }
    // Root owns this path only; no symlink games from the caller.
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
        return fail("symlinks are not allowed");
    }
    let signature = std::fs::read_to_string(&args[1]).unwrap_or_default();
    let Some(version) = verify(&file, &signature) else {
        return fail("signature or version check failed");
    };

    let status = std::process::Command::new("/usr/bin/dpkg")
        .arg("-i")
        .arg(&file)
        .status()
        .map_err(|e| fail(&format!("couldn't run dpkg: {e}")));
    match status {
        Ok(status) if status.success() => {
            println!("UUMail {version} installed");
            ExitCode::SUCCESS
        }
        Ok(status) => fail(&format!("dpkg failed with {status}")),
        Err(code) => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_our_update_names() {
        assert_eq!(version_from_name(&format!("UUMail-26.11.5-linux-{ARCH}.deb")).unwrap().0, "26.11.5");
        assert_eq!(version_from_name(&format!("UUMail-26.11.5-beta.1-linux-{ARCH}.deb")).unwrap().0, "26.11.5");
        assert!(version_from_name("evil.deb").is_none());
        assert!(version_from_name(&format!("UUMail-26.11.5-linux-wrong.deb")).is_none());
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(newer("26.11.5", "26.11.4"));
        assert!(newer("27.1.1", "26.99.99"));
        assert!(!newer("26.11.4", "26.11.4"));
        assert!(!newer("26.11.3", "26.11.4"));
    }
}
