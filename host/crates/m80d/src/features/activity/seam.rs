//! Recording entries: the service seam of the activity feature (`docs/contracts/gaps1/README.md`
//! "Row 4", "Seam: recording entries"). Owner: gaps1-activity-host; emitters: gaps1-power-host
//! (kind `display`), gaps1-files-host (`transfer`), the activity lane's own emitters in the profile
//! and settings_device features (`profile_sync`, `keyboard_setting`), the activity feature itself
//! (`link`), lifecycle (`problem`) and deck-host (`deck_run`). Kinds are allocated in the contract's
//! "Activity kinds" table.
//!
//! A feature claims its kinds from its `start` ([`activity`] → [`ActivityLog::register`]) and records
//! through the returned [`ActivitySink`]. With no activity feature in the service (`activity(h)` is
//! None, e.g. under `WithoutFeatures(["activity"])`) it records nothing and works as before.
//!
//! The history ([`ActivityLog`], one per service):
//!
//! * **Entries** are stamped with `id` (strictly increasing, kept across restarts with the file) and
//!   `t_ms` (the service's wall clock); `title` is cut to 64 bytes and `detail` to 128 at a character
//!   boundary (one line each: control characters become spaces; an empty title becomes the kind), and
//!   `data` is kept only as a JSON object of at most 1024 bytes serialised (anything else is null).
//! * **Bounds**: at most 200 entries (the oldest go first) and none older than 30 days (dropped when
//!   the history is loaded and every hour, by the feature's task), in memory and on disk alike.
//! * **`record` never blocks**: it adds the entry under a lock, sends the `activity` notification
//!   (in id order, before the entry reaches the disk) and wakes the feature's writer; the file is
//!   written by that task ([`super::store`]), never on the caller's.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::activity::Entry;
use tokio::sync::{broadcast, Notify};

/// One entry a feature adds; the log stamps `id` and `t_ms`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEntry {
    /// A kind this feature registered.
    pub kind: &'static str,
    /// For people; cut to 64 bytes at a character boundary.
    pub title: String,
    /// For people, may be empty; cut to 128 bytes.
    pub detail: String,
    /// The kind's facts: a JSON object of at most 1024 bytes serialised (anything else is stored as null).
    pub data: Option<serde_json::Value>,
}

/// Where a feature records its entries. Never blocks, never fails.
pub trait ActivitySink: Send + Sync + std::fmt::Debug + 'static {
    /// Adds `entry` now. An entry of a kind this sink was not registered for is dropped (logged at warn).
    fn record(&self, entry: NewEntry);
}

/// Why [`ActivityLog::register`] refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ActivityError(pub String);

/// At most this many entries are kept (the oldest go first).
pub const MAX_ENTRIES: usize = 200;
/// Entries older than this are dropped (at load and every hour).
pub const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
/// `title` bytes.
pub const TITLE_MAX: usize = 64;
/// `detail` bytes.
pub const DETAIL_MAX: usize = 128;
/// `data` bytes, serialised.
pub const DATA_MAX: usize = 1024;
/// Notifications a slow subscriber may fall behind before it skips ahead.
const NOTES: usize = 256;

/// The service's wall clock, Unix ms (injectable for tests of the 30-day bound).
pub(crate) type WallClock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The history.
#[derive(Debug, Default)]
pub(crate) struct History {
    /// The id the next entry gets.
    pub next_id: u64,
    /// Oldest first.
    pub entries: VecDeque<Entry>,
    /// Changed since the file was last written.
    pub dirty: bool,
}

struct Inner {
    /// kind → the feature that claimed it.
    claimed: Mutex<BTreeMap<&'static str, &'static str>>,
    history: Mutex<History>,
    /// One `activity` notification per added entry.
    notes: broadcast::Sender<Entry>,
    /// Wakes the writer (the feature's task) after a change.
    wake: Notify,
    /// `<data dir>/activity.json`; None: kept in memory only.
    path: Option<PathBuf>,
    wall: WallClock,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `[a-z][a-z0-9_]{0,23}`.
fn valid_kind(kind: &str) -> bool {
    let b = kind.as_bytes();
    !b.is_empty()
        && b.len() <= 24
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// `s` cut to at most `max` bytes at a character boundary.
pub(crate) fn cut(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut i = max;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
    }
    s
}

/// One line: every control character (line breaks, tabs, ...) becomes a space.
fn one_line(s: String) -> String {
    if s.chars().any(char::is_control) {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    } else {
        s
    }
}

/// A JSON object of at most [`DATA_MAX`] bytes serialised; anything else is null.
pub(crate) fn checked_data(data: Option<serde_json::Value>) -> Option<serde_json::Value> {
    data.filter(|v| v.is_object() && serde_json::to_vec(v).is_ok_and(|b| b.len() <= DATA_MAX))
}

/// `title` within the bounds: one line, 1–64 bytes (an empty one becomes `kind`).
pub(crate) fn checked_title(title: String, kind: &str) -> String {
    let t = cut(one_line(title), TITLE_MAX);
    if t.is_empty() {
        cut(kind.to_owned(), TITLE_MAX)
    } else {
        t
    }
}

/// `detail` within the bounds: one line, 0–128 bytes.
pub(crate) fn checked_detail(detail: String) -> String {
    cut(one_line(detail), DETAIL_MAX)
}

/// The service's wall clock, Unix ms.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Drops what the bounds do not keep: entries recorded more than [`MAX_AGE`] before `now_ms`, then all but
/// the newest [`MAX_ENTRIES`]. True if anything was dropped.
pub(crate) fn apply_bounds(entries: &mut VecDeque<Entry>, now_ms: u64) -> bool {
    let before = entries.len();
    let cutoff = now_ms.saturating_sub(MAX_AGE.as_millis() as u64);
    entries.retain(|e| e.t_ms >= cutoff);
    while entries.len() > MAX_ENTRIES {
        entries.pop_front();
    }
    entries.len() != before
}

impl Inner {
    fn push(&self, e: NewEntry) {
        let mut h = lock(&self.history);
        let id = h.next_id;
        h.next_id += 1;
        let entry = Entry {
            id,
            t_ms: (self.wall)(),
            kind: e.kind.to_owned(),
            title: checked_title(e.title, e.kind),
            detail: checked_detail(e.detail),
            data: checked_data(e.data),
        };
        h.entries.push_back(entry.clone());
        while h.entries.len() > MAX_ENTRIES {
            h.entries.pop_front();
        }
        h.dirty = true;
        // Under the lock, so notifications go out in id order.
        let _ = self.notes.send(entry);
        drop(h);
        self.wake.notify_one();
    }
}

/// The history, owned by the activity feature.
pub struct ActivityLog {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for ActivityLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActivityLog")
            .field("kinds", &lock(&self.inner.claimed).keys().collect::<Vec<_>>())
            .field("entries", &lock(&self.inner.history).entries.len())
            .field("path", &self.inner.path)
            .finish()
    }
}

/// The sink [`ActivityLog::register`] returns: records the kinds it was registered for.
struct Sink {
    feature: &'static str,
    kinds: Vec<&'static str>,
    log: Arc<Inner>,
}

impl std::fmt::Debug for Sink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sink")
            .field("feature", &self.feature)
            .field("kinds", &self.kinds)
            .finish()
    }
}

impl ActivitySink for Sink {
    fn record(&self, entry: NewEntry) {
        if !self.kinds.contains(&entry.kind) {
            tracing::warn!(
                feature = self.feature,
                kind = entry.kind,
                "activity: an entry of a kind this feature did not register is dropped"
            );
            return;
        }
        self.log.push(entry);
    }
}

impl ActivityLog {
    /// An empty history kept in memory only (unit tests).
    #[cfg(test)]
    pub(crate) fn new() -> ActivityLog {
        ActivityLog::with(None, History::default(), Arc::new(now_ms))
    }

    /// The history of a service: `history` as loaded from `path` (None: memory only), stamped with `wall`.
    pub(crate) fn with(path: Option<PathBuf>, mut history: History, wall: WallClock) -> ActivityLog {
        history.next_id = history.next_id.max(1);
        ActivityLog {
            inner: Arc::new(Inner {
                claimed: Mutex::new(BTreeMap::new()),
                history: Mutex::new(history),
                notes: broadcast::channel(NOTES).0,
                wake: Notify::new(),
                path,
                wall,
            }),
        }
    }

    /// Claims `kinds` (`[a-z][a-z0-9_]{0,23}`, allocated in "Activity kinds") for `feature` and returns the sink
    /// that records them. Called from the feature's `start`. Err if a kind is invalid or already claimed.
    pub fn register(
        &self,
        feature: &'static str,
        kinds: &[&'static str],
    ) -> Result<std::sync::Arc<dyn ActivitySink>, ActivityError> {
        let mut claimed = lock(&self.inner.claimed);
        for (i, k) in kinds.iter().enumerate() {
            if !valid_kind(k) {
                return Err(ActivityError(format!("invalid activity kind {k:?}")));
            }
            if let Some(owner) = claimed.get(k) {
                return Err(ActivityError(format!(
                    "activity kind {k:?} is already claimed by {owner:?}"
                )));
            }
            if kinds[..i].contains(k) {
                return Err(ActivityError(format!("activity kind {k:?} is listed twice")));
            }
        }
        for k in kinds {
            claimed.insert(k, feature);
        }
        Ok(Arc::new(Sink {
            feature,
            kinds: kinds.to_vec(),
            log: self.inner.clone(),
        }))
    }

    /// The newest `limit` entries, newest first (`activity.recent` without `kinds`; tests read it).
    pub fn recent(&self, limit: usize) -> Vec<m80_ipc::api::activity::Entry> {
        self.recent_of(limit, None)
    }

    /// The newest `limit` entries of `kinds` (None: every kind), newest first (`activity.recent`).
    pub(crate) fn recent_of(&self, limit: usize, kinds: Option<&[String]>) -> Vec<Entry> {
        lock(&self.inner.history)
            .entries
            .iter()
            .rev()
            .filter(|e| kinds.is_none_or(|k| k.contains(&e.kind)))
            .take(limit)
            .cloned()
            .collect()
    }

    /// Every entry added from now on (the `activity` notifications), in id order.
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Entry> {
        self.inner.notes.subscribe()
    }

    /// Where the history is kept (None: in memory only).
    pub(crate) fn path(&self) -> Option<&std::path::Path> {
        self.inner.path.as_deref()
    }

    /// Resolves once something changed since it last resolved (a change while nobody waits is kept).
    pub(crate) async fn changed(&self) {
        self.inner.wake.notified().await;
    }

    /// The file's content when anything changed since the last call (clearing the mark), else None.
    pub(crate) fn take_unwritten(&self) -> Option<Vec<u8>> {
        let mut h = lock(&self.inner.history);
        if !h.dirty {
            return None;
        }
        h.dirty = false;
        Some(super::store::encode(h.next_id, &h.entries))
    }

    /// A write of what [`take_unwritten`](Self::take_unwritten) returned failed: it is written again later.
    pub(crate) fn mark_unwritten(&self) {
        lock(&self.inner.history).dirty = true;
    }

    /// Drops the entries the 30-day and 200-entry bounds no longer keep; true if any was dropped (then the
    /// file is due).
    pub(crate) fn prune(&self) -> bool {
        let now = (self.inner.wall)();
        let mut h = lock(&self.inner.history);
        let dropped = apply_bounds(&mut h.entries, now);
        if dropped {
            h.dirty = true;
        }
        dropped
    }
}

/// The activity feature's history, or None if that feature is not part of this service.
pub fn activity(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<ActivityLog>> {
    h.feature::<super::ActivityFeature>().map(|f| f.log.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn entry(kind: &'static str, title: &str) -> NewEntry {
        NewEntry {
            kind,
            title: title.into(),
            detail: String::new(),
            data: None,
        }
    }

    #[test]
    fn register_claims_valid_free_kinds_only() {
        let log = ActivityLog::new();
        assert!(log.register("power", &["display"]).is_ok());
        assert!(log.register("files", &["display"]).is_err(), "taken");
        for bad in ["", "Display", "1st", "with-dash", "a234567890123456789012345"] {
            assert!(log.register("x", &[bad]).is_err(), "{bad:?}");
        }
        assert!(log.register("x", &["one", "one"]).is_err(), "listed twice");
        // nothing of a refused list is claimed
        assert!(log.register("files", &["transfer", "Bad"]).is_err());
        assert!(log.register("files", &["transfer"]).is_ok());
        assert!(log.register("deck", &["a23456789012345678901234"]).is_ok(), "24 bytes");
    }

    #[test]
    fn entries_are_stamped_and_read_newest_first() {
        let log = ActivityLog::new();
        let sink = log.register("files", &["transfer"]).unwrap();
        sink.record(entry("transfer", "one"));
        sink.record(entry("transfer", "two"));
        sink.record(entry("display", "not this sink's kind"));
        let r = log.recent(10);
        assert_eq!(
            r.iter().map(|e| (e.id, e.title.as_str())).collect::<Vec<_>>(),
            [(2, "two"), (1, "one")]
        );
        assert!(r.iter().all(|e| e.kind == "transfer" && e.t_ms > 0));
        assert_eq!(log.recent(1).len(), 1);
        assert!(log.recent(0).is_empty());
    }

    #[test]
    fn the_newest_200_are_kept() {
        let log = ActivityLog::new();
        let sink = log.register("files", &["transfer"]).unwrap();
        for i in 0..201 {
            sink.record(entry("transfer", &format!("{i}")));
        }
        let r = log.recent(500);
        assert_eq!(r.len(), 200);
        assert_eq!((r[0].id, r[199].id), (201, 2));
    }

    #[test]
    fn texts_are_cut_and_data_checked() {
        let log = ActivityLog::new();
        let sink = log.register("files", &["transfer"]).unwrap();
        sink.record(NewEntry {
            kind: "transfer",
            title: format!("{}é", "x".repeat(63)),
            detail: "y".repeat(200),
            data: Some(json!({"bytes": 1})),
        });
        sink.record(NewEntry {
            kind: "transfer",
            title: "t".into(),
            detail: String::new(),
            data: Some(json!([1, 2])),
        });
        sink.record(NewEntry {
            kind: "transfer",
            title: "t".into(),
            detail: String::new(),
            data: Some(json!({ "big": "z".repeat(1100) })),
        });
        let r = log.recent(3);
        assert_eq!(r[2].title, "x".repeat(63));
        assert_eq!(r[2].detail.len(), 128);
        assert_eq!(r[2].data, Some(json!({"bytes": 1})));
        assert_eq!((r[1].data.as_ref(), r[0].data.as_ref()), (None, None));
    }

    #[test]
    fn texts_are_one_line_and_a_title_is_never_empty() {
        let log = ActivityLog::new();
        let sink = log.register("link", &["link"]).unwrap();
        sink.record(NewEntry {
            kind: "link",
            title: String::new(),
            detail: "line one\nline two\tend".into(),
            data: None,
        });
        let r = &log.recent(1)[0];
        assert_eq!(r.title, "link");
        assert_eq!(r.detail, "line one line two end");
        // a cut never splits a character: 127 ASCII bytes and a 2-byte character → 127 bytes
        assert_eq!(cut(format!("{}é", "d".repeat(127)), DETAIL_MAX).len(), 127);
        // exactly 1024 bytes of data are kept, 1025 are not
        let pad = |n: usize| json!({ "s": "z".repeat(n - 8) }); // {"s":""} is 8 bytes
        assert_eq!(serde_json::to_vec(&pad(1024)).unwrap().len(), 1024);
        assert!(checked_data(Some(pad(1024))).is_some());
        assert!(checked_data(Some(pad(1025))).is_none());
        assert!(checked_data(Some(json!("text"))).is_none());
        assert!(checked_data(Some(json!(null))).is_none());
    }

    #[test]
    fn recent_of_filters_by_kind() {
        let log = ActivityLog::new();
        let a = log.register("a", &["one", "two"]).unwrap();
        a.record(entry("one", "1"));
        a.record(entry("two", "2"));
        a.record(entry("one", "3"));
        let titles = |v: Vec<Entry>| v.into_iter().map(|e| e.title).collect::<Vec<_>>();
        assert_eq!(titles(log.recent_of(10, Some(&["one".into()]))), ["3", "1"]);
        assert_eq!(titles(log.recent_of(1, Some(&["one".into()]))), ["3"]);
        assert_eq!(
            titles(log.recent_of(10, Some(&["two".into(), "one".into()]))),
            ["3", "2", "1"]
        );
        assert!(log.recent_of(10, Some(&["unknown".into()])).is_empty());
        assert!(log.recent_of(10, Some(&[])).is_empty());
        assert_eq!(titles(log.recent_of(10, None)), ["3", "2", "1"]);
    }

    #[test]
    fn bounds_drop_old_entries_then_the_oldest_beyond_200() {
        let day = 24 * 3600 * 1000u64;
        let now = 100 * day;
        let e = |id: u64, t_ms: u64| Entry {
            id,
            t_ms,
            kind: "link".into(),
            title: "t".into(),
            detail: String::new(),
            data: None,
        };
        let mut v: VecDeque<Entry> = [e(1, now - 31 * day), e(2, now - 30 * day), e(3, now)]
            .into_iter()
            .collect();
        assert!(apply_bounds(&mut v, now));
        assert_eq!(
            v.iter().map(|e| e.id).collect::<Vec<_>>(),
            [2, 3],
            "30 days exactly stays"
        );
        assert!(!apply_bounds(&mut v, now), "nothing more to drop");
        let mut many: VecDeque<Entry> = (1..=205).map(|i| e(i, now)).collect();
        assert!(apply_bounds(&mut many, now));
        assert_eq!((many.len(), many[0].id), (200, 6));
    }

    #[test]
    fn prune_uses_the_wall_clock_and_marks_the_file_due() {
        let day = 24 * 3600 * 1000u64;
        let clock = Arc::new(AtomicU64::new(10 * day));
        let c = clock.clone();
        let log = ActivityLog::with(
            None,
            History::default(),
            Arc::new(move || c.load(Ordering::SeqCst)),
        );
        let sink = log.register("link", &["link"]).unwrap();
        sink.record(entry("link", "old"));
        clock.store(20 * day, Ordering::SeqCst);
        sink.record(entry("link", "new"));
        assert!(log.take_unwritten().is_some());
        assert!(log.take_unwritten().is_none(), "written once");
        assert!(!log.prune(), "both within 30 days");
        clock.store(41 * day, Ordering::SeqCst);
        assert!(log.prune());
        assert_eq!(
            log.recent(10)
                .iter()
                .map(|e| e.title.as_str())
                .collect::<Vec<_>>(),
            ["new"]
        );
        assert!(log.take_unwritten().is_some(), "the drop is written");
    }

    #[test]
    fn ids_continue_from_the_loaded_history() {
        let log = ActivityLog::with(
            None,
            History {
                next_id: 42,
                entries: VecDeque::new(),
                dirty: false,
            },
            Arc::new(now_ms),
        );
        let sink = log.register("link", &["link"]).unwrap();
        sink.record(entry("link", "x"));
        assert_eq!(log.recent(1)[0].id, 42);
    }

    #[test]
    fn notifications_follow_the_ids() {
        let log = ActivityLog::new();
        let mut rx = log.subscribe();
        let sink = log.register("link", &["link"]).unwrap();
        for i in 0..5 {
            sink.record(entry("link", &format!("{i}")));
        }
        let ids: Vec<u64> = (0..5).map(|_| rx.try_recv().unwrap().id).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5]);
        assert!(rx.try_recv().is_err());
    }
}
