//! Signed updates, as the Tauri app has them (apps/desktop/src-tauri/src/updates.rs), on the same
//! feeds, signatures and setup: so the native UwUMail can take the Tauri app's place without a
//! release of its own.
//!
//! Twenty seconds after the start and then every six hours, UwUMail reads the feed of its channel
//! (`stable.json`, or `beta.json` for a beta), downloads the setup of a newer version, checks its
//! minisign signature against the release key and that the signature names that version's setup
//! (`file:UwUMail-Setup-<version>.exe`), and keeps it in the updates folder. The tray then offers
//! "Restart to update"; otherwise the next start hands over to the setup (`--update`). Only the
//! program the setup installed updates itself (`super::installed`), never a build from `target`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::Signal;

/// The `updates` branch of the public repo, written by the release workflow.
const FEED: &str = "https://raw.githubusercontent.com/MinifyX/UwUMail-Client/updates";
/// The release key (`plugins.updater.pubkey` in apps/desktop/src-tauri/tauri.conf.json).
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJBOUExM0JDNkIxNjZCNzQKUldSMGF4WnJ2Qk9hS3BnUnYxV3RmbyszTC9QSTI0MkZaTm5TbmNMSktRZFhjT0lWTXcvK2JXZDMK";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const PENDING: &str = "pending.json";
/// The feed's key for this build; fixed when UwUMail is built, so an x64 UwUMail on an ARM PC
/// keeps the x64 setup.
const PLATFORM: &str = if cfg!(target_arch = "aarch64") { "windows-aarch64" } else { "windows-x86_64" };

/// A downloaded update waiting to be installed. The same file as the Tauri app's `pending.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub file: PathBuf,
    #[serde(default)]
    pub signature: String,
}

/// The feed, in Tauri's updater format.
#[derive(Deserialize)]
struct Feed {
    version: String,
    notes: Option<String>,
    platforms: std::collections::HashMap<String, Download>,
}

#[derive(Deserialize)]
struct Download {
    signature: String,
    url: String,
}

static READY: Mutex<Option<ReadyUpdate>> = Mutex::new(None);

fn current_version() -> semver::Version {
    semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate's version is semver")
}

fn is_newer(version: &str) -> bool {
    semver::Version::parse(version.trim_start_matches('v')).is_ok_and(|v| v > current_version())
}

/// A beta stays on Beta, everything else on Stable (the Tauri app's default).
fn feed_url() -> String {
    let channel = if env!("CARGO_PKG_VERSION").contains('-') { "beta" } else { "stable" };
    format!("{FEED}/{channel}.json")
}

/// `%LOCALAPPDATA%\app.uwumail.desktop\updates`, where the Tauri app keeps its updates too.
fn updates_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|dir| dir.is_absolute())?;
    Some(local.join(super::APP_ID).join("updates"))
}

fn setup_file(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("UwUMail-Setup-{version}.exe"))
}

/// The name the signature of `version`'s setup carries (scripts/release-feeds.mjs `signedName`).
fn release_file_name(version: &str) -> String {
    if cfg!(target_arch = "aarch64") {
        format!("UwUMail-Setup-{version}-arm64.exe")
    } else {
        format!("UwUMail-Setup-{version}.exe")
    }
}

/// Whether a trusted comment (`timestamp:…<tab>file:<name>`) names the setup of `version`. The
/// feed's version isn't signed, the comment is: without this an altered feed could hand out an
/// older setup, validly signed, as a newer one.
fn signed_for_version(trusted_comment: &str, version: &str) -> bool {
    let expected = release_file_name(version);
    trusted_comment.split('\t').any(|part| part.strip_prefix("file:") == Some(expected.as_str()))
}

fn decode_base64(text: &str) -> Option<String> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(text.trim()).ok().and_then(|raw| String::from_utf8(raw).ok())
}

/// Checks a setup against the release key, and that the signature was made for this version.
fn verify(bytes: &[u8], signature: &str, version: &str) -> bool {
    let Some(key) = decode_base64(PUBKEY).and_then(|text| minisign_verify::PublicKey::decode(&text).ok()) else {
        return false;
    };
    let Some(signature) = decode_base64(signature).and_then(|text| minisign_verify::Signature::decode(&text).ok())
    else {
        return false;
    };
    key.verify(bytes, &signature, false).is_ok() && signed_for_version(signature.trusted_comment(), version)
}

/// A waiting update, if it is where UwUMail put it and still carries a valid signature.
/// `pending.json` lies in a folder any program of the user can write to, so neither the path in
/// it nor the file is trusted blindly.
fn read_pending() -> Option<ReadyUpdate> {
    let dir = updates_dir()?;
    let update: ReadyUpdate = serde_json::from_slice(&std::fs::read(dir.join(PENDING)).ok()?).ok()?;
    semver::Version::parse(&update.version).ok()?;
    let expected = setup_file(&dir, &update.version);
    if update.file != expected {
        return None;
    }
    let bytes = std::fs::read(&expected).ok()?;
    verify(&bytes, &update.signature, &update.version).then_some(update)
}

/// Starts the setup to replace this UwUMail, which then quits.
fn hand_over(update: &ReadyUpdate) -> Result<(), String> {
    // One attempt per download: a setup that refuses must not be started on every start.
    if let Some(dir) = update.file.parent() {
        let _ = std::fs::remove_file(dir.join(PENDING));
    }
    let pid = std::process::id().to_string();
    std::process::Command::new(&update.file)
        .args(["--update", "--wait-pid", pid.as_str(), "--relaunch"])
        .spawn()
        .map(drop)
        .map_err(|e| format!("Das Update ließ sich nicht starten: {e}"))
}

/// First thing on start: installs a waiting update, or cleans up after one. `true` when UwUMail
/// must quit because the setup takes over.
pub fn apply_pending_on_start() -> bool {
    if !super::installed() {
        return false;
    }
    match read_pending() {
        Some(update) if is_newer(&update.version) => hand_over(&update).is_ok(),
        _ => {
            if let Some(dir) = updates_dir() {
                let _ = std::fs::remove_dir_all(dir);
            }
            false
        }
    }
}

/// "Restart to update": hands over to the waiting setup; the caller quits.
pub fn install_now() -> Result<(), String> {
    if READY.lock().unwrap_or_else(PoisonError::into_inner).is_none() {
        return Err("Es wartet kein Update.".into());
    }
    // Read back from disk, so the signature is checked on the file that runs.
    let update = read_pending().ok_or("Das heruntergeladene Update ist beschädigt.")?;
    hand_over(&update)
}

/// Looks for updates in the background for as long as UwUMail runs.
pub fn start() {
    if !super::installed() {
        return;
    }
    if let Some(update) = read_pending().filter(|update| is_newer(&update.version)) {
        let version = update.version.clone();
        *READY.lock().unwrap_or_else(PoisonError::into_inner) = Some(update);
        super::send(Signal::UpdateReady(version));
    }
    let started = std::thread::Builder::new().name("uwumail-updates".into()).spawn(|| {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(err) => return crate::body::log(&format!("no updates: {err}")),
        };
        std::thread::sleep(FIRST_CHECK_AFTER);
        loop {
            match runtime.block_on(check()) {
                Ok(Some(version)) => super::send(Signal::UpdateReady(version)),
                Ok(None) => {}
                Err(err) => crate::body::log(&format!("update check: {err}")),
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
    if let Err(err) = started {
        crate::body::log(&format!("no updates: {err}"));
    }
}

/// Looks for a newer version and downloads it; its number when one is newly waiting.
async fn check() -> Result<Option<String>, String> {
    if READY.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
        return Ok(None);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(concat!("UwUMail/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let feed: Feed = client
        .get(feed_url())
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let version = feed.version.trim_start_matches('v').to_string();
    if !is_newer(&version) {
        return Ok(None);
    }
    let download = feed.platforms.get(PLATFORM).ok_or_else(|| format!("no {PLATFORM} in the feed"))?;
    if !download.url.starts_with("https://") {
        return Err("the update isn't on https".into());
    }
    let bytes = client
        .get(&download.url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    if !verify(&bytes, &download.signature, &version) {
        return Err(format!("the update to {version} isn't signed for that version"));
    }
    let dir = updates_dir().ok_or("no folder for updates")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = setup_file(&dir, &version);
    let _ = std::fs::remove_file(&file);
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    let update =
        ReadyUpdate { version: version.clone(), notes: feed.notes, file, signature: download.signature.clone() };
    std::fs::write(dir.join(PENDING), serde_json::to_vec(&update).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    *READY.lock().unwrap_or_else(PoisonError::into_inner) = Some(update);
    Ok(Some(version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_the_releases() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../desktop/src-tauri/tauri.conf.json")).unwrap();
        assert_eq!(config["plugins"]["updater"]["pubkey"], PUBKEY);
        assert!(decode_base64(PUBKEY).and_then(|text| minisign_verify::PublicKey::decode(&text).ok()).is_some());
    }

    #[test]
    fn signatures_must_name_the_version_they_were_made_for() {
        let comment = |version: &str| format!("timestamp:1789548634\tfile:{}", release_file_name(version));
        assert!(signed_for_version(&comment("0.3.0-beta.1"), "0.3.0-beta.1"));
        assert!(!signed_for_version(&comment("0.2.0"), "0.3.0"), "an older update under a newer number");
        assert!(!signed_for_version("timestamp:1789548634", "0.3.0"));
        assert!(!signed_for_version(&format!("timestamp:1\tfile:x{}", release_file_name("0.3.0")), "0.3.0"));
        if cfg!(target_arch = "x86_64") {
            // As the release of 0.2.0-beta.3 signed it.
            assert!(signed_for_version("timestamp:1789548634\tfile:UwUMail-Setup-0.2.0-beta.3.exe", "0.2.0-beta.3"));
            assert!(!signed_for_version("timestamp:1\tfile:UwUMail-Setup-0.4.0-arm64.exe", "0.4.0"), "the ARM setup");
        }
    }

    #[test]
    fn a_wrong_signature_is_refused() {
        assert!(!verify(b"setup", "", "1.0.0"));
        assert!(!verify(b"setup", "bm90IGEgc2lnbmF0dXJl", "1.0.0"));
    }

    #[test]
    fn only_newer_versions() {
        assert!(is_newer("99.0.0"));
        assert!(!is_newer("0.0.1"));
        assert!(!is_newer(env!("CARGO_PKG_VERSION")));
        assert!(!is_newer("not a version"));
    }
}
