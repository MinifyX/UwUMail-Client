//! Updates on Android, like on Windows: look for a new version on the `updates`
//! branch of the public repo, download the APK quietly and let the UI offer it.
//! Android itself refuses an APK that isn't signed with UwUMail's key, the
//! checksum from the feed guards against broken downloads.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use uwumail_core::{Error, Result};

use crate::bridge;

const FEED: &str = "https://raw.githubusercontent.com/MinifyX/UwUMail-Client/updates";
/// Where the feed's APK must come from: this repo's release of exactly that version.
const RELEASES: &str = "https://github.com/MinifyX/UwUMail-Client/releases/download";
/// The APK is about 22 MB; a download that grows past this is stopped instead of filling the memory.
const MAX_APK: usize = 200 * 1024 * 1024;
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// A phone often starts without network; one quick second try instead of waiting hours.
const RETRY_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

/// A downloaded update waiting to be installed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub file: PathBuf,
    /// The feed's checksum, to see later that Android didn't clear the cache or damage the file.
    #[serde(skip)]
    sha256: String,
}

impl ReadyUpdate {
    fn intact(&self) -> bool {
        std::fs::read(&self.file).is_ok_and(|bytes| has_digest(&bytes, &self.sha256))
    }
}

/// `android-stable.json` / `android-beta.json` on the `updates` branch.
#[derive(Deserialize)]
struct Feed {
    version: String,
    url: String,
    sha256: String,
    #[serde(default)]
    notes: Option<serde_json::Value>,
}

struct State {
    http: reqwest::Client,
    on_ready: Box<dyn Fn(&ReadyUpdate) + Send + Sync>,
}

static STATE: OnceLock<State> = OnceLock::new();
static CHANNEL: Mutex<Channel> = Mutex::new(Channel::Stable);
/// Whether UwUMail looks for updates by itself; `None` until the app said so, so a stored "off" holds from
/// the very start.
static AUTOMATIC: Mutex<Option<bool>> = Mutex::new(None);
static READY: Mutex<Option<ReadyUpdate>> = Mutex::new(None);
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn state() -> Result<&'static State> {
    STATE.get().ok_or_else(|| Error::internal("Updates aren't set up yet."))
}

/// Only this repo's release of the feed's version, so a changed feed can't send UwUMail anywhere else.
fn is_release_download(url: &str, version: &str) -> bool {
    url.strip_prefix(RELEASES)
        .and_then(|rest| rest.strip_prefix(&format!("/v{version}/")))
        .is_some_and(|name| !name.is_empty() && !name.contains(['/', '?', '#', '\\']) && !name.contains(".."))
}

fn has_digest(bytes: &[u8], sha256: &str) -> bool {
    let digest: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    digest.eq_ignore_ascii_case(sha256.trim())
}

/// Whether `version` is newer than `than`; anything that isn't a version never is.
fn is_newer(version: &str, than: &str) -> bool {
    match (semver::Version::parse(version), semver::Version::parse(than)) {
        (Ok(version), Ok(than)) => version > than,
        _ => false,
    }
}

fn updates_dir() -> PathBuf {
    crate::host::cache_dir().join("updates")
}

pub fn set_channel(channel: Channel) {
    *CHANNEL.lock().unwrap() = channel;
    // A beta that is already waiting must not install after the switch to stable.
    let mut ready = READY.lock().unwrap();
    if channel == Channel::Stable && ready.as_ref().is_some_and(|update| update.version.contains('-')) {
        *ready = None;
        let _ = std::fs::remove_dir_all(updates_dir());
    }
}

pub fn set_automatic(enabled: bool) {
    *AUTOMATIC.lock().unwrap() = Some(enabled);
}

/// Waits until the app said whether to look for updates by itself, and says it.
async fn automatic() -> bool {
    loop {
        if let Some(enabled) = *AUTOMATIC.lock().unwrap() {
            return enabled;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

pub fn ready() -> Option<ReadyUpdate> {
    READY.lock().unwrap().clone()
}

/// The waiting update, if its file is still there and whole; otherwise nothing waits any more.
fn waiting() -> Option<ReadyUpdate> {
    let mut ready = READY.lock().unwrap();
    if ready.as_ref().is_some_and(|update| !update.intact()) {
        *ready = None;
    }
    ready.clone()
}

/// Looks for a newer version and downloads it. Returns the waiting update, if any.
pub async fn check() -> Result<Option<ReadyUpdate>> {
    let _one_at_a_time = CHECKING.lock().await;
    let waits = waiting();
    let than = waits.as_ref().map_or(env!("CARGO_PKG_VERSION"), |update| &update.version);
    match download_newer(than).await {
        Ok(None) => Ok(ready()),
        // What already waits stays on offer without network.
        Err(error) if waits.is_some() => {
            crate::native::log(&format!("update check failed: {error}"));
            Ok(ready())
        }
        found => found,
    }
}

/// Downloads the channel's version when it is newer than `than`.
async fn download_newer(than: &str) -> Result<Option<ReadyUpdate>> {
    let state = state()?;
    let channel = *CHANNEL.lock().unwrap();
    let name = match channel {
        Channel::Stable => "android-stable.json",
        Channel::Beta => "android-beta.json",
    };
    let response = state.http.get(format!("{FEED}/{name}")).send().await?;
    // No Android release published yet.
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let feed: Feed = response.error_for_status()?.json().await?;
    if !is_newer(&feed.version, than) {
        return Ok(None);
    }

    if !is_release_download(&feed.url, &feed.version) {
        return Err(Error::connection("The update feed points somewhere other than UwUMail's releases."));
    }
    let too_big = || Error::connection("The update is larger than an UwUMail APK can be.");
    let mut response = state.http.get(&feed.url).timeout(Duration::from_secs(600)).send().await?.error_for_status()?;
    if response.content_length().is_some_and(|length| length > MAX_APK as u64) {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > MAX_APK {
            return Err(too_big());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !has_digest(&bytes, &feed.sha256) {
        return Err(Error::connection("The downloaded update is damaged. UwUMail will try again later."));
    }
    // Held while saving, so a channel switch during the download can't leave this one waiting.
    let mut ready = READY.lock().unwrap();
    if *CHANNEL.lock().unwrap() != channel {
        return Ok(None);
    }
    // Only the newest download is kept.
    *ready = None;
    let dir = updates_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("UwUMail-{}.apk", feed.version));
    std::fs::write(&file, &bytes)?;

    let update = ReadyUpdate {
        version: feed.version,
        notes: feed.notes.map(|notes| notes.to_string()),
        file,
        sha256: feed.sha256,
    };
    *ready = Some(update.clone());
    drop(ready);
    (state.on_ready)(&update);
    Ok(Some(update))
}

/// "Update now": opens Android's installer for the downloaded APK.
pub fn install_now() -> Result<()> {
    if ready().is_none() {
        return Err(Error::not_found("There's no update waiting."));
    }
    let Some(update) = waiting() else {
        crate::host::runtime().spawn(async {
            if let Err(error) = check().await {
                crate::native::log(&format!("update check failed: {error}"));
            }
        });
        return Err(Error::internal("The downloaded update is damaged. UwUMail downloads it again."));
    };
    bridge::call("installApk", &json!({ "path": update.file }))?;
    Ok(())
}

/// Checks in the background for as long as UwUMail runs.
pub fn start(on_ready: impl Fn(&ReadyUpdate) + Send + Sync + 'static) {
    let http = match uwumail_core::tls::http_client().and_then(|builder| {
        builder
            .user_agent(concat!("UwUMail/", env!("CARGO_PKG_VERSION"), " (Android)"))
            .timeout(Duration::from_secs(60))
            // The feed and the APK only come over HTTPS, redirects included.
            .https_only(true)
            .build()
            .map_err(|e| Error::internal(format!("HTTP client setup failed: {e}")))
    }) {
        Ok(http) => http,
        Err(error) => {
            crate::native::log(&format!("updates are off: {error}"));
            return;
        }
    };
    if STATE.set(State { http, on_ready: Box::new(on_ready) }).is_err() {
        return;
    }
    crate::host::runtime().spawn(async {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        let mut retried = false;
        loop {
            if !automatic().await {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            }
            // In logcat too: the emulator test reads it to know HTTPS works.
            let wait = match check().await {
                Ok(Some(update)) => {
                    crate::native::log(&format!("update check: {} is ready", update.version));
                    CHECK_EVERY
                }
                Ok(None) => {
                    crate::native::log("update check: nothing new");
                    CHECK_EVERY
                }
                Err(error) => {
                    crate::native::log(&format!("update check failed: {error}"));
                    if retried { CHECK_EVERY } else { RETRY_AFTER }
                }
            };
            retried = wait == RETRY_AFTER;
            tokio::time::sleep(wait).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_version_replaces_the_waiting_one_and_a_damaged_file_does_not_wait() {
        assert!(is_newer("0.3.0", "0.3.0-beta.2"));
        assert!(!is_newer("0.3.0-beta.2", "0.3.0-beta.2"));
        assert!(!is_newer("nonsense", "0.1.0"));

        let file = std::env::temp_dir().join(format!("uwumail-apk-{}", std::process::id()));
        std::fs::write(&file, b"apk").unwrap();
        let sha256 = Sha256::digest(b"apk").iter().map(|byte| format!("{byte:02X}")).collect();
        let update = ReadyUpdate { version: "0.3.0".into(), notes: None, file: file.clone(), sha256 };
        assert!(update.intact());
        std::fs::write(&file, b"ap").unwrap();
        assert!(!update.intact());
        std::fs::remove_file(&file).unwrap();
        assert!(!update.intact());
    }

    #[test]
    fn only_this_repos_release_of_that_version() {
        let ok = "https://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0/UwUMail-android.apk";
        assert!(is_release_download(ok, "0.12.0"));
        assert!(!is_release_download(ok, "0.12.1"));
        for bad in [
            "https://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0/",
            "https://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0/../v0.1.0/a.apk",
            "https://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0/a/b.apk",
            "https://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0/a.apk?x=1",
            "https://github.com/MinifyX/UwUMail-Client-fork/releases/download/v0.12.0/a.apk",
            "https://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0.evil.example/a.apk",
            "https://download.example.com/v0.12.0/UwUMail-android.apk",
            "http://github.com/MinifyX/UwUMail-Client/releases/download/v0.12.0/a.apk",
        ] {
            assert!(!is_release_download(bad, "0.12.0"), "{bad}");
        }
    }
}
