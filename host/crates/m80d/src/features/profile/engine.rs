//! The profile feature's task and the state it shares with IPC (`docs/contracts/profiles/README.md`
//! "Sync", "Seams" → service rules).
//!
//! The task owns every call into the section providers: the build once after `register`, the
//! build 200 ms after the first `changed` of a burst ([`DEBOUNCE`]), and `export` /
//! `check_import` / `apply_import` for the IPC methods. After a build (or a rename) it makes a new
//! [`Snapshot`]; when its rev changed and a profile-capable device is linked, it syncs it. One sync
//! runs at a time, as a future polled by the same task, so builds go on during a sync; a change
//! during a sync is synced (newest snapshot) when it ends. After every handshake the sync starts
//! with STATE and LIST; after a change it starts with BEGIN when this session already knows the
//! device's files. Failures: `busy` is retried every [`BUSY_RETRY`] while linked; everything else
//! waits for the next change or handshake.
//!
//! What it reports outside the feature ([`super::report`]): a `profile_sync` activity entry for every
//! COMMIT that succeeded and for every new failure (once per error until the next success), and the
//! problem `profile.sync_failed` while the current session's sync has failed.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::profile::{self as api, DeviceProfile, SyncError};
use m80_link::{LinkInfo, SessionHandle};
use m80_proto::chan::files::validate_path;
use m80_proto::chan::profile::{self as chan, ActiveEvt, HostId, Rev};
use serde_json::Value;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::Instant;

use super::report::{self, Reporters};
use super::section::{ProfileSections, SectionContent, SectionProvider};
use super::snapshot::Snapshot;
use super::store::StateStore;
use super::sync::{self, DeviceView, Failure};
use crate::feature::BoxFuture;
use crate::service::ServiceHandle;

/// A new snapshot is built this long after the first change of a burst (never sooner).
pub const DEBOUNCE: Duration = Duration::from_millis(200);
/// After a `busy` failure, a new attempt this often while linked.
pub const BUSY_RETRY: Duration = Duration::from_secs(60);

/// Service wall clock, Unix ms.
pub fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The message of a caught panic.
fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    let m = p
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into());
    format!("the provider panicked: {m}")
}

/// Runs a provider call, turning an error or a panic into its message.
fn guarded<T>(f: impl FnOnce() -> Result<T, super::section::SectionError>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(e.0),
        Err(p) => Err(panic_message(p.as_ref())),
    }
}

/// One build of a provider, checked: `Err` on a failure, a panic, more than `max_bytes`, or an
/// asset with an invalid device path.
pub fn build_one(p: &dyn SectionProvider) -> Result<Option<SectionContent>, String> {
    let c = guarded(|| p.build())?;
    if let Some(c) = &c {
        if c.bytes.len() > p.max_bytes() {
            return Err(format!(
                "the section is {} bytes, more than its limit of {}",
                c.bytes.len(),
                p.max_bytes()
            ));
        }
        if let Some(a) = c.assets.iter().find(|a| validate_path(&a.remote).is_err()) {
            return Err(format!("invalid asset path {:?}", a.remote));
        }
    }
    Ok(c)
}

/// What `profile.import` did ([`Cmd::Import`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    /// Every provider applied its part (or reset); the section names that had a part.
    Applied(Vec<String>),
    /// Providers refused their part: `(section, message)`; nothing was applied.
    Refused(Vec<(String, String)>),
    /// A provider could not store its part; the ones before it stay applied.
    Failed {
        /// Providers applied before the failure.
        applied: Vec<String>,
        /// The provider that failed.
        part: String,
        /// Its message.
        message: String,
    },
}

/// Parts for `profile.export`, or the provider that failed: `(section, message)`.
pub type ExportParts = Result<BTreeMap<String, Value>, (String, String)>;

/// Commands to the task.
#[derive(Debug)]
pub enum Cmd {
    /// A new device session.
    Linked(Arc<LinkInfo>),
    /// The session ended.
    Unlinked,
    /// `[profile] name` was set.
    Renamed(String),
    /// Collect every provider's export part.
    Export(oneshot::Sender<ExportParts>),
    /// Check, then apply, the parts of an archive.
    Import(BTreeMap<String, Value>, oneshot::Sender<ImportOutcome>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    /// STATE + LIST first (after a handshake, a retry).
    Full,
    /// Straight to BEGIN if this session knows the device's files (after a change).
    Push,
}

#[derive(Debug)]
struct State {
    config_name: Option<String>,
    fallback_name: String,
    store: StateStore,
    /// Last good content per section (`None`: no file); persisted ones included.
    contents: BTreeMap<String, Option<SectionContent>>,
    /// Providers whose `build` was called in this run.
    attempted: BTreeSet<String>,
    errors: BTreeMap<String, String>,
    snapshot: Arc<Snapshot>,
    confirmed_rev: Option<Rev>,
    last_sync_ms: Option<u64>,
    syncing: bool,
    error: Option<SyncError>,
    /// The failure last recorded in the activity history since the last success (once per error).
    recorded_failure: Option<SyncError>,
    linked: bool,
    /// The last ACTIVE, with the link generation it arrived in (None: before "linked").
    active: Option<(ActiveEvt, Option<u64>)>,
    device_profiles: Vec<DeviceProfile>,
    last_note: Option<api::Profile>,
}

/// State shared by the task, the IPC methods and the controller hooks.
#[derive(Debug)]
pub struct Core {
    /// The section providers.
    pub sections: Arc<ProfileSections>,
    /// This computer's host id (`link.host_id`).
    pub host: Option<HostId>,
    state: Mutex<State>,
    notes: broadcast::Sender<api::Profile>,
    /// The activity and problem sinks, connected at the feature's start.
    reporters: OnceLock<Reporters>,
}

impl Core {
    /// The state before `start`: no section, nothing confirmed.
    pub fn new(
        sections: Arc<ProfileSections>,
        host: Option<HostId>,
        config_name: Option<String>,
        fallback_name: String,
    ) -> Core {
        let name = config_name.clone().unwrap_or_else(|| fallback_name.clone());
        let (notes, _) = broadcast::channel(64);
        Core {
            sections,
            host,
            state: Mutex::new(State {
                config_name,
                fallback_name,
                store: StateStore::memory(host.as_ref()),
                contents: BTreeMap::new(),
                attempted: BTreeSet::new(),
                errors: BTreeMap::new(),
                snapshot: Arc::new(Snapshot::new(name, BTreeMap::new())),
                confirmed_rev: None,
                last_sync_ms: None,
                syncing: false,
                error: None,
                recorded_failure: None,
                linked: false,
                active: None,
                device_profiles: Vec::new(),
                last_note: None,
            }),
            notes,
            reporters: OnceLock::new(),
        }
    }

    /// Connects the activity history and the problems (once, from the feature's start).
    pub fn connect_reporters(&self, r: Reporters) {
        let _ = self.reporters.set(r);
    }

    fn report(&self, f: impl FnOnce(&Reporters)) {
        if let Some(r) = self.reporters.get() {
            f(r);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Takes the persisted state (at `start`): the confirmed rev and the last good sections.
    pub fn load(&self, store: StateStore) {
        {
            let mut s = self.state();
            (s.confirmed_rev, s.last_sync_ms) = store.confirmed();
            s.contents = store.sections();
            s.store = store;
        }
        self.rebuild_snapshot();
    }

    /// Where the sync state is kept (None: in memory).
    pub fn store_dir(&self) -> Option<std::path::PathBuf> {
        self.state().store.dir().map(|d| d.to_path_buf())
    }

    /// The current snapshot.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.state().snapshot.clone()
    }

    /// `profile.get`.
    pub fn profile(&self) -> api::Profile {
        let names = self.sections.names();
        let s = self.state();
        let snap = &s.snapshot;
        api::Profile {
            host_id: self.host.map(|h| h.hex()).unwrap_or_default(),
            name: snap.name.clone(),
            rev: snap.rev.hex(),
            synced: s.confirmed_rev == Some(snap.rev),
            syncing: s.syncing,
            last_sync_ms: s.last_sync_ms,
            error: s.error.clone(),
            sections: names
                .iter()
                .map(|n| {
                    let f = snap.sections.get(*n);
                    api::Section {
                        name: n.to_string(),
                        bytes: f.map(|f| f.content.bytes.len() as u64),
                        sha256: f.map(|f| m80_proto::to_hex(&f.sha256)),
                        error: s.errors.get(*n).cloned(),
                    }
                })
                .collect(),
            active_on_device: s
                .active
                .filter(|_| s.linked)
                .map(|(e, _)| api::Active {
                    host_id: e.host_id.map(|h| h.hex()),
                    rev: e.rev.map(|r| r.hex()),
                    source: e.source.as_str().into(),
                }),
            device_profiles: s.device_profiles.clone(),
        }
    }

    /// Subscribes to `profile` notifications (sent when the [`profile`](Self::profile) changes).
    pub fn subscribe(&self) -> broadcast::Receiver<api::Profile> {
        self.notes.subscribe()
    }

    /// Sends the `profile` notification if anything changed since the last one.
    pub fn publish(&self) {
        let p = self.profile();
        let changed = {
            let mut s = self.state();
            let c = s.last_note.as_ref() != Some(&p);
            if c {
                s.last_note = Some(p.clone());
            }
            c
        };
        if changed {
            let _ = self.notes.send(p);
        }
    }

    /// Builds one provider and keeps the result (the last good content stays on failure).
    fn build(&self, p: &dyn SectionProvider) {
        let name = p.name();
        let r = build_one(p);
        let mut s = self.state();
        s.attempted.insert(name.to_string());
        match r {
            Ok(content) => {
                s.errors.remove(name);
                if s.contents.get(name) != Some(&content) {
                    s.store.set_section(name, content.as_ref());
                    s.contents.insert(name.to_string(), content);
                }
            }
            Err(msg) => {
                tracing::warn!(section = name, error = %msg, "profile: section provider failed; keeping its last good content");
                s.errors.insert(name.to_string(), msg);
            }
        }
    }

    /// Builds every registered provider not built yet in this run.
    fn build_unattempted(&self) {
        for p in self.sections.providers() {
            let done = self.state().attempted.contains(p.name());
            if !done {
                self.build(p.as_ref());
            }
        }
    }

    /// A new snapshot from the registered sections' contents and the name; true if its rev
    /// differs from the previous one.
    fn rebuild_snapshot(&self) -> bool {
        let names = self.sections.names();
        let mut s = self.state();
        let contents = names
            .iter()
            .filter_map(|n| {
                s.contents
                    .get(*n)
                    .cloned()
                    .flatten()
                    .map(|c| (n.to_string(), c))
            })
            .collect();
        let name = s
            .config_name
            .clone()
            .unwrap_or_else(|| s.fallback_name.clone());
        let snap = Snapshot::new(name, contents);
        let changed = snap.rev != s.snapshot.rev;
        s.snapshot = Arc::new(snap);
        changed
    }

    fn set_config_name(&self, name: String) {
        self.state().config_name = Some(name);
    }

    /// The device confirmed holding `rev`; `synced`: it equals the snapshot being synced (stamps
    /// `last_sync_ms`).
    fn confirm(&self, rev: Option<Rev>, synced: bool) {
        let mut s = self.state();
        s.confirmed_rev = rev;
        if synced {
            s.last_sync_ms = Some(wall_ms());
        }
        let (r, t) = (s.confirmed_rev, s.last_sync_ms);
        s.store.set_confirmed(r, t);
        drop(s);
        self.publish();
    }

    /// The device's profiles as LIST reported them.
    pub fn set_device_profiles(&self, l: Vec<DeviceProfile>) {
        self.state().device_profiles = l;
        self.publish();
    }

    /// Sets or clears `Profile.error`. `live`: the failure belongs to the session in progress (it then
    /// sets `profile.sync_failed`; a failure of a session that already ended does not). A new error is
    /// recorded in the activity history once until the next success; `None` (a success) clears the problem.
    fn set_error(&self, e: Option<SyncError>, live: bool) {
        let record = {
            let mut s = self.state();
            s.error = e.clone();
            match &e {
                Some(err) if s.recorded_failure.as_ref() != Some(err) => {
                    s.recorded_failure = Some(err.clone());
                    true
                }
                Some(_) => false,
                None => {
                    s.recorded_failure = None;
                    false
                }
            }
        };
        self.report(|r| match &e {
            Some(err) => {
                if record {
                    r.record(report::failed_entry(err));
                }
                if live {
                    r.set_problem(err);
                }
            }
            None => r.clear_problem(),
        });
    }

    fn set_syncing(&self, on: bool) {
        self.state().syncing = on;
    }

    fn is_linked(&self) -> bool {
        self.state().linked
    }

    /// The device was last confirmed to hold the current snapshot.
    fn synced(&self) -> bool {
        let s = self.state();
        s.confirmed_rev == Some(s.snapshot.rev)
    }

    /// An ACTIVE event; `generation`: the link generation it arrived in, if linked then.
    pub fn on_active(&self, e: ActiveEvt, generation: Option<u64>) {
        self.state().active = Some((e, generation));
        self.publish();
    }

    /// A new device session (controller order). An ACTIVE of another session is dropped; one
    /// that arrived during this session's handshake is kept.
    pub fn on_linked(&self, generation: u64) {
        {
            let mut s = self.state();
            s.linked = true;
            if matches!(s.active, Some((_, Some(g))) if g != generation) {
                s.active = None;
            }
        }
        self.publish();
    }

    /// The session ended (its `profile.sync_failed` ends with it). Its ACTIVE goes with it; one that
    /// arrived while the link showed no session stays: it is the handshake ACTIVE of the session being
    /// set up (the controller may report this end after that session's first events).
    pub fn on_unlinked(&self) {
        {
            let mut s = self.state();
            s.linked = false;
            if matches!(s.active, Some((_, Some(_)))) {
                s.active = None;
            }
        }
        self.report(Reporters::clear_problem);
        self.publish();
    }

    fn export_parts(&self) -> ExportParts {
        let mut parts = BTreeMap::new();
        for p in self.sections.providers() {
            match guarded(|| p.export()) {
                Ok(Some(v)) => {
                    parts.insert(p.name().to_string(), v);
                }
                Ok(None) => {}
                Err(m) => return Err((p.name().to_string(), m)),
            }
        }
        Ok(parts)
    }

    fn import_parts(&self, parts: &BTreeMap<String, Value>) -> ImportOutcome {
        let providers = self.sections.providers();
        let refused: Vec<(String, String)> = providers
            .iter()
            .filter_map(|p| {
                guarded(|| p.check_import(parts.get(p.name())))
                    .err()
                    .map(|m| (p.name().to_string(), m))
            })
            .collect();
        if !refused.is_empty() {
            return ImportOutcome::Refused(refused);
        }
        let mut applied = Vec::new();
        for p in &providers {
            if let Err(message) = guarded(|| p.apply_import(parts.get(p.name()))) {
                return ImportOutcome::Failed {
                    applied,
                    part: p.name().to_string(),
                    message,
                };
            }
            applied.push(p.name().to_string());
        }
        let mut carried: Vec<String> = providers
            .iter()
            .map(|p| p.name().to_string())
            .filter(|n| parts.contains_key(n))
            .collect();
        carried.sort();
        ImportOutcome::Applied(carried)
    }

    /// Starts a sync over the current session, if there is one that can take it.
    fn start_sync(
        self: &Arc<Self>,
        h: &ServiceHandle,
        want: Want,
        device: &Option<(u64, DeviceView)>,
    ) -> Option<BoxFuture<'static, (u64, Result<DeviceView, Failure>)>> {
        let (session, info) = h.linked().ok()?;
        let host = self.host?;
        if !info.device.has_cap(chan::CAP) {
            return None;
        }
        // Every registered provider is built once before the first sync of a run.
        self.build_unattempted();
        self.rebuild_snapshot();
        let snap = self.snapshot();
        let known = match want {
            Want::Full => None,
            Want::Push => device
                .as_ref()
                .filter(|(g, _)| *g == info.generation)
                .map(|(_, v)| v.clone()),
        };
        self.set_syncing(true);
        self.publish();
        let core = self.clone();
        let generation = info.generation;
        tracing::debug!(rev = %snap.rev, full = known.is_none(), "profile: sync");
        Some(Box::pin(async move {
            (generation, core.sync_once(session, host, snap, known).await)
        }))
    }

    async fn sync_once(
        self: Arc<Self>,
        session: SessionHandle,
        host: HostId,
        snap: Arc<Snapshot>,
        known: Option<DeviceView>,
    ) -> Result<DeviceView, Failure> {
        let view = match known {
            Some(v) => v,
            None => {
                let v = sync::state(&session).await?;
                self.confirm(v.rev, v.rev == Some(snap.rev));
                match sync::list(&session).await {
                    Ok(l) => self.set_device_profiles(l),
                    Err(e) => tracing::debug!(error = %e, "profile: LIST failed"),
                }
                v
            }
        };
        if view.rev == Some(snap.rev) {
            return Ok(view);
        }
        let uploaded = sync::push(&session, &host, &snap, &view).await?;
        self.confirm(Some(snap.rev), true);
        tracing::info!(rev = %snap.rev, "profile: synced");
        let same_files = view.files == snap.files();
        self.report(|r| r.record(report::synced_entry(&snap.rev, uploaded, same_files)));
        match sync::list(&session).await {
            Ok(l) => self.set_device_profiles(l),
            Err(e) => tracing::debug!(error = %e, "profile: LIST failed"),
        }
        Ok(DeviceView {
            rev: Some(snap.rev),
            files: snap.files(),
        })
    }
}

async fn sleep_opt(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t).await,
        None => std::future::pending().await,
    }
}

async fn poll_opt<T>(f: &mut Option<BoxFuture<'static, T>>) -> T {
    match f {
        Some(f) => f.await,
        None => std::future::pending().await,
    }
}

/// The task (see the module docs). Ends on shutdown.
pub async fn run(core: Arc<Core>, h: ServiceHandle, mut cmds: mpsc::UnboundedReceiver<Cmd>) {
    let shutdown = h.shutdown_token();
    let mut burst: Option<Instant> = None;
    let mut dirty: BTreeSet<String> = BTreeSet::new();
    let mut want: Option<Want> = None;
    let mut running: Option<BoxFuture<'static, (u64, Result<DeviceView, Failure>)>> = None;
    let mut retry_at: Option<Instant> = None;
    let mut device: Option<(u64, DeviceView)> = None;
    loop {
        // Registrations (built at once) and changes (debounced) since the last turn.
        let pending = core.sections.take_pending();
        if !pending.registered.is_empty() {
            for name in &pending.registered {
                if let Some(p) = core.sections.provider(name) {
                    core.build(p.as_ref());
                }
            }
            if core.rebuild_snapshot() {
                want.get_or_insert(Want::Push);
            }
            core.publish();
        }
        if !pending.changed.is_empty() {
            dirty.extend(pending.changed);
            burst.get_or_insert_with(|| Instant::now() + DEBOUNCE);
        }
        if running.is_none() {
            if let Some(w) = want.take() {
                running = core.start_sync(&h, w, &device);
            }
        }
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = core.sections.notified() => {}
            c = cmds.recv() => match c {
                None => break,
                Some(Cmd::Linked(info)) => {
                    let current = h.linked().ok().map(|(_, i)| i.generation);
                    if current == Some(info.generation) {
                        device = None;
                        retry_at = None;
                        want = None;
                        if !info.device.has_cap(chan::CAP) {
                            tracing::info!("device has no `profile` capability: no profile sync");
                            core.set_error(
                                Some(SyncError::new(
                                    SyncError::UNSUPPORTED,
                                    "the keyboard's firmware does not support profiles",
                                )),
                                true,
                            );
                        } else if core.host.is_none() {
                            core.set_error(
                                Some(SyncError::new(
                                    SyncError::NO_HOST_ID,
                                    "this computer has no host id (link.host_id)",
                                )),
                                true,
                            );
                        } else {
                            want = Some(Want::Full);
                        }
                        core.publish();
                    }
                }
                Some(Cmd::Unlinked) => {
                    device = None;
                    retry_at = None;
                    want = None;
                }
                Some(Cmd::Renamed(name)) => {
                    core.set_config_name(name);
                    burst.get_or_insert_with(|| Instant::now() + DEBOUNCE);
                }
                Some(Cmd::Export(tx)) => {
                    let _ = tx.send(core.export_parts());
                }
                Some(Cmd::Import(parts, tx)) => {
                    let _ = tx.send(core.import_parts(&parts));
                }
            },
            _ = sleep_opt(burst) => {
                burst = None;
                for name in std::mem::take(&mut dirty) {
                    if let Some(p) = core.sections.provider(&name) {
                        core.build(p.as_ref());
                    }
                }
                // A new rev syncs; so does any change after a failed sync ("retried after the
                // next change"), even one that left the rev as it was.
                if core.rebuild_snapshot() || !core.synced() {
                    want.get_or_insert(Want::Push);
                }
                core.publish();
            }
            (generation, r) = poll_opt(&mut running) => {
                running = None;
                core.set_syncing(false);
                match r {
                    Ok(view) => {
                        core.set_error(None, true);
                        retry_at = None;
                        if view.rev != Some(core.snapshot().rev) {
                            want.get_or_insert(Want::Push);
                        }
                        device = Some((generation, view));
                    }
                    Err(f) => {
                        tracing::warn!(code = %f.code, error = %f.message, "profile: sync failed");
                        if f.code == SyncError::LINK {
                            device = None;
                        }
                        if f.code == SyncError::BUSY && core.is_linked() {
                            retry_at = Some(Instant::now() + BUSY_RETRY);
                        }
                        let live = h.linked().ok().map(|(_, i)| i.generation) == Some(generation);
                        core.set_error(Some(f), live);
                    }
                }
                core.publish();
            }
            _ = sleep_opt(retry_at) => {
                retry_at = None;
                want.get_or_insert(Want::Full);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> Core {
        Core::new(Arc::new(ProfileSections::default()), Some(HostId([0xa0; 16])), None, "studio".into())
    }

    fn cache(h: u8) -> ActiveEvt {
        ActiveEvt {
            host_id: Some(HostId([h; 16])),
            rev: Some(Rev([1; 8])),
            source: chan::Source::Cache,
        }
    }

    /// The handshake's ACTIVE arrives while m80-link shows no session (it publishes one once INFO is
    /// answered), and the controller may report the end of the previous session after it.
    #[test]
    fn a_handshake_active_survives_the_late_end_of_the_previous_session() {
        let c = core();
        c.on_linked(1);
        c.on_active(cache(1), Some(1));
        assert!(c.profile().active_on_device.is_some());
        // session 2 handshaking: its ACTIVE first, then the end of session 1 as the controller saw it
        c.on_active(cache(0xa0), None);
        c.on_unlinked();
        assert!(c.profile().active_on_device.is_none(), "nothing shown while unlinked");
        c.on_linked(2);
        let a = c.profile().active_on_device.expect("session 2's ACTIVE");
        assert_eq!(a.host_id, Some("a0".repeat(16)));
        assert_eq!(a.source, "cache");
        // an ACTIVE of the session that ended goes with it
        c.on_unlinked();
        c.on_active(cache(1), Some(2));
        c.on_unlinked();
        c.on_linked(3);
        assert!(c.profile().active_on_device.is_none());
    }
}
