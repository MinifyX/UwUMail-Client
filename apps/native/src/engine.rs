//! The online part of `uwumail-core`: an [`Engine`] on its own Tokio runtime, which syncs the
//! mailboxes and carries the page's actions to their servers.
//!
//! `UWUMAIL_NATIVE_DATA=<the app's data folder>` turns it on. The engine then works on a copy of
//! that folder's `uwumail.db` (with its `-wal`), never on the original, signs in with the secrets
//! the app keeps in the system's keychain and syncs every mailbox (`Engine::start`). The page reads
//! the same copy ([`Online::database`]).
//!
//! For tests against a server, `UWUMAIL_NATIVE_JMAP=<session URL>` with `UWUMAIL_NATIVE_USER` and
//! `UWUMAIL_NATIVE_PASSWORD` adds that JMAP mailbox when the copy doesn't have it yet; its password
//! is then kept in memory only, not in the keychain.

use std::error::Error;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use uwumail_core::model::{AccountColor, AuthKind, NewAccount, Protocol, Security, ServerSettings};
use uwumail_core::secrets::{KeyringSecrets, MemorySecrets, SecretStore};
use uwumail_core::{Engine, EngineOptions};

pub struct Online {
    pub engine: Engine,
    runtime: tokio::runtime::Runtime,
    dir: Folder,
}

/// Where the engine keeps its data: a copy (`UWUMAIL_NATIVE_DATA`) or the app's own folder (iOS).
enum Folder {
    Copy(tempfile::TempDir),
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    Own(PathBuf),
}

impl Folder {
    fn path(&self) -> &Path {
        match self {
            Folder::Copy(dir) => dir.path(),
            Folder::Own(dir) => dir,
        }
    }
}

/// A JMAP mailbox to add, from `UWUMAIL_NATIVE_JMAP`, `_USER` and `_PASSWORD`.
struct TestAccount {
    url: String,
    user: String,
    password: String,
}

impl TestAccount {
    fn from_env() -> Option<Self> {
        let var = |name| std::env::var(name).ok().filter(|v: &String| !v.is_empty());
        Some(Self {
            url: var("UWUMAIL_NATIVE_JMAP")?,
            user: var("UWUMAIL_NATIVE_USER")?,
            password: var("UWUMAIL_NATIVE_PASSWORD")?,
        })
    }
}

impl Online {
    /// The engine over a copy of `UWUMAIL_NATIVE_DATA`, or `None` when it isn't set. On iOS
    /// without it: the engine over the app's own folder (the Tauri app's, which this app replaces),
    /// once that has a mailbox; until then the demo store.
    pub fn from_env() -> Result<Option<Arc<Self>>, Box<dyn Error>> {
        if let Some(source) = std::env::var_os("UWUMAIL_NATIVE_DATA") {
            let dir = tempfile::tempdir()?;
            for name in ["uwumail.db", "uwumail.db-wal"] {
                let from = Path::new(&source).join(name);
                if from.exists() {
                    std::fs::copy(&from, dir.path().join(name))?;
                }
            }
            return Self::open(Folder::Copy(dir), TestAccount::from_env()).map(|online| Some(Arc::new(online)));
        }
        #[cfg(target_os = "ios")]
        if let Some(dir) = crate::ios::data_dir().filter(|dir| has_mailbox(dir)) {
            return Self::open(Folder::Own(dir), None).map(|online| Some(Arc::new(online)));
        }
        Ok(None)
    }

    fn open(dir: Folder, account: Option<TestAccount>) -> Result<Self, Box<dyn Error>> {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let secrets: Arc<dyn SecretStore> =
            if account.is_some() { Arc::new(MemorySecrets::default()) } else { Arc::new(KeyringSecrets) };
        let engine = {
            let _inside = runtime.enter();
            Engine::new(EngineOptions {
                data_dir: dir.path().to_path_buf(),
                secrets,
                // A sign-in that needs the browser isn't started from here.
                open_url: Arc::new(|_| {}),
                recognizer: None,
            })?
        };
        if let Some(account) = account {
            runtime.block_on(add_test_account(&engine, account))?;
        }
        // The page is German: base labels made from now on are named in German, as the Tauri
        // app asks with its language.
        if let Err(err) = runtime.block_on(engine.assist_labels("device", Some("de"))) {
            crate::body::log(&format!("labels: {err}"));
        }
        // Signing in with Microsoft comes back through `app.uwumail://oauth` (CFBundleURLTypes,
        // scripts/ios-app.sh): iOS pauses the app while Safari is in front, so no loopback
        // listener would answer.
        #[cfg(target_os = "ios")]
        engine.use_oauth_app_link(uwumail_core::oauth::APP_LINK);
        {
            let _inside = runtime.enter();
            engine.start()?;
        }
        Ok(Self { engine, runtime, dir })
    }

    /// The database the engine syncs into, for the page to read.
    pub fn database(&self) -> PathBuf {
        self.dir.path().join("uwumail.db")
    }

    /// Starts `work` on the engine's runtime; the handle can be awaited from Slint's event loop
    /// (`slint::spawn_local`), so what follows may use the page's state.
    pub fn spawn<T, F>(&self, work: F) -> tokio::task::JoinHandle<T>
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        self.runtime.spawn(work)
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

/// Whether the app's folder holds a store with at least one mailbox.
#[cfg(target_os = "ios")]
fn has_mailbox(dir: &Path) -> bool {
    let file = dir.join("uwumail.db");
    file.exists()
        && uwumail_core::store::Store::open(&file).is_ok_and(|store| store.accounts().is_ok_and(|a| !a.is_empty()))
}

/// Adds the test mailbox. A copy that has it already is refused: its password was only in memory.
async fn add_test_account(engine: &Engine, account: TestAccount) -> Result<(), Box<dyn Error>> {
    if engine.list_accounts()?.iter().any(|a| a.email.eq_ignore_ascii_case(&account.user)) {
        return Err("UWUMAIL_NATIVE_DATA has this mailbox already; start with an empty folder".into());
    }
    let no_server = ServerSettings { host: String::new(), port: 0, security: Security::Tls };
    engine
        .add_account(NewAccount {
            display_name: account.user.split('@').next().unwrap_or_default().to_string(),
            email: account.user.clone(),
            auth: AuthKind::Password,
            password: Some(account.password),
            imap: no_server.clone(),
            smtp: no_server,
            username: account.user,
            color: AccountColor::Pink,
            protocol: Protocol::Jmap,
            jmap_url: Some(account.url),
            sign_in_as: None,
            account_name: None,
            app_password_name: None,
        })
        .await?;
    Ok(())
}

/// The device's IANA time zone (`Europe/Berlin`), for timed events; UTC when unknown.
pub fn local_zone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}
