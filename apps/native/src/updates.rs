//! Updates for the native app on macOS (Windows has its own in `winshell/updates.rs`; the two
//! should become one), the same way the Tauri app gets them
//! (`apps/desktop/src-tauri/src/updates.rs`): the same signed feed on the `updates` branch, the
//! same release key and the same setups. UwUMail looks shortly after starting and every six hours,
//! downloads the setup for this system quietly, checks its signature and keeps it in the updates
//! folder. It is installed the next time UwUMail starts, or right away from the menu ("Neu starten
//! und aktualisieren"): the setup takes over in `--update` mode, waits for this UwUMail to quit,
//! replaces it and starts it again.
//!
//! Only a UwUMail that the setup installed updates itself (on macOS `~/Applications/UwUMail.app`),
//! never a build started from somewhere else. The .deb and .rpm on Linux update through their
//! package manager; the Mac App Store build has no updater at all (feature `self-update` off).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The `updates` branch of the public repo, written by the release workflow.
const FEED: &str = "https://raw.githubusercontent.com/MinifyX/UwUMail-Client/updates";
/// UwUMail's release key (minisign), as in `apps/desktop/src-tauri/tauri.conf.json`.
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJBOUExM0JDNkIxNjZCNzQKUldSMGF4WnJ2Qk9hS3BnUnYxV3RmbyszTC9QSTI0MkZaTm5TbmNMSktRZFhjT0lWTXcvK2JXZDMK";
/// The folder of the Tauri app's data, which the native app takes over.
const IDENTIFIER: &str = "app.uwumail.desktop";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const PENDING: &str = "pending.json";
/// The setups are 30 to 80 MB; anything far bigger isn't one of them.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

/// The updater's name for this processor, as in the setups' signed names.
const ARCH: &str = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Beta,
}

/// A beta build stays on Beta, everything else on Stable.
impl Default for Channel {
    fn default() -> Self {
        if env!("CARGO_PKG_VERSION").contains('-') { Channel::Beta } else { Channel::Stable }
    }
}

/// A downloaded update waiting to be installed; `pending.json` in the updates folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    /// Release notes; JSON with `de` and `en` when written for UwUMail.
    pub notes: Option<String>,
    /// The downloaded setup.
    pub file: PathBuf,
    /// The release signature, checked again right before the setup runs.
    #[serde(default)]
    pub signature: String,
}

/// The feed as the release workflow writes it (Tauri's updater format).
#[derive(Debug, Deserialize)]
struct Feed {
    version: String,
    notes: Option<String>,
    platforms: std::collections::HashMap<String, Platform>,
}

#[derive(Debug, Deserialize)]
struct Platform {
    signature: String,
    url: String,
}

#[derive(Default)]
struct State {
    ready: Mutex<Option<ReadyUpdate>>,
    /// One check at a time.
    checking: Mutex<()>,
}

static STATE: OnceLock<State> = OnceLock::new();

fn state() -> &'static State {
    STATE.get_or_init(State::default)
}

/// The app's local data folder: `~/Library/Application Support/app.uwumail.desktop` on macOS, as
/// Tauri's `app_local_data_dir`, so an update the Tauri app left waiting is found too.
fn local_data_dir() -> Option<PathBuf> {
    let absolute = |dir: PathBuf| dir.is_absolute().then_some(dir);
    let home = || std::env::var_os("HOME").map(PathBuf::from).and_then(absolute);
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).and_then(absolute)?
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .and_then(absolute)
            .or_else(|| home().map(|home| home.join(".local/share")))?
    };
    Some(base.join(IDENTIFIER))
}

fn updates_dir() -> Option<PathBuf> {
    local_data_dir().map(|dir| dir.join("updates"))
}

fn is_newer(version: &str) -> bool {
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate's version is semver");
    semver::Version::parse(version).is_ok_and(|v| v > current)
}

fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// Whether the setup installed this UwUMail, which then updates itself.
fn installed_by_setup() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    if cfg!(windows) {
        return true;
    }
    let Some(exe) = std::env::current_exe().ok().and_then(|exe| real(&exe)) else { return false };
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute()) else {
        return false;
    };
    let installed = if cfg!(target_os = "macos") {
        home.join("Applications/UwUMail.app")
    } else {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        data.join("uwumail/app")
    };
    real(&installed).is_some_and(|installed| exe.starts_with(installed))
}

/// The feed's key for this system.
fn platform_key() -> String {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    format!("{os}-{ARCH}")
}

fn setup_file(dir: &Path, version: &str) -> PathBuf {
    if cfg!(windows) {
        dir.join(format!("UwUMail-Setup-{version}.exe"))
    } else if cfg!(target_os = "linux") {
        dir.join(format!("UwUMail-Setup-{version}.AppImage"))
    } else {
        dir.join(format!("UwUMail-Setup-{version}"))
    }
}

/// The name the setup of `version` for this system carries in its signature (see the Tauri app's
/// `release_file_name`; every released UwUMail expects these, so they never change).
fn release_file_name(version: &str) -> String {
    if cfg!(all(windows, target_arch = "aarch64")) {
        format!("UwUMail-Setup-{version}-arm64.exe")
    } else if cfg!(windows) {
        format!("UwUMail-Setup-{version}.exe")
    } else if cfg!(target_os = "linux") {
        format!("UwUMail-Setup-{version}-x86_64.AppImage")
    } else if cfg!(target_arch = "aarch64") {
        format!("UwUMail-Update-{version}-macos-apple-silicon")
    } else {
        format!("UwUMail-Update-{version}-macos-intel")
    }
}

/// Whether a signature's trusted comment (`timestamp:…<tab>file:<name>`) names the setup of
/// `version` for this system. The feed's version isn't signed, the comment is: without this, an
/// altered feed could hand out an older setup, validly signed, as a newer one.
fn signed_for_version(trusted_comment: &str, version: &str) -> bool {
    let expected = release_file_name(version);
    trusted_comment.split('\t').any(|part| part.strip_prefix("file:") == Some(expected.as_str()))
}

/// Checks a setup against the release key, and that the signature was made for this version.
fn verify(bytes: &[u8], signature: &str, version: &str) -> bool {
    verify_with(PUBKEY, bytes, signature, version)
}

fn verify_with(pubkey: &str, bytes: &[u8], signature: &str, version: &str) -> bool {
    use base64::Engine as _;
    let decode = |text: &str| {
        base64::engine::general_purpose::STANDARD.decode(text.trim()).ok().and_then(|raw| String::from_utf8(raw).ok())
    };
    let (Some(Ok(key)), Some(Ok(signature))) = (
        decode(pubkey).map(|key| minisign_verify::PublicKey::decode(&key)),
        decode(signature).map(|s| minisign_verify::Signature::decode(&s)),
    ) else {
        return false;
    };
    key.verify(bytes, &signature, false).is_ok() && signed_for_version(signature.trusted_comment(), version)
}

/// A waiting update, if it lies where UwUMail put it and still carries a valid signature.
/// `pending.json` is in a folder any program of the user can write to: nothing in it is trusted.
fn read_pending() -> Option<ReadyUpdate> {
    let dir = updates_dir()?;
    let update = serde_json::from_slice::<ReadyUpdate>(&std::fs::read(dir.join(PENDING)).ok()?).ok()?;
    semver::Version::parse(&update.version).ok()?;
    let expected = setup_file(&dir, &update.version);
    if update.file != expected {
        return None;
    }
    let bytes = std::fs::read(&expected).ok()?;
    verify(&bytes, &update.signature, &update.version).then_some(update)
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Writes the setup, runnable by this user only.
fn write_setup(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let _ = std::fs::remove_file(file);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    let mut out = options.open(file)?;
    std::io::Write::write_all(&mut out, bytes)?;
    out.sync_all()
}

/// Starts the setup to replace this UwUMail, which must quit right after.
fn hand_over(update: &ReadyUpdate, relaunch: bool) -> Result<(), String> {
    // One attempt per download: a setup that refuses must not be started on every start.
    if let Some(dir) = update.file.parent() {
        let _ = std::fs::remove_file(dir.join(PENDING));
    }
    let pid = std::process::id().to_string();
    let mut command = std::process::Command::new(&update.file);
    command.args(["--update", "--wait-pid", pid.as_str()]);
    if relaunch {
        command.arg("--relaunch");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group, so the setup outlives this UwUMail.
        command.process_group(0).stdin(std::process::Stdio::null());
        if let Some(dir) = update.file.parent() {
            command.current_dir(dir);
        }
    }
    command.spawn().map(drop).map_err(|e| format!("Das Update ließ sich nicht starten: {e}"))
}

/// First thing on start: hands over to a waiting update, or cleans up after one. `true` when
/// UwUMail must quit right away because the setup takes over.
pub fn apply_pending_on_start() -> bool {
    if !installed_by_setup() {
        return false;
    }
    match read_pending() {
        Some(update) if is_newer(&update.version) => hand_over(&update, true).is_ok(),
        _ => {
            if let Some(dir) = updates_dir() {
                let _ = std::fs::remove_dir_all(dir);
            }
            false
        }
    }
}

/// The update waiting to be installed, if any.
pub fn ready() -> Option<ReadyUpdate> {
    state().ready.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Whether this UwUMail can update itself at all.
pub fn available() -> bool {
    installed_by_setup()
}

/// Looks for a newer version and downloads it. Blocking: call it off the event loop.
pub fn check(channel: Channel) -> Result<Option<ReadyUpdate>, String> {
    let state = state();
    let _one_at_a_time = state.checking.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(update) = ready() {
        return Ok(Some(update));
    }
    if !installed_by_setup() {
        return Ok(None);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Keine Laufzeit für das Update: {e}"))?;
    let Some((feed, bytes, platform)) = runtime.block_on(download(channel))? else { return Ok(None) };
    if !verify(&bytes, &platform.signature, &feed.version) {
        return Err(format!("Das Update auf {} ist nicht für diese Version signiert.", feed.version));
    }
    let dir = updates_dir().ok_or("Kein Ordner für Updates")?;
    let saved = |e: std::io::Error| format!("Das Update ließ sich nicht speichern: {e}");
    create_private_dir(&dir).map_err(saved)?;
    let file = setup_file(&dir, &feed.version);
    write_setup(&file, &bytes).map_err(saved)?;
    let update = ReadyUpdate { version: feed.version, notes: feed.notes, file, signature: platform.signature };
    let json = serde_json::to_vec(&update).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(PENDING), json).map_err(saved)?;
    *state.ready.lock().unwrap_or_else(PoisonError::into_inner) = Some(update.clone());
    Ok(Some(update))
}

/// The feed and, when it names a newer version for this system, that version's setup.
async fn download(channel: Channel) -> Result<Option<(Feed, Vec<u8>, Platform)>, String> {
    let url = match channel {
        Channel::Stable => format!("{FEED}/stable.json"),
        Channel::Beta => format!("{FEED}/beta.json"),
    };
    let failed = |e: reqwest::Error| format!("Die Suche nach Updates schlug fehl: {e}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("UwUMail/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(failed)?;
    let mut feed: Feed = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(failed)?
        .json()
        .await
        .map_err(failed)?;
    feed.version = feed.version.trim_start_matches('v').to_string();
    if !is_newer(&feed.version) {
        return Ok(None);
    }
    let Some(platform) = feed.platforms.remove(&platform_key()) else { return Ok(None) };
    if !platform.url.starts_with("https://") {
        return Err("Das Update liegt nicht unter einer sicheren Adresse.".into());
    }
    let response = client.get(&platform.url).send().await.and_then(|r| r.error_for_status()).map_err(failed)?;
    if response.content_length().is_some_and(|length| length > MAX_DOWNLOAD) {
        return Err("Das Update ist zu groß.".into());
    }
    let bytes = response.bytes().await.map_err(failed)?;
    if bytes.len() as u64 > MAX_DOWNLOAD {
        return Err("Das Update ist zu groß.".into());
    }
    Ok(Some((feed, bytes.to_vec(), platform)))
}

/// "Neu starten und aktualisieren": hands over to the setup. The caller quits right after.
pub fn install_now() -> Result<(), String> {
    ready().ok_or("Es wartet kein Update.")?;
    // Read back from disk, so the signature is checked on the file that runs.
    let update = read_pending().ok_or("Das heruntergeladene Update ist beschädigt.")?;
    hand_over(&update, true)
}

/// Looks for updates in the background for as long as UwUMail runs; `found` hears of each new one
/// (on the updater's thread).
pub fn start(found: impl Fn(ReadyUpdate) + Send + 'static) {
    if let Some(update) = installed_by_setup().then(read_pending).flatten().filter(|u| is_newer(&u.version)) {
        *state().ready.lock().unwrap_or_else(PoisonError::into_inner) = Some(update.clone());
        found(update);
    }
    if !installed_by_setup() {
        return;
    }
    let spawned = std::thread::Builder::new().name("updates".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK_AFTER);
        let mut told = ready().map(|update| update.version);
        loop {
            match check(Channel::default()) {
                Ok(Some(update)) if told.as_deref() != Some(update.version.as_str()) => {
                    told = Some(update.version.clone());
                    found(update);
                }
                Ok(_) => {}
                Err(err) => crate::body::log(&format!("updates: {err}")),
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
    if let Err(err) = spawned {
        crate::body::log(&format!("no update thread: {err}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_must_name_the_version_they_were_made_for() {
        let comment = |version: &str| format!("timestamp:1789548634\tfile:{}", release_file_name(version));
        assert!(signed_for_version(&comment("0.3.0-beta.1"), "0.3.0-beta.1"));
        assert!(!signed_for_version(&comment("0.2.0"), "0.3.0"), "an older update under a newer number");
        assert!(!signed_for_version(&comment("0.3.0-beta.1"), "0.3.0"));
        assert!(!signed_for_version("timestamp:1789548634", "0.3.0"));
        assert!(!signed_for_version(&format!("timestamp:1\tfile:x{}", release_file_name("0.3.0")), "0.3.0"));
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert!(signed_for_version("timestamp:1\tfile:UwUMail-Update-0.4.0-macos-apple-silicon", "0.4.0"));
            assert!(!signed_for_version("timestamp:1\tfile:UwUMail-Update-0.4.0-macos-intel", "0.4.0"));
        }
    }

    #[test]
    fn garbage_never_verifies() {
        assert!(!verify(b"setup", "", "9.9.9"));
        assert!(!verify(b"setup", "bm90IGEgc2lnbmF0dXJl", "9.9.9"));
        assert!(!verify_with("bm90IGEga2V5", b"setup", "bm90IGEgc2lnbmF0dXJl", "9.9.9"));
    }

    #[test]
    fn reads_the_feed_of_the_release_workflow() {
        let feed: Feed = serde_json::from_str(
            r#"{"version":"0.13.0-beta.9","notes":"{}","pub_date":"2026-12-01T00:00:00Z","platforms":{
                "darwin-aarch64":{"signature":"c2ln","url":"https://github.com/MinifyX/UwUMail-Client/releases/download/v0.13.0-beta.9/UwUMail-update-macos-universal"},
                "linux-x86_64-deb":{"signature":"c2ln","url":"https://example.com/x.deb"}}}"#,
        )
        .unwrap();
        assert_eq!(feed.version, "0.13.0-beta.9");
        assert!(feed.platforms.contains_key("darwin-aarch64"));
        assert!(platform_key().ends_with(ARCH));
        assert!(!is_newer("0.0.1"));
        assert!(is_newer("999.0.0"));
        assert!(!is_newer("not a version"));
    }

    #[test]
    fn the_setup_file_carries_the_version() {
        let file = setup_file(Path::new("/updates"), "1.2.3");
        assert!(file.to_string_lossy().contains("UwUMail-Setup-1.2.3"));
    }
}
