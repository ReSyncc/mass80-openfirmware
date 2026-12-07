//! activity — one bounded history of things that happened (`docs/contracts/gaps1/README.md` "Row 4",
//! IPC `host/docs/ipc/activity.md`). No device side.
//!
//! * The feature owns the [`ActivityLog`] that other features record into through the seam ([`seam`]:
//!   [`activity`] → [`ActivityLog::register`] → [`ActivitySink::record`]). It records the kind `link` itself:
//!   "Keyboard connected" on every new device session ([`Feature::on_linked`]) and "Keyboard disconnected"
//!   when it ends ([`Feature::on_unlinked`]).
//! * IPC: `activity.recent {"limit"?, "kinds"?}` → `{"entries"}`, newest first; the topic `activity`, one
//!   notification per added entry (nothing on subscribe).
//! * Storage ([`store`]): `<data dir>/activity.json` (the data directory is `m80_ipc::paths::data_dir()`
//!   unless a test inserts [`ActivityDataDir`] into `ServiceOptions::extensions`), read when the feature is
//!   built (the 30-day bound applied then) and written by the feature's task: at most once every
//!   [`WRITE_EVERY`] while entries are added, after the hourly bound ([`PRUNE_EVERY`]) dropped something, and
//!   at shutdown.
//!
//! Nothing here clears the history (no method does in this pass).

pub mod seam;
pub mod store;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use m80_ipc::api::activity::{self as api, method, notify, RecentResult};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::LinkInfo;
use serde_json::{json, Value};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::feature::{
    forward, method_not_found, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, NotifySink,
    RpcResult,
};
use crate::service::ServiceHandle;
use seam::{History, WallClock};

pub use seam::{activity, ActivityError, ActivityLog, ActivitySink, NewEntry};

/// No `[activity]` config section.
pub const CONFIG: Option<ConfigSection> = None;

/// The directory `activity.json` is kept in (default `m80_ipc::paths::data_dir()`); tests insert one into
/// `ServiceOptions::extensions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityDataDir(pub PathBuf);

/// While entries are added, the file is written at most this often.
pub const WRITE_EVERY: Duration = Duration::from_secs(2);
/// The 30-day bound is applied this often (and when the history is loaded).
pub const PRUNE_EVERY: Duration = Duration::from_secs(3600);

/// The kind this feature records.
const KIND_LINK: &str = "link";

/// Builds the feature: the history as the file holds it.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let dir = init
        .extensions
        .take::<ActivityDataDir>()
        .map_or_else(m80_ipc::paths::data_dir, |d| d.0);
    Arc::new(ActivityFeature::open(
        dir.join(store::FILE_NAME),
        Arc::new(seam::now_ms),
    ))
}

/// The activity feature.
#[derive(Debug)]
pub struct ActivityFeature {
    /// The history ([`activity`]).
    log: Arc<ActivityLog>,
    /// The sink of the kind `link` (claimed by this feature).
    link: Option<Arc<dyn ActivitySink>>,
    /// The generation of the session in progress (for "Keyboard disconnected").
    session: Mutex<Option<u64>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `-32602` naming the offending param in `data.key`.
fn invalid(key: &str, msg: &str) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, msg).with_data(json!({ "key": key }))
}

/// `activity.recent`'s params: the limit (default 50) and the kinds (None: every kind).
fn recent_params(p: Option<Value>) -> Result<(usize, Option<Vec<String>>), ErrorObject> {
    let o = match p {
        None | Some(Value::Null) => serde_json::Map::new(),
        Some(Value::Object(o)) => o,
        Some(_) => {
            return Err(ErrorObject::new(
                code::INVALID_PARAMS,
                "params must be an object",
            ))
        }
    };
    let limit = match o.get("limit") {
        None | Some(Value::Null) => api::LIMIT_DEFAULT,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=api::LIMIT_MAX as u64).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| invalid("limit", "limit must be an integer from 1 to 200"))?,
    };
    let kinds = match o.get("kinds") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => Some(
            a.iter()
                .map(|k| k.as_str().map(str::to_owned))
                .collect::<Option<Vec<String>>>()
                .ok_or_else(|| invalid("kinds", "kinds must be an array of text"))?,
        ),
        Some(_) => return Err(invalid("kinds", "kinds must be an array of text")),
    };
    Ok((limit, kinds))
}

/// "USB" for the serial endpoints (`auto`, `serial://`), else the endpoint as the connector describes it.
fn transport_words(endpoint: &str) -> &str {
    if endpoint.starts_with("auto") || endpoint.starts_with("serial://") {
        "USB"
    } else {
        endpoint
    }
}

/// The `link` entry of a new session.
fn linked_entry(info: &LinkInfo) -> NewEntry {
    let d = &info.device;
    NewEntry {
        kind: KIND_LINK,
        title: "Keyboard connected".into(),
        detail: format!(
            "{} · {} {}",
            transport_words(&info.endpoint),
            d.fw,
            d.fw_ver
        ),
        data: Some(json!({
            "event": "linked",
            "generation": info.generation,
            "device_id": m80_proto::to_hex(&d.device_id),
            "fw": d.fw,
            "fw_ver": d.fw_ver,
        })),
    }
}

/// The `link` entry of a session that ended; `last_error` the link's, if it has one.
fn unlinked_entry(generation: u64, last_error: Option<String>) -> NewEntry {
    NewEntry {
        kind: KIND_LINK,
        title: "Keyboard disconnected".into(),
        detail: last_error.unwrap_or_default(),
        data: Some(json!({"event": "unlinked", "generation": generation})),
    }
}

impl ActivityFeature {
    /// The feature with the history at `path`, stamped with `wall`.
    fn open(path: PathBuf, wall: WallClock) -> ActivityFeature {
        let history = match store::load(&path, wall()) {
            store::Loaded::Read(h) => {
                tracing::info!(entries = h.entries.len(), next_id = h.next_id, "activity: history loaded");
                h
            }
            store::Loaded::Missing => {
                tracing::info!("activity: no history yet");
                History::default()
            }
            store::Loaded::Unusable(why) => {
                tracing::warn!(file = %path.display(), %why,
                    "activity: the history file is not usable; starting empty (it is replaced at the next write)");
                History::default()
            }
        };
        let log = Arc::new(ActivityLog::with(Some(path), history, wall));
        let link = log
            .register("activity", &[KIND_LINK])
            .inspect_err(|e| tracing::warn!(error = %e, "activity: link entries are not recorded"))
            .ok();
        ActivityFeature {
            log,
            link,
            session: Mutex::new(None),
        }
    }

    /// Where the history is kept (`<data dir>/activity.json`).
    pub fn file_path(&self) -> Option<&Path> {
        self.log.path()
    }
}

/// Writes what is unwritten, if anything; true if it wrote. A failed write is logged once (until a write
/// succeeds) and retried with the next one.
async fn write_now(log: &ActivityLog, path: &Path, failing: &mut bool) -> bool {
    let Some(data) = log.take_unwritten() else {
        return false;
    };
    let p = path.to_path_buf();
    let r = tokio::task::spawn_blocking(move || store::write(&p, &data))
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e.to_string())));
    match r {
        Ok(()) => {
            if std::mem::take(failing) {
                tracing::info!(file = %path.display(), "activity: history written again");
            }
        }
        Err(e) => {
            log.mark_unwritten();
            if !std::mem::replace(failing, true) {
                tracing::warn!(file = %path.display(), error = %e, "activity: the history could not be written");
            }
        }
    }
    true
}

/// The feature's task: writes the file after changes (at most every [`WRITE_EVERY`]), applies the bounds
/// every [`PRUNE_EVERY`], and writes what is left at shutdown.
async fn writer(log: Arc<ActivityLog>, shutdown: CancellationToken) {
    let Some(path) = log.path().map(Path::to_path_buf) else {
        return;
    };
    let mut prune = tokio::time::interval_at(Instant::now() + PRUNE_EVERY, PRUNE_EVERY);
    prune.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last: Option<Instant> = None;
    let mut failing = false;
    // What loading dropped (entries older than 30 days) leaves the disk at once.
    if write_now(&log, &path, &mut failing).await {
        last = Some(Instant::now());
    }
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = log.changed() => {}
            _ = prune.tick() => {
                if !log.prune() {
                    continue;
                }
                tracing::debug!("activity: entries older than 30 days dropped");
            }
        }
        if let Some(t) = last {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                _ = tokio::time::sleep_until(t + WRITE_EVERY) => {}
            }
        }
        if write_now(&log, &path, &mut failing).await {
            last = Some(Instant::now());
        }
    }
    write_now(&log, &path, &mut failing).await;
}

impl Feature for ActivityFeature {
    fn name(&self) -> &'static str {
        "activity"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        Some(tokio::spawn(writer(self.log.clone(), h.shutdown_token())))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        *lock(&self.session) = Some(info.generation);
        if let Some(sink) = &self.link {
            sink.record(linked_entry(info));
        }
    }

    fn on_unlinked(&self, h: &ServiceHandle) {
        let Some(generation) = lock(&self.session).take() else {
            return;
        };
        if let Some(sink) = &self.link {
            sink.record(unlinked_entry(generation, h.link_status().last_error));
        }
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::ACTIVITY_RECENT]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::ACTIVITY_RECENT => {
                    let (limit, kinds) = recent_params(p)?;
                    to_json(RecentResult {
                        entries: self.log.recent_of(limit, kinds.as_deref()),
                    })
                }
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        // Nothing on subscribe: a client reads `activity.recent` first and merges by `id`.
        Some(forward(self.log.subscribe(), notify::ACTIVITY, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn params_defaults_and_errors() {
        assert_eq!(recent_params(None).unwrap(), (50, None));
        assert_eq!(recent_params(Some(json!({}))).unwrap(), (50, None));
        assert_eq!(
            recent_params(Some(json!({"limit": 200, "kinds": ["link"]}))).unwrap(),
            (200, Some(vec!["link".to_string()]))
        );
        assert_eq!(
            recent_params(Some(json!({"limit": null, "kinds": null}))).unwrap(),
            (50, None)
        );
        for (p, key) in [
            (json!({"limit": 0}), "limit"),
            (json!({"limit": 201}), "limit"),
            (json!({"limit": -1}), "limit"),
            (json!({"limit": 1.5}), "limit"),
            (json!({"limit": "5"}), "limit"),
            (json!({"kinds": "link"}), "kinds"),
            (json!({"kinds": ["link", 3]}), "kinds"),
        ] {
            let e = recent_params(Some(p.clone())).unwrap_err();
            assert_eq!(e.code, code::INVALID_PARAMS, "{p}");
            assert_eq!(e.data, Some(json!({"key": key})), "{p}");
        }
        assert_eq!(
            recent_params(Some(json!([1]))).unwrap_err().code,
            code::INVALID_PARAMS
        );
    }

    #[test]
    fn transport_words_name_usb_for_serial_endpoints() {
        assert_eq!(transport_words("auto (usb 303a:4001 \"m80 open firmware\")"), "USB");
        assert_eq!(transport_words("serial:///dev/cu.usbmodem1101"), "USB");
        assert_eq!(transport_words("tcp://127.0.0.1:5555"), "tcp://127.0.0.1:5555");
    }

    /// The hourly bound drops entries that grew older than 30 days and writes the file (paused clock; the
    /// wall clock is the test's).
    #[tokio::test(start_paused = true)]
    async fn the_hourly_bound_drops_old_entries_and_writes_the_file() {
        let day = 24 * 3600 * 1000u64;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(store::FILE_NAME);
        let clock = Arc::new(AtomicU64::new(100 * day));
        let c = clock.clone();
        let f = ActivityFeature::open(path.clone(), Arc::new(move || c.load(Ordering::SeqCst)));
        let sink = f.log.register("files", &["transfer"]).unwrap();
        sink.record(NewEntry {
            kind: "transfer",
            title: "old".into(),
            detail: String::new(),
            data: None,
        });
        let stop = CancellationToken::new();
        let task = tokio::spawn(writer(f.log.clone(), stop.clone()));
        // the first write follows the change
        tokio::time::sleep(Duration::from_millis(10)).await;
        let read = |p: &Path| -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() };
        assert_eq!(read(&path)["entries"].as_array().unwrap().len(), 1);
        // 31 days later by the wall clock: the next hourly pass drops it and writes the file
        clock.store(131 * day, Ordering::SeqCst);
        tokio::time::sleep(PRUNE_EVERY + Duration::from_secs(1)).await;
        assert!(f.log.recent(10).is_empty());
        assert_eq!(read(&path)["entries"], json!([]));
        assert_eq!(read(&path)["next_id"], json!(2), "ids go on");
        stop.cancel();
        task.await.unwrap();
    }

    /// Writes are at most every 2 s while entries are added; what is left is written at shutdown.
    #[tokio::test(start_paused = true)]
    async fn writes_are_rate_limited_and_the_rest_is_written_at_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(store::FILE_NAME);
        let f = ActivityFeature::open(path.clone(), Arc::new(seam::now_ms));
        let sink = f.log.register("files", &["transfer"]).unwrap();
        let add = |t: &str| {
            sink.record(NewEntry {
                kind: "transfer",
                title: t.into(),
                detail: String::new(),
                data: None,
            })
        };
        let count = |p: &Path| -> usize {
            let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
            v["entries"].as_array().unwrap().len()
        };
        let stop = CancellationToken::new();
        let task = tokio::spawn(writer(f.log.clone(), stop.clone()));
        add("1");
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(count(&path), 1, "the first change is written at once");
        add("2");
        tokio::time::sleep(Duration::from_millis(1000)).await;
        assert_eq!(count(&path), 1, "not again within 2 s");
        tokio::time::sleep(Duration::from_millis(1100)).await;
        assert_eq!(count(&path), 2, "written 2 s after the last write");
        add("3");
        tokio::time::sleep(Duration::from_millis(10)).await;
        stop.cancel();
        task.await.unwrap();
        assert_eq!(count(&path), 3, "written at shutdown");
    }
}
