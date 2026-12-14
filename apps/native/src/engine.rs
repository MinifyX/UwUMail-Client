//! The online part of `uwumail-core`: an [`Engine`] on its own Tokio runtime, for what the store
//! alone can't do (calendars, invitations, later sending and syncing).
//!
//! `UWUMAIL_NATIVE_DATA=<the app's data folder>` turns it on. The engine then works on a copy of
//! that folder's `uwumail.db` (with its `-wal`), never on the original, and signs in with the
//! secrets the app keeps in the system's keychain. Mail is not synced (`Engine::start` isn't
//! called): only what the page asks for goes to the servers.

use std::error::Error;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use uwumail_core::secrets::KeyringSecrets;
use uwumail_core::{Engine, EngineOptions};

pub struct Online {
    pub engine: Engine,
    runtime: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
}

impl Online {
    /// The engine over a copy of `UWUMAIL_NATIVE_DATA`, or `None` when it isn't set.
    pub fn from_env() -> Result<Option<Arc<Self>>, Box<dyn Error>> {
        let Some(source) = std::env::var_os("UWUMAIL_NATIVE_DATA") else { return Ok(None) };
        Self::open(Path::new(&source)).map(|online| Some(Arc::new(online)))
    }

    pub fn open(source: &Path) -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        for name in ["uwumail.db", "uwumail.db-wal"] {
            let from = source.join(name);
            if from.exists() {
                std::fs::copy(&from, dir.path().join(name))?;
            }
        }
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let engine = {
            let _inside = runtime.enter();
            Engine::new(EngineOptions {
                data_dir: dir.path().to_path_buf(),
                secrets: Arc::new(KeyringSecrets),
                // A sign-in (Microsoft, Google, UwUMail) opens its page in the browser.
                open_url: Arc::new(open_in_browser),
                recognizer: None,
            })?
        };
        Ok(Self { engine, runtime, _dir: dir })
    }

    /// Runs `work` on the engine's runtime and hands its result to `done` on Slint's event loop.
    pub fn run<T, F>(&self, work: F, done: impl FnOnce(T) + Send + 'static)
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        self.runtime.spawn(async move {
            let value = work.await;
            let _ = slint::invoke_from_event_loop(move || done(value));
        });
    }
}

/// The device's IANA time zone (`Europe/Berlin`), for timed events; UTC when unknown.
pub fn local_zone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

/// Opens a web page in the system's browser; only `https://`, never a file or a program.
pub fn open_in_browser(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    #[cfg(target_os = "windows")]
    let command = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let command = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android", target_os = "ios"))))]
    let command = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let command: std::io::Result<()> = Ok(());
    if let Err(problem) = command {
        crate::body::log(&format!("no browser for the sign-in: {problem}"));
    }
}
