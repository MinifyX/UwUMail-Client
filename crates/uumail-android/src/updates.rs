//! Updates on Android, like on Windows: look for a new version on the `updates`
//! branch of the public repo, download the APK quietly and let the UI offer it.
//! Android itself refuses an APK that isn't signed with UUMail's key, the
//! checksum from the feed guards against broken downloads.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use uumail_core::{Error, Result};

use crate::bridge;

const FEED: &str = "https://raw.githubusercontent.com/LeisureLinux/UUMail-Client/updates";
/// Where the feed's APK must come from: this repo's release of exactly that version.
const RELEASES: &str = "https://github.com/LeisureLinux/UUMail-Client/releases/download";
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
/// Whether UUMail looks for updates by itself; `None` until the app said so, so a stored "off" holds from
/// the very start.
static AUTOMATIC: Mutex<Option<bool>> = Mutex::new(None);
static READY: Mutex<Option<ReadyUpdate>> = Mutex::new(None);
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn state() -> Result<&'static State> {
    STATE.get().ok_or_else(|| Error::internal("Updates aren't set up yet."))
}

/// Only this repo's release of the feed's version, so a changed feed can't send UUMail anywhere else.
fn is_release_download(url: &str, version: &str) -> bool {
    url.strip_prefix(RELEASES)
        .and_then(|rest| rest.strip_prefix(&format!("/v{version}/")))
        .is_some_and(|name| !name.is_empty() && !name.contains(['/', '?', '#', '\\']) && !name.contains(".."))
}

fn is_newer(version: &str) -> bool {
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("the package version is semver");
    semver::Version::parse(version).is_ok_and(|found| found > current)
}

pub fn set_channel(channel: Channel) {
    *CHANNEL.lock().unwrap() = channel;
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

/// Looks for a newer version and downloads it. Returns the waiting update, if any.
pub async fn check() -> Result<Option<ReadyUpdate>> {
    let _one_at_a_time = CHECKING.lock().await;
    if let Some(update) = ready() {
        return Ok(Some(update));
    }
    let state = state()?;
    let name = match *CHANNEL.lock().unwrap() {
        Channel::Stable => "android-stable.json",
        Channel::Beta => "android-beta.json",
    };
    let response = state.http.get(format!("{FEED}/{name}")).send().await?;
    // No Android release published yet.
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let feed: Feed = response.error_for_status()?.json().await?;
    if !is_newer(&feed.version) {
        return Ok(None);
    }

    if !is_release_download(&feed.url, &feed.version) {
        return Err(Error::connection("The update feed points somewhere other than UUMail's releases."));
    }
    let too_big = || Error::connection("The update is larger than an UUMail APK can be.");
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
    let digest: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    if !digest.eq_ignore_ascii_case(feed.sha256.trim()) {
        return Err(Error::connection("The downloaded update is damaged. UUMail will try again later."));
    }
    let dir = crate::host::cache_dir().join("updates");
    // Only the newest download is kept.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("UUMail-{}.apk", feed.version));
    std::fs::write(&file, &bytes)?;

    let update = ReadyUpdate { version: feed.version, notes: feed.notes.map(|notes| notes.to_string()), file };
    *READY.lock().unwrap() = Some(update.clone());
    (state.on_ready)(&update);
    Ok(Some(update))
}

/// "Update now": opens Android's installer for the downloaded APK.
pub fn install_now() -> Result<()> {
    let update = ready().ok_or_else(|| Error::not_found("There's no update waiting."))?;
    bridge::call("installApk", &json!({ "path": update.file }))?;
    Ok(())
}

/// Checks in the background for as long as UUMail runs.
pub fn start(on_ready: impl Fn(&ReadyUpdate) + Send + Sync + 'static) {
    let http = match uumail_core::tls::http_client().and_then(|builder| {
        builder
            .user_agent(concat!("UUMail/", env!("CARGO_PKG_VERSION"), " (Android)"))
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
    fn only_this_repos_release_of_that_version() {
        let ok = "https://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0/UUMail-android.apk";
        assert!(is_release_download(ok, "0.12.0"));
        assert!(!is_release_download(ok, "0.12.1"));
        for bad in [
            "https://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0/",
            "https://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0/../v0.1.0/a.apk",
            "https://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0/a/b.apk",
            "https://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0/a.apk?x=1",
            "https://github.com/LeisureLinux/UUMail-Client-fork/releases/download/v0.12.0/a.apk",
            "https://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0.evil.example/a.apk",
            "https://download.example.com/v0.12.0/UUMail-android.apk",
            "http://github.com/LeisureLinux/UUMail-Client/releases/download/v0.12.0/a.apk",
        ] {
            assert!(!is_release_download(bad, "0.12.0"), "{bad}");
        }
    }
}
