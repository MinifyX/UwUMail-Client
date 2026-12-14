//! Updates for the native app on Linux, the way the Tauri app updates its .deb and .rpm
//! (`apps/desktop/src-tauri/src/updates.rs`): shortly after the start and every six hours it reads
//! the release feed (the `updates` branch), downloads this system's package, checks it against the
//! release key and offers it in the tray menu; installing asks for the administrator password
//! (`pkexec dpkg -i` / `pkexec rpm -U`) and restarts UwUMail.
//!
//! Only a UwUMail that dpkg or rpm installed under `linux::APP_ID` updates itself: the Arch package
//! has pacman, a build of one's own nothing to update.
//!
//! What the release has to publish: in the feed, `platforms["native-linux-<arch>-deb"|"-rpm"]` with
//! `url` and `signature` (base64 minisign, prehashed, made with the updater key of
//! `apps/desktop/src-tauri/tauri.conf.json`), whose trusted comment names the file as
//! `file:UwUMail-native-<version>-linux-<arch>.deb|.rpm`, so an altered feed can't pass off an
//! older package as a newer one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::linux::APP_ID;

const FEED: &str = "https://raw.githubusercontent.com/MinifyX/UwUMail-Client/updates";
/// The updater key of tauri.conf.json (base64 of the minisign public key file).
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJBOUExM0JDNkIxNjZCNzQKUldSMGF4WnJ2Qk9hS3BnUnYxV3RmbyszTC9QSTI0MkZaTm5TbmNMSktRZFhjT0lWTXcvK2JXZDMK";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// A package is some tens of MB; anything far bigger is not one.
const MAX_DOWNLOAD: usize = 300 * 1024 * 1024;
const ARCH: &str = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Deb,
    Rpm,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Kind::Deb => "deb",
            Kind::Rpm => "rpm",
        }
    }
}

/// A downloaded, checked package waiting to be installed.
#[derive(Debug, Clone)]
pub struct Ready {
    pub version: String,
    file: PathBuf,
    kind: Kind,
}

/// Checks in the background for as long as UwUMail runs and hands a ready update to `found`
/// (on the checking thread). Does nothing when no package manager installed this UwUMail.
pub fn watch(found: impl Fn(Ready) + Send + 'static) {
    let Some(kind) = installed_by() else { return };
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        std::thread::sleep(FIRST_CHECK_AFTER);
        let mut offered = None::<String>;
        loop {
            match runtime.block_on(check(kind)) {
                Ok(Some(ready)) if offered.as_ref() != Some(&ready.version) => {
                    offered = Some(ready.version.clone());
                    found(ready);
                }
                Ok(_) => {}
                Err(err) => crate::body::log(&format!("update check: {err}")),
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// How this UwUMail came onto the computer: by dpkg or rpm, under its own package name.
fn installed_by() -> Option<Kind> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    if std::fs::read_to_string(format!("/var/lib/dpkg/info/{APP_ID}.list"))
        .is_ok_and(|files| files.lines().any(|line| Path::new(line) == exe))
    {
        return Some(Kind::Deb);
    }
    let rpm = system_program("rpm")?;
    std::process::Command::new(rpm)
        .args(["-qf", "--queryformat", "%{NAME}"])
        .arg(&exe)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout == APP_ID.as_bytes())
        .then_some(Kind::Rpm)
}

/// A beta build follows the beta feed, a final one the stable feed.
fn feed_url() -> String {
    let channel = if env!("CARGO_PKG_VERSION").contains('-') { "beta" } else { "stable" };
    format!("{FEED}/{channel}.json")
}

async fn check(kind: Kind) -> Result<Option<Ready>, String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(300)).build().map_err(|e| e.to_string())?;
    let feed: serde_json::Value =
        client.get(feed_url()).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    let Some(version) = feed["version"].as_str().filter(|v| is_newer(v)) else { return Ok(None) };
    let platform = &feed["platforms"][format!("native-linux-{ARCH}-{}", kind.extension())];
    let (Some(url), Some(signature)) = (platform["url"].as_str(), platform["signature"].as_str()) else {
        return Ok(None);
    };
    if !url.starts_with("https://") {
        return Err(format!("not a https download: {url}"));
    }
    let mut response = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > MAX_DOWNLOAD {
            return Err("the download is too big".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !verify(PUBKEY, &bytes, signature, &file_name(version, kind)) {
        return Err(format!("the package of {version} isn't signed with UwUMail's key"));
    }
    let file = updates_dir().ok_or("no folder for updates")?.join(file_name(version, kind));
    write_private(&file, &bytes).map_err(|e| e.to_string())?;
    Ok(Some(Ready { version: version.to_string(), file, kind }))
}

fn is_newer(version: &str) -> bool {
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate's version is semver");
    semver::Version::parse(version).is_ok_and(|v| v > current)
}

/// The name the signature's trusted comment must carry for `version`'s package.
fn file_name(version: &str, kind: Kind) -> String {
    format!("UwUMail-native-{version}-linux-{ARCH}.{}", kind.extension())
}

/// Checks `bytes` against the base64 key and signature, and that the signature names `name`.
fn verify(pubkey: &str, bytes: &[u8], signature: &str, name: &str) -> bool {
    use base64::Engine as _;
    let decode = |text: &str| {
        base64::engine::general_purpose::STANDARD.decode(text.trim()).ok().and_then(|raw| String::from_utf8(raw).ok())
    };
    let (Some(Ok(key)), Some(Ok(signature))) = (
        decode(pubkey).map(|k| minisign_verify::PublicKey::decode(&k)),
        decode(signature).map(|s| minisign_verify::Signature::decode(&s)),
    ) else {
        return false;
    };
    key.verify(bytes, &signature, false).is_ok()
        && signature.trusted_comment().split('\t').any(|part| part.strip_prefix("file:") == Some(name))
}

/// `$XDG_CACHE_HOME/uwumail-native/updates` (or `~/.cache/…`), only for this user.
fn updates_dir() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))?;
    let dir = cache.join(APP_ID).join("updates");
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).ok()?;
    Some(dir)
}

fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(file);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(file)?.write_all(bytes)
}

/// Installs the package as an administrator. Blocks until the password window is answered.
pub fn install(ready: &Ready) -> Result<(), String> {
    // `--oldpackage`: rpm orders a beta after its final version; that the update is newer was
    // checked already.
    let (program, args): (&str, &[&str]) =
        if ready.kind == Kind::Deb { ("dpkg", &["-i"]) } else { ("rpm", &["-U", "--oldpackage"]) };
    let pkexec = system_program("pkexec").ok_or("pkexec isn't installed")?;
    let installer = system_program(program).ok_or_else(|| format!("{program} isn't installed"))?;
    let status = std::process::Command::new(pkexec)
        .arg(installer)
        .args(args)
        .arg(&ready.file)
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("pkexec: {e}"))?;
    if !status.success() {
        return Err(format!("not installed; by hand: sudo {program} {} '{}'", args.join(" "), ready.file.display()));
    }
    let _ = std::fs::remove_file(&ready.file);
    Ok(())
}

/// A system program in the folders only root can write to, not whatever `PATH` finds first.
fn system_program(name: &str) -> Option<PathBuf> {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].iter().map(|dir| Path::new(dir).join(name)).find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// minisign's own test vector (minisign-verify's README): key, signature and the signed text.
    const KEY: &str = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n";
    const SIGNATURE: &str = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1633700835\tfile:test\tprehashed\nwLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==\n";

    fn b64(text: &str) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    #[test]
    fn takes_only_a_valid_signature_for_the_named_file() {
        let (key, signature) = (b64(KEY), b64(SIGNATURE));
        assert!(verify(&key, b"test", &signature, "test"));
        assert!(!verify(&key, b"test", &signature, "UwUMail-native-9.9.9-linux-x86_64.deb"), "other file name");
        assert!(!verify(&key, b"tampered", &signature, "test"), "other bytes");
        assert!(!verify(&b64("no key"), b"test", &signature, "test"));
    }

    #[test]
    fn only_a_higher_version_is_an_update() {
        assert!(is_newer("999.0.0"));
        assert!(!is_newer(env!("CARGO_PKG_VERSION")));
        assert!(!is_newer("0.0.1"));
        assert!(!is_newer("not a version"));
    }
}
