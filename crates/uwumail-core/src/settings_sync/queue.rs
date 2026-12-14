//! Keeps this device's settings and the server's in step: reads them when sync starts and when
//! the server says they changed, and sends changes made here, batched, once they settle.
//! Changes that can't be sent yet (offline, server away) wait in a queue that survives a restart.
//!
//! Port of apps/desktop/src/lib/settingsSyncQueue.ts. What differs per host (where settings
//! live, how the server is reached, where the queue is kept) comes in through [`SyncLocal`],
//! [`SyncTransport`] and [`SyncStorage`].
//!
//! There are no timers in here: the host asks [`SettingsSyncQueue::next_deadline`] when to come
//! back and then calls [`SettingsSyncQueue::run_due`]. Every call takes the current time in
//! milliseconds since the epoch. Calls take `&mut self`, so one step never interleaves with
//! another, as the TypeScript's promise chain makes sure.

use std::collections::HashSet;
use std::future::Future;

use serde::{Deserialize, Serialize};

use super::{
    MergeInput, SettingsPatch, SettingsValues, apply_patch, diff_values, is_signature_key, merge_with_server,
    same_value, syncable_values,
};
use crate::error::Result;
use crate::jmap::Client;
use crate::jmap_settings;
use crate::model::{UserSettings, UserSettingsSaved};

/// How the server is reached. A failed request (offline, server away) is an `Err`; how a write
/// went otherwise (`stateMismatch`, refused keys) is in [`UserSettingsSaved`].
pub trait SyncTransport {
    fn load(&mut self) -> impl Future<Output = Result<UserSettings>> + Send;
    /// Sets keys (`null` removes). With `if_in_state`, only if nothing else was written since.
    fn save(
        &mut self,
        patch: &SettingsPatch,
        if_in_state: Option<&str>,
    ) -> impl Future<Output = Result<UserSettingsSaved>> + Send;
}

/// A UwUMail server's settings extension, through [`crate::jmap_settings`].
impl SyncTransport for Client {
    fn load(&mut self) -> impl Future<Output = Result<UserSettings>> + Send {
        jmap_settings::load(self)
    }

    fn save(
        &mut self,
        patch: &SettingsPatch,
        if_in_state: Option<&str>,
    ) -> impl Future<Output = Result<UserSettingsSaved>> + Send {
        jmap_settings::save(self, patch, if_in_state)
    }
}

/// This device's side of the settings.
pub trait SyncLocal {
    /// This device's synced settings as keys.
    fn read(&mut self) -> impl Future<Output = Result<SettingsValues>> + Send;
    /// Keys this device keeps to itself for now, e.g. a signature too big for the server.
    fn keep(&self) -> HashSet<String> {
        HashSet::new()
    }
    /// Takes what came from the server; `null` removes. Returns the keys that were stored other
    /// than they came (e.g. signature HTML after cleaning), so that isn't mistaken for a change
    /// here.
    fn apply(&mut self, patch: &SettingsPatch) -> impl Future<Output = Result<Option<SettingsPatch>>> + Send;
}

/// Where the queue keeps [`SyncMeta`] between starts.
pub trait SyncStorage {
    fn load(&mut self) -> Option<SyncMeta>;
    fn save(&mut self, meta: &SyncMeta);
}

/// What the queue remembers between starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMeta {
    /// Which account this belongs to; another one starts over.
    pub account: String,
    /// The server's state after the last read or write.
    pub state: Option<String>,
    /// Changes made here that haven't reached the server.
    pub pending: SettingsPatch,
    /// Keys the server refused. They stay on this device until they change here again.
    pub refused: Vec<String>,
    /// Whether the first merge (union of lists) is done.
    pub synced: bool,
    pub last_sync: Option<i64>,
}

pub fn empty_meta(account: &str) -> SyncMeta {
    SyncMeta {
        account: account.to_string(),
        state: None,
        pending: SettingsPatch::new(),
        refused: Vec::new(),
        synced: false,
        last_sync: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncPhase {
    Syncing,
    Ok,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncProblem {
    Offline,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub phase: SyncPhase,
    pub last_sync: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<SyncProblem>,
    /// The server's own words, for the log and the curious.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// How many changes are still waiting.
    pub pending: usize,
    /// How many keys the server refused (too big, full, not allowed); they stay on this device.
    pub refused: usize,
}

/// What happens to the lists here when the queue last ran for another account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountSwitch {
    /// Keep them and add them to the server (the same person picked another account).
    #[default]
    Union,
    /// Take the server's lists as they are (another person signed in on this device).
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOptions {
    pub account: String,
    /// Whether signature keys are part of this device's settings; if not, they are left alone.
    pub signatures: bool,
    pub on_account_switch: AccountSwitch,
    /// Quiet time after a change before it is sent.
    pub debounce_ms: i64,
    /// First wait before trying again after a failure; it doubles up to five minutes.
    pub retry_ms: i64,
}

impl SyncOptions {
    /// Options with the usual times: 800 ms quiet time, 15 s first retry.
    pub fn new(account: impl Into<String>, signatures: bool) -> Self {
        Self {
            account: account.into(),
            signatures,
            on_account_switch: AccountSwitch::Union,
            debounce_ms: 800,
            retry_ms: 15_000,
        }
    }
}

const MAX_RETRY_MS: i64 = 5 * 60_000;
/// How often a write that lost a race is merged and tried again in one go.
const MAX_ATTEMPTS: u32 = 3;

/// Why a step failed: the request didn't go through (offline), or anything else.
enum Failure {
    Request(String),
    Other(String),
}

type StatusListener = Box<dyn FnMut(&SyncStatus) + Send>;

pub struct SettingsSyncQueue<T, L, S> {
    options: SyncOptions,
    transport: T,
    local: L,
    storage: S,
    on_status: Option<StatusListener>,
    meta: SyncMeta,
    /// This device's values as last seen, to tell what changed here.
    snapshot: Option<SettingsValues>,
    /// When the changes made here are sent.
    flush_at: Option<i64>,
    /// When a failed step is tried again.
    retry_at: Option<i64>,
    retry_delay: i64,
    stopped: bool,
    status: SyncStatus,
}

impl<T: SyncTransport, L: SyncLocal, S: SyncStorage> SettingsSyncQueue<T, L, S> {
    pub fn new(options: SyncOptions, transport: T, local: L, mut storage: S) -> Self {
        let meta = match storage.load() {
            Some(stored) if stored.account == options.account => stored,
            stored => {
                let switched = stored.is_some() && options.on_account_switch == AccountSwitch::Server;
                SyncMeta { synced: switched, ..empty_meta(&options.account) }
            }
        };
        let status = SyncStatus {
            phase: SyncPhase::Syncing,
            last_sync: meta.last_sync,
            problem: None,
            detail: None,
            pending: meta.pending.len(),
            refused: meta.refused.len(),
        };
        Self {
            retry_delay: options.retry_ms,
            options,
            transport,
            local,
            storage,
            on_status: None,
            meta,
            snapshot: None,
            flush_at: None,
            retry_at: None,
            stopped: false,
            status,
        }
    }

    /// Called with every change of the status.
    pub fn on_status(&mut self, listener: impl FnMut(&SyncStatus) + Send + 'static) {
        self.on_status = Some(Box::new(listener));
    }

    /// Reads the server and sends what waits.
    pub async fn start(&mut self, now: i64) {
        // What is here now is the baseline: changes from here on are queued, even before the
        // server answers for the first time.
        if !self.stopped && self.snapshot.is_none() {
            self.snapshot = self.read_local().await.ok();
        }
        self.refresh(now).await;
    }

    pub fn stop(&mut self) {
        self.stopped = true;
        self.flush_at = None;
        self.retry_at = None;
    }

    pub fn current_status(&self) -> &SyncStatus {
        &self.status
    }

    /// When [`Self::run_due`] has something to do: sending changes or trying again.
    pub fn next_deadline(&self) -> Option<i64> {
        match (self.flush_at, self.retry_at) {
            (Some(flush), Some(retry)) => Some(flush.min(retry)),
            (flush, retry) => flush.or(retry),
        }
    }

    /// Runs what is due by `now`, earliest first, each as if at its own time.
    pub async fn run_due(&mut self, now: i64) {
        loop {
            let flush = self.flush_at.filter(|at| *at <= now);
            let retry = self.retry_at.filter(|at| *at <= now);
            match (flush, retry) {
                (Some(flush), retry) if retry.is_none_or(|retry| flush <= retry) => {
                    self.flush_at = None;
                    self.flush(flush).await;
                }
                (_, Some(retry)) => {
                    self.retry_at = None;
                    self.refresh(retry).await;
                }
                _ => return,
            }
        }
    }

    /// Something changed on this device: note it, and send it once things settle.
    pub async fn local_changed(&mut self, now: i64) {
        if self.stopped {
            return;
        }
        if let Ok(true) = self.capture().await {
            self.flush_at = Some(now + self.options.debounce_ms);
        }
    }

    /// The server says the settings changed. Our own write's state needs no second look.
    pub async fn remote_changed(&mut self, state: Option<&str>, now: i64) {
        if state.is_some() && state == self.meta.state.as_deref() && self.meta.pending.is_empty() {
            return;
        }
        self.refresh(now).await;
    }

    /// Reads the server, merges, and sends what is left.
    pub async fn refresh(&mut self, now: i64) {
        if self.stopped {
            return;
        }
        self.set_status(|status| status.phase = SyncPhase::Syncing);
        let result = match self.pull().await {
            Ok(()) => self.push(now).await,
            Err(failure) => Err(failure),
        };
        if let Err(failure) = result {
            self.failed(failure, now);
        }
    }

    /// Sends what waits right now, without the quiet time.
    pub async fn flush(&mut self, now: i64) {
        self.flush_at = None;
        if self.stopped {
            return;
        }
        if let Err(failure) = self.push(now).await {
            self.failed(failure, now);
        }
    }

    fn in_scope(&self, key: &str) -> bool {
        self.options.signatures || !is_signature_key(key)
    }

    /// Only the keys this device syncs.
    fn scoped(&self, values: &SettingsValues) -> SettingsValues {
        syncable_values(values).into_iter().filter(|(key, _)| self.in_scope(key)).collect()
    }

    async fn read_local(&mut self) -> Result<SettingsValues> {
        let values = self.local.read().await?;
        Ok(self.scoped(&values))
    }

    fn keep(&self) -> HashSet<String> {
        let mut keep: HashSet<String> = self.meta.refused.iter().cloned().collect();
        keep.extend(self.local.keep());
        keep
    }

    /// Adds what changed here since the last look to the queue. True when there was something.
    async fn capture(&mut self) -> std::result::Result<bool, Failure> {
        let now = self.read_local().await.map_err(|error| Failure::Other(error.to_string()))?;
        // Nothing to compare with yet: the first merge takes care of what is here.
        let Some(before) = self.snapshot.replace(now.clone()) else { return Ok(false) };
        let changes = diff_values(&before, &now);
        if changes.is_empty() {
            return Ok(false);
        }
        // A refused key that changed here gets another chance.
        self.meta.refused.retain(|key| !changes.contains_key(key));
        self.meta.pending.extend(changes);
        self.save();
        self.set_status(|_| {});
        Ok(true)
    }

    async fn pull(&mut self) -> std::result::Result<(), Failure> {
        let server = self.transport.load().await.map_err(|error| Failure::Request(error.to_string()))?;
        self.capture().await?;
        let local = match &self.snapshot {
            Some(snapshot) => snapshot.clone(),
            None => self.read_local().await.map_err(|error| Failure::Other(error.to_string()))?,
        };
        let values = self.scoped(&server.values);
        let keep = self.keep();
        let merged = merge_with_server(MergeInput {
            server: &values,
            local: &local,
            pending: &self.meta.pending,
            first_sync: !self.meta.synced,
            keep: Some(&keep),
        });
        let stored = if merged.apply.is_empty() {
            None
        } else {
            self.local.apply(&merged.apply).await.map_err(|error| Failure::Other(error.to_string()))?
        };
        let mut seen = merged.apply;
        seen.extend(stored.unwrap_or_default());
        self.snapshot = Some(apply_patch(&local, &seen));
        self.meta.state = Some(server.state);
        self.meta.pending = merged.pending;
        self.meta.synced = true;
        self.save();
        Ok(())
    }

    async fn push(&mut self, now: i64) -> std::result::Result<(), Failure> {
        let mut attempt = 1;
        loop {
            let batch = self.meta.pending.clone();
            if batch.is_empty() {
                self.succeeded(now);
                return Ok(());
            }
            let outcome = self
                .transport
                .save(&batch, self.meta.state.as_deref())
                .await
                .map_err(|error| Failure::Request(error.to_string()))?;
            if outcome.ok {
                self.sent(&batch, outcome.state, now);
                attempt += 1;
                continue;
            }
            let kind = outcome.kind.unwrap_or_default();
            match kind.as_str() {
                "stateMismatch" if attempt < MAX_ATTEMPTS => {
                    // Someone else wrote in between: take their changes in, then send ours again.
                    self.pull().await?;
                }
                "invalidProperties" => {
                    let named: Vec<String> =
                        outcome.properties.into_iter().filter(|key| batch.contains_key(key)).collect();
                    self.refuse(if named.is_empty() { batch.keys().cloned().collect() } else { named });
                }
                "tooLarge" | "overQuota" => self.refuse(batch.keys().cloned().collect()),
                _ => return Err(Failure::Other(kind)),
            }
            attempt += 1;
        }
    }

    /// The server has `batch`; what changed here meanwhile stays queued.
    fn sent(&mut self, batch: &SettingsPatch, state: Option<String>, now: i64) {
        for (key, value) in batch {
            if self.meta.pending.get(key).is_some_and(|waiting| same_value(waiting, value)) {
                self.meta.pending.remove(key);
            }
        }
        self.meta.state = state;
        self.meta.last_sync = Some(now);
        self.save();
    }

    fn refuse(&mut self, keys: Vec<String>) {
        for key in keys {
            self.meta.pending.remove(&key);
            if !self.meta.refused.contains(&key) {
                self.meta.refused.push(key);
            }
        }
        self.save();
    }

    fn succeeded(&mut self, now: i64) {
        self.retry_delay = self.options.retry_ms;
        self.retry_at = None;
        self.meta.last_sync = Some(now);
        self.save();
        self.set_status(|status| {
            status.phase = SyncPhase::Ok;
            status.problem = None;
            status.detail = None;
        });
    }

    fn failed(&mut self, failure: Failure, now: i64) {
        let (problem, detail) = match failure {
            Failure::Request(detail) => (SyncProblem::Offline, detail),
            Failure::Other(detail) => (SyncProblem::Failed, detail),
        };
        self.set_status(|status| {
            status.phase = SyncPhase::Error;
            status.problem = Some(problem);
            status.detail = Some(detail);
        });
        if self.stopped {
            return;
        }
        self.retry_at = Some(now + self.retry_delay);
        self.retry_delay = (self.retry_delay * 2).min(MAX_RETRY_MS);
    }

    fn save(&mut self) {
        self.storage.save(&self.meta);
    }

    fn set_status(&mut self, change: impl FnOnce(&mut SyncStatus)) {
        change(&mut self.status);
        self.status.last_sync = self.meta.last_sync;
        self.status.pending = self.meta.pending.len();
        self.status.refused = self.meta.refused.len();
        if let Some(listener) = &mut self.on_status {
            listener(&self.status);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Port of apps/desktop/src/lib/settingsSyncQueue.test.ts. Vitest's fake timers become
    //! `run_due` at a later time.

    use std::sync::{Arc, Mutex};

    use serde_json::{Map, Value, json};

    use super::*;
    use crate::error::Error;

    fn map(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            other => panic!("not an object: {other}"),
        }
    }

    /// A server in memory that behaves like the settings extension.
    #[derive(Default)]
    struct FakeServer {
        state: u64,
        values: SettingsValues,
        offline: bool,
        saves: Vec<(SettingsPatch, Option<String>)>,
        /// Keys refused with invalidProperties.
        refuse: HashSet<String>,
        loads: usize,
    }

    impl FakeServer {
        /// Another device writes.
        fn write(&mut self, patch: Value) {
            self.values = apply_patch(&self.values, &map(patch));
            self.state += 1;
        }
    }

    #[derive(Clone, Default)]
    struct Server(Arc<Mutex<FakeServer>>);

    impl Server {
        fn get(&self) -> std::sync::MutexGuard<'_, FakeServer> {
            self.0.lock().unwrap()
        }
    }

    impl SyncTransport for Server {
        fn load(&mut self) -> impl Future<Output = Result<UserSettings>> + Send {
            let mut server = self.get();
            server.loads += 1;
            let result = if server.offline {
                Err(Error::connection("offline"))
            } else {
                Ok(UserSettings { state: server.state.to_string(), values: server.values.clone() })
            };
            std::future::ready(result)
        }

        fn save(
            &mut self,
            patch: &SettingsPatch,
            if_in_state: Option<&str>,
        ) -> impl Future<Output = Result<UserSettingsSaved>> + Send {
            let mut server = self.get();
            let result = if server.offline {
                Err(Error::connection("offline"))
            } else {
                server.saves.push((patch.clone(), if_in_state.map(String::from)));
                let refused: Vec<String> = patch.keys().filter(|key| server.refuse.contains(*key)).cloned().collect();
                if if_in_state.is_some_and(|state| state != server.state.to_string()) {
                    Ok(UserSettingsSaved {
                        ok: false,
                        state: None,
                        kind: Some("stateMismatch".into()),
                        properties: vec![],
                    })
                } else if !refused.is_empty() {
                    Ok(UserSettingsSaved {
                        ok: false,
                        state: None,
                        kind: Some("invalidProperties".into()),
                        properties: refused,
                    })
                } else {
                    server.values = apply_patch(&server.values, patch);
                    server.state += 1;
                    Ok(UserSettingsSaved {
                        ok: true,
                        state: Some(server.state.to_string()),
                        kind: None,
                        properties: vec![],
                    })
                }
            };
            std::future::ready(result)
        }
    }

    #[derive(Default)]
    struct FakeDevice {
        values: SettingsValues,
        /// Stores this key with this value instead of what came, and says so.
        rewrite: Option<(String, Value)>,
    }

    #[derive(Clone, Default)]
    struct Device(Arc<Mutex<FakeDevice>>);

    impl Device {
        fn new(values: Value) -> Self {
            Self(Arc::new(Mutex::new(FakeDevice { values: map(values), rewrite: None })))
        }
        fn values(&self) -> SettingsValues {
            self.0.lock().unwrap().values.clone()
        }
        fn change(&self, changes: Value) {
            self.0.lock().unwrap().values.extend(map(changes));
        }
    }

    impl SyncLocal for Device {
        fn read(&mut self) -> impl Future<Output = Result<SettingsValues>> + Send {
            std::future::ready(Ok(self.values()))
        }

        fn apply(&mut self, patch: &SettingsPatch) -> impl Future<Output = Result<Option<SettingsPatch>>> + Send {
            let mut device = self.0.lock().unwrap();
            let stored = match &device.rewrite {
                Some((key, value)) if patch.contains_key(key) => Some(Map::from_iter([(key.clone(), value.clone())])),
                _ => None,
            };
            let mut patch = patch.clone();
            patch.extend(stored.clone().unwrap_or_default());
            device.values = apply_patch(&device.values, &patch);
            std::future::ready(Ok(stored))
        }
    }

    #[derive(Clone, Default)]
    struct Storage(Arc<Mutex<Option<SyncMeta>>>);

    impl SyncStorage for Storage {
        fn load(&mut self) -> Option<SyncMeta> {
            self.0.lock().unwrap().clone()
        }
        fn save(&mut self, meta: &SyncMeta) {
            *self.0.lock().unwrap() = Some(meta.clone());
        }
    }

    type Queue = SettingsSyncQueue<Server, Device, Storage>;

    fn options() -> SyncOptions {
        SyncOptions { debounce_ms: 50, retry_ms: 1000, ..SyncOptions::new("mini@uwumail.test", true) }
    }

    fn queue_for(server: &Server, device: &Device, storage: &Storage, options: SyncOptions) -> Queue {
        SettingsSyncQueue::new(options, server.clone(), device.clone(), storage.clone())
    }

    const T0: i64 = 1_000_000;

    #[tokio::test]
    async fn unites_both_sides_on_the_first_start() {
        let server = Server::default();
        server.get().write(json!({ "theme": "dark", "trustedSenders:@server.example": true }));
        let device = Device::new(json!({ "theme": "light", "trustedSenders:@local.example": true }));
        queue_for(&server, &device, &Storage::default(), options()).start(T0).await;
        assert_eq!(
            device.values(),
            map(json!({
                "theme": "dark",
                "trustedSenders:@server.example": true,
                "trustedSenders:@local.example": true,
            }))
        );
        assert_eq!(server.get().values, device.values());
    }

    #[tokio::test]
    async fn sends_changes_made_here_in_one_batch_once_they_settle() {
        let server = Server::default();
        let device = Device::new(json!({ "theme": "light" }));
        let mut queue = queue_for(&server, &device, &Storage::default(), options());
        queue.start(T0).await;
        server.get().saves.clear();

        device.change(json!({ "theme": "dark", "linkDomains:a.example": true }));
        queue.local_changed(T0).await;
        device.change(json!({ "tone": "neutral" }));
        queue.local_changed(T0).await;
        assert!(server.get().saves.is_empty());
        queue.run_due(T0 + 60).await;
        let saves = server.get().saves.clone();
        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].0, map(json!({ "theme": "dark", "linkDomains:a.example": true, "tone": "neutral" })));
        assert_eq!(server.get().values, device.values());
    }

    #[tokio::test]
    async fn takes_what_other_devices_wrote_and_doesnt_answer_its_own_echo() {
        let server = Server::default();
        let device = Device::new(json!({ "theme": "light", "linkDomains:old.example": true }));
        let mut queue = queue_for(&server, &device, &Storage::default(), options());
        queue.start(T0).await;
        let loads = server.get().loads;

        // Our own write comes back as a push with the state we already have.
        let state = server.get().state.to_string();
        queue.remote_changed(Some(&state), T0).await;
        assert_eq!(server.get().loads, loads);

        server.get().write(json!({ "theme": "dark", "linkDomains:old.example": null }));
        server.get().saves.clear();
        let state = server.get().state.to_string();
        queue.remote_changed(Some(&state), T0).await;
        assert_eq!(device.values(), map(json!({ "theme": "dark" })));
        // Taking the server's values over is not a change to send back.
        queue.local_changed(T0).await;
        queue.run_due(T0 + 60).await;
        assert!(server.get().saves.is_empty());
    }

    #[tokio::test]
    async fn keeps_changes_while_offline_across_a_restart_and_sends_them_later() {
        let server = Server::default();
        let storage = Storage::default();
        let device = Device::new(json!({ "theme": "light" }));
        let mut first = queue_for(&server, &device, &storage, options());
        first.start(T0).await;

        server.get().offline = true;
        device.change(json!({ "theme": "dark", "trustedSenders:@a.example": true }));
        first.local_changed(T0).await;
        first.run_due(T0 + 60).await;
        let status = first.current_status();
        assert_eq!(status.phase, SyncPhase::Error);
        assert_eq!(status.problem, Some(SyncProblem::Offline));
        assert_eq!(status.pending, 2);
        first.stop();

        // Meanwhile another device removes nothing but adds an entry.
        server.get().offline = false;
        server.get().write(json!({ "linkDomains:b.example": true }));

        let mut second = queue_for(&server, &device, &storage, options());
        second.start(T0 + 100).await;
        assert_eq!(
            server.get().values,
            map(json!({ "theme": "dark", "trustedSenders:@a.example": true, "linkDomains:b.example": true }))
        );
        assert_eq!(device.values(), server.get().values);
        assert_eq!(second.current_status().phase, SyncPhase::Ok);
        assert_eq!(second.current_status().pending, 0);
    }

    #[tokio::test]
    async fn tries_again_after_a_failure() {
        let server = Server::default();
        let device = Device::new(json!({ "theme": "light" }));
        server.get().offline = true;
        let mut queue = queue_for(&server, &device, &Storage::default(), options());
        queue.start(T0).await;
        assert_eq!(queue.current_status().phase, SyncPhase::Error);
        server.get().offline = false;
        queue.run_due(T0 + 1000).await;
        assert_eq!(queue.current_status().phase, SyncPhase::Ok);
        assert_eq!(server.get().values, map(json!({ "theme": "light" })));
    }

    #[tokio::test]
    async fn merges_and_sends_again_when_someone_else_wrote_in_between() {
        let server = Server::default();
        let device = Device::new(json!({ "theme": "light" }));
        let mut queue = queue_for(&server, &device, &Storage::default(), options());
        queue.start(T0).await;

        // Another device writes, but its push hasn't arrived yet.
        server.get().write(json!({ "tone": "neutral", "linkDomains:x.example": true }));
        device.change(json!({ "theme": "dark" }));
        queue.local_changed(T0).await;
        queue.flush(T0).await;

        let saves = server.get().saves.clone();
        assert_eq!(saves[saves.len() - 2].0.get("theme"), Some(&json!("dark")));
        assert_eq!(
            server.get().values,
            map(json!({ "theme": "dark", "tone": "neutral", "linkDomains:x.example": true }))
        );
        assert_eq!(device.values(), server.get().values);
    }

    #[tokio::test]
    async fn keeps_refused_keys_on_this_device_and_sends_the_rest() {
        let server = Server::default();
        server.get().refuse.insert("linkDomains:refused.example".into());
        let device = Device::new(json!({ "theme": "light" }));
        let mut queue = queue_for(&server, &device, &Storage::default(), options());
        queue.start(T0).await;

        device.change(json!({ "linkDomains:refused.example": true, "linkDomains:fine.example": true }));
        queue.local_changed(T0).await;
        queue.flush(T0).await;
        assert_eq!(server.get().values, map(json!({ "theme": "light", "linkDomains:fine.example": true })));
        assert_eq!(queue.current_status().phase, SyncPhase::Ok);
        assert_eq!(queue.current_status().refused, 1);

        // A later merge doesn't take it away here just because the server lacks it.
        queue.refresh(T0).await;
        assert_eq!(device.values().get("linkDomains:refused.example"), Some(&json!(true)));
    }

    #[tokio::test]
    async fn doesnt_send_back_what_this_device_stored_differently() {
        let server = Server::default();
        let signature = json!({ "email": "", "name": "Kurz", "html": "<p onclick=x>Mini</p>", "forNew": false, "forReplies": false });
        server.get().write(json!({ "signature:abc": signature }));
        let device = Device::default();
        let mut cleaned = signature.clone();
        cleaned["html"] = json!("<p>Mini</p>");
        device.0.lock().unwrap().rewrite = Some(("signature:abc".into(), cleaned));
        let mut queue = queue_for(&server, &device, &Storage::default(), options());
        queue.start(T0).await;
        server.get().saves.clear();
        queue.local_changed(T0).await;
        queue.run_due(T0 + 60).await;
        assert!(server.get().saves.is_empty());
    }

    #[tokio::test]
    async fn leaves_signatures_alone_where_they_arent_kept_locally() {
        let server = Server::default();
        let signature =
            json!({ "email": "", "name": "Kurz", "html": "<p>Mini</p>", "forNew": false, "forReplies": false });
        server.get().write(json!({ "signature:abc": signature }));
        let device = Device::new(json!({ "theme": "light" }));
        let options = SyncOptions { signatures: false, ..options() };
        queue_for(&server, &device, &Storage::default(), options).start(T0).await;
        assert_eq!(device.values(), map(json!({ "theme": "light" })));
        assert!(server.get().values.contains_key("signature:abc"));
    }

    #[tokio::test]
    async fn takes_the_servers_lists_as_they_are_after_another_login() {
        let server = Server::default();
        server.get().write(json!({ "trustedSenders:@mine.example": true }));
        let storage = Storage::default();
        *storage.0.lock().unwrap() = Some(SyncMeta {
            account: "leni@uwumail.test".into(),
            state: Some("4".into()),
            pending: Map::new(),
            refused: vec![],
            synced: true,
            last_sync: Some(1),
        });
        let device = Device::new(json!({ "trustedSenders:@theirs.example": true }));
        let options = SyncOptions { on_account_switch: AccountSwitch::Server, ..options() };
        queue_for(&server, &device, &storage, options).start(T0).await;
        assert_eq!(device.values(), map(json!({ "trustedSenders:@mine.example": true })));
        assert_eq!(server.get().values, map(json!({ "trustedSenders:@mine.example": true })));
    }
}
