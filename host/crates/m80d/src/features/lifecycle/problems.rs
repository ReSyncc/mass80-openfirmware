//! Reporting problems: the service seam of the core feature `lifecycle`
//! (`docs/contracts/lifecycle/README.md` "Problems", "Seam: reporting problems"). Owner:
//! lifecycle-problems; reporters: the lanes of the contract's "Problem ids" table (each registers in its
//! feature's `start` and keeps the sink; it never sets a problem from its `build`).
//!
//! A problem is a condition, not an event: it is set while the condition holds and cleared when it
//! passes. The registry ([`Problems`], one per service, in memory only):
//!
//! * **Ids** `<area>.<name>` (`ipc.md` §1); an area belongs to the feature that registered it first, an
//!   id to the one sink [`Problems::register`] returned for it.
//! * **Bounds** (`fixtures/problems_bounds.json`): at most 32 problems set at once (a `set` of a
//!   new id beyond that is dropped, logged at warn); `title` 1–64 bytes, `detail` 0–256, an action's
//!   `label` 1–32, each cut at a character boundary.
//! * **Order** (`fixtures/problems_order.json`): `error`, `warning`, `info`; within a severity the newest
//!   `since_ms` first; then `id`.
//! * **Changes**: a `set` of a set id updates severity, title, detail and action and keeps `since_ms`;
//!   an identical `set` changes nothing; a `clear` of an id that is not set does nothing.
//! * **Topic `problems`** ([`forward`]): the whole list at once on subscribe, then after every change,
//!   changes within 100 ms sent as one notification (none when the list ends up as it was).
//! * **Activity** (README "Problems and activity"): an `error` or `warning` problem records an entry of
//!   kind `problem` when it is set (not when it is only updated), at most once per id per 10
//!   minutes, and when it clears if its "set" was recorded; `info` problems are not
//!   recorded; without the activity feature nothing is. The lifecycle feature connects the registry to
//!   the history from its `start` (`connect_activity`, called through `link_problems::start`).
//!
//! Every owner-facing string of the registry and of the link reporter (`link_problems.rs`) is in
//! `texts`, one table: a wording change is an edit of that module only.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::service::{
    notify, ActionKind, Problem, ProblemAction, ProblemsNotification, Severity,
};
use serde_json::json;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::feature::notification_line;
use crate::features::activity::{activity, ActivitySink, NewEntry};

/// One problem a feature sets; the registry stamps `since_ms` and `feature` (the id's area).
#[derive(Debug, Clone, PartialEq)]
pub struct NewProblem {
    /// An id this sink was registered for.
    pub id: &'static str,
    pub severity: m80_ipc::api::service::Severity,
    /// Cut to 64 bytes at a character boundary.
    pub title: String,
    /// Cut to 256 bytes; may be empty.
    pub detail: String,
    pub action: Option<m80_ipc::api::service::ProblemAction>,
}

/// Where a feature sets and clears its problems. Never blocks, never fails; callable from any task, including the
/// controller (`on_event`, `on_linked`, `on_unlinked`).
pub trait ProblemSink: Send + Sync + std::fmt::Debug + 'static {
    /// Sets or updates `p.id`. An id this sink was not registered for is dropped (logged at warn).
    fn set(&self, p: NewProblem);
    /// Clears `id` (nothing when it is not set).
    fn clear(&self, id: &'static str);
}

/// Why [`Problems::register`] refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ProblemError(pub String);

/// At most this many problems are set at once.
const MAX_SET: usize = 32;
/// `title` bytes.
const TITLE_MAX: usize = 64;
/// `detail` bytes.
const DETAIL_MAX: usize = 256;
/// An action's `label` bytes.
const LABEL_MAX: usize = 32;
/// Changes within this window are sent as one `problems` notification.
const COALESCE: Duration = Duration::from_millis(100);
/// The activity kind of problems (gaps1 "Activity kinds", owner `lifecycle`).
const ACTIVITY_KIND: &str = "problem";
/// At most one "set" activity entry per id within this time.
const ACTIVITY_SET_EVERY: Duration = Duration::from_secs(10 * 60);
/// An activity entry's `title` and `detail` bytes (the activity seam's own limits).
const ACTIVITY_TITLE_MAX: usize = 64;
const ACTIVITY_DETAIL_MAX: usize = 128;

#[derive(Debug, Default)]
struct Claims {
    /// id → the feature that claimed it.
    ids: BTreeMap<&'static str, &'static str>,
    /// area → the feature it belongs to (the first `register` of an area claims it).
    areas: BTreeMap<&'static str, &'static str>,
}

/// A problem set now.
#[derive(Debug)]
struct Current {
    problem: Problem,
    /// Its "set" was recorded in the activity history (so its clear is recorded too).
    recorded: bool,
}

#[derive(Debug, Default)]
struct State {
    /// The problems set now, by id.
    set: BTreeMap<&'static str, Current>,
    /// When a "set" activity entry was last recorded, per id (`ACTIVITY_SET_EVERY`).
    recorded_at: BTreeMap<&'static str, Instant>,
    /// The sink of the activity kind `problem`, once connected (None: no activity feature, or not yet).
    /// Entries are recorded while this state is locked (the activity seam never blocks), so they come in the
    /// order of the changes.
    activity: Option<Arc<dyn ActivitySink>>,
}

/// The wall clock `since_ms` is stamped from (tests set their own).
type WallClock = Arc<dyn Fn() -> u64 + Send + Sync>;

struct Inner {
    claims: Mutex<Claims>,
    state: Mutex<State>,
    changes: watch::Sender<u64>,
    wall: WallClock,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("set", &lock(&self.state).set.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `[a-z][a-z0-9_]{0,max-1}`.
fn valid_part(s: &str, max: usize) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= max
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// The area of `<area>.<name>` (`ipc.md` §1: area up to 16, name up to 32 bytes), or None if invalid.
fn area_of(id: &'static str) -> Option<&'static str> {
    let (area, name) = id.split_once('.')?;
    (valid_part(area, 16) && valid_part(name, 32)).then_some(area)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `s` cut to at most `max` bytes at a character boundary.
fn cut(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut i = max;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
    }
    s
}

/// Sorts `v` in the order of "Problems": `error`, `warning`, `info`; within a severity the newest `since_ms` first;
/// then `id`.
fn sort(v: &mut [Problem]) {
    v.sort_by(|a, b| {
        (a.severity, Reverse(a.since_ms), &a.id).cmp(&(b.severity, Reverse(b.since_ms), &b.id))
    });
}

/// `error` and `warning` problems are recorded in the activity history; `info` ones are not.
fn recorded_kind(s: Severity) -> bool {
    matches!(s, Severity::Error | Severity::Warning)
}

fn activity_data(event: &str, p: &Problem) -> serde_json::Value {
    json!({"event": event, "id": p.id, "severity": p.severity, "feature": p.feature})
}

/// The activity entry of a problem that was set.
fn set_entry(p: &Problem) -> NewEntry {
    NewEntry {
        kind: ACTIVITY_KIND,
        title: cut(p.title.clone(), ACTIVITY_TITLE_MAX),
        detail: cut(p.detail.clone(), ACTIVITY_DETAIL_MAX),
        data: Some(activity_data("set", p)),
    }
}

/// The activity entry of a problem that cleared: its own title, the detail "Resolved".
fn cleared_entry(p: &Problem) -> NewEntry {
    NewEntry {
        kind: ACTIVITY_KIND,
        title: cut(p.title.clone(), ACTIVITY_TITLE_MAX),
        detail: texts::RESOLVED.into(),
        data: Some(activity_data("cleared", p)),
    }
}

/// The action with its label cut; a `call` outside the problem's own area is kept (the app refuses it) but logged.
fn checked_action(id: &str, area: &str, mut a: ProblemAction) -> ProblemAction {
    a.label = cut(a.label, LABEL_MAX);
    if a.label.is_empty() {
        tracing::warn!(id, "problems: an action without a label");
    }
    if a.kind == ActionKind::Call
        && !a
            .target
            .strip_prefix(area)
            .is_some_and(|rest| rest.starts_with('.'))
    {
        tracing::warn!(
            id,
            target = %a.target,
            "problems: a `call` action outside the problem's own area (the app does not send it)"
        );
    }
    a
}

impl Inner {
    fn changed(&self) {
        self.changes.send_modify(|v| *v += 1);
    }

    fn set(&self, id: &'static str, area: &'static str, p: NewProblem) {
        let mut title = cut(p.title, TITLE_MAX);
        if title.is_empty() {
            tracing::warn!(id, "problems: a problem without a title is shown with its id");
            title = id.to_owned();
        }
        let detail = cut(p.detail, DETAIL_MAX);
        let action = p.action.map(|a| checked_action(id, area, a));
        {
            let mut st = lock(&self.state);
            // (since_ms, its set was recorded, newly set)
            let (since_ms, mut recorded, is_new) = match st.set.get(id) {
                Some(old) => {
                    let o = &old.problem;
                    if o.severity == p.severity
                        && o.title == title
                        && o.detail == detail
                        && o.action == action
                    {
                        return;
                    }
                    (o.since_ms, old.recorded, false)
                }
                None if st.set.len() >= MAX_SET => {
                    tracing::warn!(
                        id,
                        "problems: {MAX_SET} problems are set already; this one is dropped"
                    );
                    return;
                }
                None => ((self.wall)(), false, true),
            };
            let problem = Problem {
                id: id.to_owned(),
                severity: p.severity,
                title,
                detail,
                since_ms,
                feature: area.to_owned(),
                action,
            };
            if is_new && recorded_kind(problem.severity) {
                if let Some(sink) = st.activity.clone() {
                    let now = Instant::now();
                    let due = st
                        .recorded_at
                        .get(id)
                        .is_none_or(|t| now.duration_since(*t) >= ACTIVITY_SET_EVERY);
                    if due {
                        st.recorded_at.insert(id, now);
                        recorded = true;
                        // Under the lock, so a clear from another task is recorded after it.
                        sink.record(set_entry(&problem));
                    }
                }
            }
            st.set.insert(id, Current { problem, recorded });
        }
        self.changed();
    }

    fn clear(&self, id: &str) {
        {
            let mut st = lock(&self.state);
            let Some(removed) = st.set.remove(id) else {
                return;
            };
            if let (true, Some(sink)) = (removed.recorded, st.activity.as_ref()) {
                sink.record(cleared_entry(&removed.problem));
            }
        }
        self.changed();
    }

    /// Connects the activity history (once): from now on sets and clears are recorded, and every `error` or
    /// `warning` problem set before now is recorded as set.
    fn connect_activity(&self, sink: Arc<dyn ActivitySink>) {
        let mut st = lock(&self.state);
        if st.activity.is_some() {
            return;
        }
        let now = Instant::now();
        let State {
            set,
            recorded_at,
            activity,
        } = &mut *st;
        for (id, c) in set.iter_mut() {
            if recorded_kind(c.problem.severity) {
                c.recorded = true;
                recorded_at.insert(id, now);
                sink.record(set_entry(&c.problem));
            }
        }
        *activity = Some(sink);
    }
}

/// The service's problems, owned by the core feature `lifecycle`.
pub struct Problems {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Problems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Problems")
            .field("set", &lock(&self.inner.state).set.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// The sink [`Problems::register`] returns: sets the ids it was registered for.
#[derive(Debug)]
struct Sink {
    feature: &'static str,
    /// (id, area)
    ids: Vec<(&'static str, &'static str)>,
    inner: Arc<Inner>,
}

impl ProblemSink for Sink {
    fn set(&self, p: NewProblem) {
        match self.ids.iter().find(|(id, _)| *id == p.id) {
            Some((id, area)) => self.inner.set(id, area, p),
            None => tracing::warn!(
                feature = self.feature,
                id = p.id,
                "problems: a problem this feature did not register is dropped"
            ),
        }
    }

    fn clear(&self, id: &'static str) {
        if self.ids.iter().any(|(i, _)| *i == id) {
            self.inner.clear(id);
        }
    }
}

impl Problems {
    /// An empty list (the lifecycle feature's build).
    pub(crate) fn new() -> Problems {
        Problems::with_wall_clock(Arc::new(now_ms))
    }

    fn with_wall_clock(wall: WallClock) -> Problems {
        let (changes, _) = watch::channel(0);
        Problems {
            inner: Arc::new(Inner {
                claims: Mutex::new(Claims::default()),
                state: Mutex::new(State::default()),
                changes,
                wall,
            }),
        }
    }

    /// Claims `ids` (`<area>.<name>` as `ipc.md` §1, allocated in "Problem ids") for `feature` and returns the sink
    /// that sets them. Called from the feature's `start`. Err if an id is invalid or already claimed, or its area
    /// belongs to another feature.
    pub fn register(
        &self,
        feature: &'static str,
        ids: &[&'static str],
    ) -> Result<std::sync::Arc<dyn ProblemSink>, ProblemError> {
        let mut claims = lock(&self.inner.claims);
        let mut claimed = Vec::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            let area = area_of(id).ok_or_else(|| ProblemError(format!("invalid problem id {id:?}")))?;
            if let Some(owner) = claims.ids.get(id) {
                return Err(ProblemError(format!(
                    "problem id {id:?} is already claimed by {owner:?}"
                )));
            }
            if let Some(owner) = claims.areas.get(area).filter(|o| **o != feature) {
                return Err(ProblemError(format!(
                    "problem area {area:?} belongs to {owner:?}"
                )));
            }
            if ids[..i].contains(id) {
                return Err(ProblemError(format!("problem id {id:?} is listed twice")));
            }
            claimed.push((*id, area));
        }
        for (id, area) in &claimed {
            claims.ids.insert(id, feature);
            claims.areas.entry(area).or_insert(feature);
        }
        Ok(Arc::new(Sink {
            feature,
            ids: claimed,
            inner: self.inner.clone(),
        }))
    }

    /// The problems set now, in the order of "Problems" (`status.problems`; tests read it).
    pub fn list(&self) -> Vec<m80_ipc::api::service::Problem> {
        let mut v: Vec<Problem> = lock(&self.inner.state)
            .set
            .values()
            .map(|c| c.problem.clone())
            .collect();
        sort(&mut v);
        v
    }

    /// Changes: the value increases after every change of the list.
    pub fn watch(&self) -> tokio::sync::watch::Receiver<u64> {
        self.inner.changes.subscribe()
    }
}

/// The service's problems (the lifecycle feature is a core feature: always present).
pub fn problems(h: &crate::service::ServiceHandle) -> std::sync::Arc<Problems> {
    h.feature_ref::<super::LifecycleFeature>().problems.clone()
}

/// Connects the service's problems to its activity history (kind `problem`, claimed by `lifecycle`); nothing
/// without the activity feature. Called once from the lifecycle feature's `start` (through
/// `link_problems::start`, the hook its `start` calls); problems set before are recorded then.
pub(crate) fn connect_activity(h: &crate::service::ServiceHandle) {
    let Some(log) = activity(h) else {
        return;
    };
    match log.register("lifecycle", &[ACTIVITY_KIND]) {
        Ok(sink) => problems(h).inner.connect_activity(sink),
        Err(e) => tracing::warn!(error = %e, "problems: not recorded in the activity history"),
    }
}

/// Forwards the topic `problems` to one IPC connection (`Feature::subscribe` of the lifecycle feature).
pub fn forward(
    h: &crate::service::ServiceHandle,
    out: crate::feature::NotifySink,
) -> tokio::task::JoinHandle<()> {
    let p = problems(h);
    let mut changes = p.watch();
    let line = |problems: &[Problem]| {
        notification_line(
            notify::PROBLEMS,
            ProblemsNotification {
                problems: problems.to_vec(),
            },
        )
    };
    tokio::spawn(async move {
        changes.borrow_and_update();
        let mut sent = p.list();
        if out.send(line(&sent)).await.is_err() {
            return;
        }
        while changes.changed().await.is_ok() {
            // Collect what else changes within the window, then send the list once.
            tokio::time::sleep(COALESCE).await;
            changes.borrow_and_update();
            let now = p.list();
            if now == sent {
                continue;
            }
            if out.send(line(&now)).await.is_err() {
                break;
            }
            sent = now;
        }
    })
}

/// Every owner-facing string of the problems registry and the link reporter, in one table: a wording change is an
/// edit of this module only. English. The design's wording (`docs/contracts/lifecycle/README.md` "Problem wording",
/// from `design/components/desktop/banner.md`; apostrophes typographic, U+2019), as
/// `fixtures/problems_examples.json` and `fixtures/activity_problem_entries.json` carry it.
pub(crate) mod texts {

    /// The detail of a cleared problem's activity entry, whose title is the problem's own
    /// (`activity_problem_entries.json`).
    pub const RESOLVED: &str = "Resolved";

    /// `link.port_busy`.
    pub const PORT_BUSY_TITLE: &str = "Another program is using the keyboard’s port";

    /// `link.port_busy`'s detail; `port` None when the port's path is not known.
    pub fn port_busy_detail(port: Option<&str>) -> String {
        format!(
            "{} is open in another program, such as a serial monitor or a flashing tool. Close that \
             program and the keyboard connects by itself.",
            port.unwrap_or(UNKNOWN_PORT)
        )
    }

    /// `link.port_denied`.
    pub const PORT_DENIED_TITLE: &str = "No permission to open the keyboard’s port";

    /// `link.port_denied`'s detail: with the Linux advice on Linux, without it on macOS and Windows.
    pub fn port_denied_detail(port: Option<&str>, linux: bool) -> String {
        let port = port.unwrap_or(UNKNOWN_PORT);
        if linux {
            format!(
                "{port}: permission denied. On Linux, add your user to the dialout group and log in again."
            )
        } else {
            format!("{port}: permission denied.")
        }
    }

    /// The port named in a detail when its path is not known.
    pub const UNKNOWN_PORT: &str = "The keyboard’s port";

    /// How the keyboard's firmware and this app disagree (`link.incompatible`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Incompatibility {
        /// The device speaks a newer protocol major.
        Newer,
        /// The device speaks an older protocol major.
        Older,
        /// Something else, e.g. a frame limit under 256.
        Other,
    }

    impl Incompatibility {
        /// From the device's protocol major (None: not a protocol mismatch) and this service's.
        pub fn of(device_proto: Option<u32>, host_proto: u32) -> Incompatibility {
            match device_proto {
                Some(d) if d > host_proto => Incompatibility::Newer,
                Some(d) if d < host_proto => Incompatibility::Older,
                _ => Incompatibility::Other,
            }
        }

        /// Whether the problem carries the `open` `device` action: not when the firmware is older
        /// (the design shows no button there until the app can update firmware).
        pub fn opens_device(self) -> bool {
            self != Incompatibility::Older
        }
    }

    /// `link.incompatible`'s title.
    pub fn incompatible_title(how: Incompatibility) -> &'static str {
        match how {
            Incompatibility::Newer => "The keyboard’s firmware is newer than this app",
            Incompatibility::Older => "The keyboard’s firmware is older than this app",
            Incompatibility::Other => "The keyboard’s firmware cannot talk to this app",
        }
    }

    /// `link.incompatible`'s detail. `message` is the link's own ("device max_frame 64 is below the
    /// minimum of 256"), with no full stop of its own.
    pub fn incompatible_detail(
        how: Incompatibility,
        device_proto: Option<u32>,
        host_proto: u32,
        message: &str,
    ) -> String {
        let speaks = |d: u32| {
            format!("The keyboard speaks protocol {d}; this app speaks protocol {host_proto}.")
        };
        match (how, device_proto) {
            (Incompatibility::Newer, Some(d)) => format!("{} Update MASS80 Manager.", speaks(d)),
            (Incompatibility::Older, Some(d)) => {
                format!("{} Install newer firmware on the keyboard.", speaks(d))
            }
            _ => format!(
                "The connection could not be set up: {message}. Newer firmware on the keyboard may \
                 fix it."
            ),
        }
    }

    /// The `open` `device` action's label (`link.incompatible`, see [`Incompatibility::opens_device`]).
    pub const OPEN_DEVICE: &str = "Open Device";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::activity::ActivityLog;
    use m80_ipc::api::activity::Entry;
    use serde_json::Value;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn fixture(name: &str) -> Value {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../docs/contracts/lifecycle/fixtures/"
        );
        serde_json::from_str(&std::fs::read_to_string(format!("{p}{name}")).unwrap()).unwrap()
    }

    fn p(id: &'static str, severity: Severity, title: &str) -> NewProblem {
        NewProblem {
            id,
            severity,
            title: title.into(),
            detail: String::new(),
            action: None,
        }
    }

    /// A registry whose wall clock the test sets.
    fn with_clock() -> (Problems, Arc<AtomicU64>) {
        let t = Arc::new(AtomicU64::new(1_794_528_600_000));
        let c = t.clone();
        (
            Problems::with_wall_clock(Arc::new(move || c.load(Ordering::SeqCst))),
            t,
        )
    }

    /// Leaks `s` (tests only: ids must be `'static`).
    fn st(s: &str) -> &'static str {
        Box::leak(s.to_owned().into_boxed_str())
    }

    #[test]
    fn register_checks_ids_and_areas() {
        let ps = Problems::new();
        assert!(ps.register("files", &["files.no_card", "files.card_full"]).is_ok());
        assert!(ps.register("files", &["files.other"]).is_ok(), "its own area");
        assert!(ps.register("deck", &["files.x"]).is_err(), "another feature's area");
        assert!(ps.register("files", &["files.no_card"]).is_err(), "claimed");
        for bad in ["nodot", "Files.x", "files.", ".x", "a2345678901234567.x", "files.Bad"] {
            assert!(ps.register("x", &[bad]).is_err(), "{bad:?}");
        }
        assert!(ps.register("time", &["time.a", "time.a"]).is_err(), "listed twice");
        assert!(ps.register("time", &["time.sync_refused"]).is_ok(), "nothing of a refused list was claimed");
        // The limits of the parts: area 16, name 32 bytes.
        let ok = format!("{}.{}", "a".repeat(16), "b".repeat(32));
        assert!(ps.register("y", &[st(&ok)]).is_ok());
        let long_name = format!("z.{}", "b".repeat(33));
        assert!(ps.register("z", &[st(&long_name)]).is_err());
        assert!(ps.register("z", &["z.a-b", "z.1a", "1z.a"]).is_err());
    }

    #[test]
    fn set_update_clear_order_and_changes() {
        let ps = Problems::new();
        let files = ps.register("files", &["files.no_card", "files.card_full"]).unwrap();
        let link = ps.register("lifecycle", &["link.port_busy"]).unwrap();
        let stats = ps.register("stats", &["stats.disabled"]).unwrap();
        let w = ps.watch();
        let n = || *w.borrow();
        stats.set(p("stats.disabled", Severity::Info, "Stats are off"));
        files.set(p("files.no_card", Severity::Warning, "No SD card"));
        link.set(p("link.port_busy", Severity::Error, "Busy"));
        assert_eq!(n(), 3);
        let ids: Vec<_> = ps.list().into_iter().map(|p| (p.id, p.feature)).collect();
        assert_eq!(
            ids,
            [
                ("link.port_busy".to_string(), "link".to_string()),
                ("files.no_card".to_string(), "files".to_string()),
                ("stats.disabled".to_string(), "stats".to_string()),
            ]
        );
        let since = ps.list()[1].since_ms;
        files.set(p("files.no_card", Severity::Warning, "No SD card"));
        assert_eq!(n(), 3, "an identical set changes nothing");
        files.set(p("files.no_card", Severity::Warning, "No SD card in the keyboard"));
        assert_eq!((n(), ps.list()[1].since_ms), (4, since), "an update keeps since_ms");
        files.set(p("link.port_busy", Severity::Error, "not this sink's"));
        files.clear("files.card_full");
        files.clear("link.port_busy");
        assert_eq!((n(), ps.list().len()), (4, 3), "nothing changed");
        files.clear("files.no_card");
        assert_eq!((n(), ps.list().len()), (5, 2));
    }

    #[test]
    fn an_update_keeps_since_ms_and_changes_everything_else() {
        let (ps, t) = with_clock();
        let s = ps.register("probe", &["probe.a"]).unwrap();
        s.set(p("probe.a", Severity::Info, "one"));
        t.fetch_add(5000, Ordering::SeqCst);
        let action = ProblemAction {
            kind: ActionKind::Open,
            target: "device".into(),
            params: None,
            label: "Open Device".into(),
        };
        s.set(NewProblem {
            id: "probe.a",
            severity: Severity::Error,
            title: "two".into(),
            detail: "more".into(),
            action: Some(action.clone()),
        });
        let l = ps.list();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].since_ms, 1_794_528_600_000);
        assert_eq!(
            (l[0].severity, l[0].title.as_str(), l[0].detail.as_str(), l[0].action.as_ref()),
            (Severity::Error, "two", "more", Some(&action))
        );
        // Cleared and set again: a new since_ms.
        s.clear("probe.a");
        s.set(p("probe.a", Severity::Info, "three"));
        assert_eq!(ps.list()[0].since_ms, 1_794_528_605_000);
    }

    #[test]
    fn the_order_of_the_fixture() {
        let f = fixture("problems_order.json");
        let input: Vec<Problem> = serde_json::from_value(f["input"].clone()).unwrap();
        let sorted: Vec<String> = serde_json::from_value(f["sorted_ids"].clone()).unwrap();
        // Through the registry: each problem set at its own since_ms by the feature of its area.
        let (ps, t) = with_clock();
        for q in &input {
            let feature = st(&q.feature);
            let id = st(&q.id);
            let sink = ps.register(feature, &[id]).unwrap();
            t.store(q.since_ms, Ordering::SeqCst);
            sink.set(NewProblem {
                id,
                severity: q.severity,
                title: q.title.clone(),
                detail: q.detail.clone(),
                action: q.action.clone(),
            });
        }
        let l = ps.list();
        assert_eq!(l.iter().map(|q| q.id.clone()).collect::<Vec<_>>(), sorted);
        for q in &input {
            assert_eq!(l.iter().find(|x| x.id == q.id), Some(q), "as the fixture has it");
        }
        // Same severity and since_ms: by id.
        let mut v = vec![input[1].clone(), input[3].clone()];
        v[0].since_ms = 7;
        v[1].since_ms = 7;
        sort(&mut v);
        assert_eq!((v[0].id.as_str(), v[1].id.as_str()), ("files.card_full", "time.sync_refused"));
    }

    #[test]
    fn the_list_and_the_notification_of_the_fixture() {
        let f = fixture("ipc_problems_notification.json");
        let want: ProblemsNotification = serde_json::from_value(f.clone()).unwrap();
        let (ps, t) = with_clock();
        // set in the other order: the list is sorted
        for q in want.problems.iter().rev() {
            let sink = ps.register(st(&q.feature), &[st(&q.id)]).unwrap();
            t.store(q.since_ms, Ordering::SeqCst);
            sink.set(NewProblem {
                id: st(&q.id),
                severity: q.severity,
                title: q.title.clone(),
                detail: q.detail.clone(),
                action: q.action.clone(),
            });
        }
        let got = ProblemsNotification { problems: ps.list() };
        assert_eq!(serde_json::to_value(&got).unwrap(), f);
        let empty = Problems::new();
        assert_eq!(
            serde_json::to_value(ProblemsNotification { problems: empty.list() }).unwrap(),
            fixture("ipc_problems_notification_empty.json")
        );
    }

    #[test]
    fn every_example_of_the_fixture_round_trips() {
        let f = fixture("problems_examples.json");
        let (ps, t) = with_clock();
        let alloc = fixture("problems_allocation.json");
        for a in alloc.as_array().unwrap() {
            let id = a["id"].as_str().unwrap();
            let ex: Problem = serde_json::from_value(f[id].clone()).unwrap();
            assert_eq!(ex.severity, serde_json::from_value(a["severity"].clone()).unwrap(), "{id}");
            // The area's feature as the allocation names it (`service` and `link` belong to `lifecycle`).
            let feature = st(a["feature"].as_str().unwrap());
            let sink = ps.register(feature, &[st(id)]).unwrap();
            t.store(ex.since_ms, Ordering::SeqCst);
            sink.set(NewProblem {
                id: st(id),
                severity: ex.severity,
                title: ex.title.clone(),
                detail: ex.detail.clone(),
                action: ex.action.clone(),
            });
            let got = ps.list().into_iter().find(|q| q.id == id).unwrap();
            assert_eq!(serde_json::to_value(&got).unwrap(), f[id], "{id}");
            assert!(got.title.len() <= TITLE_MAX && got.detail.len() <= DETAIL_MAX, "{id}");
        }
    }

    #[test]
    fn texts_are_cut_per_the_fixture() {
        let f = fixture("problems_bounds.json");
        assert_eq!(f["title_max_bytes"], TITLE_MAX);
        assert_eq!(f["detail_max_bytes"], DETAIL_MAX);
        assert_eq!(f["label_max_bytes"], LABEL_MAX);
        assert_eq!(f["max_set"], MAX_SET);
        let ps = Problems::new();
        let s = ps.register("probe", &["probe.a"]).unwrap();
        for c in f["cases"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            s.set(NewProblem {
                id: "probe.a",
                severity: Severity::Warning,
                title: c["title_in"].as_str().unwrap().into(),
                detail: c["detail_in"].as_str().unwrap().into(),
                action: None,
            });
            let got = &ps.list()[0];
            assert_eq!(got.title, c["title_out"].as_str().unwrap(), "{name}");
            assert_eq!(got.detail, c["detail_out"].as_str().unwrap(), "{name}");
        }
        // The label, and an empty title (shown as the id).
        s.set(NewProblem {
            id: "probe.a",
            severity: Severity::Warning,
            title: String::new(),
            detail: String::new(),
            action: Some(ProblemAction {
                kind: ActionKind::Call,
                target: "probe.retry".into(),
                params: Some(json!({})),
                label: format!("{}é", "L".repeat(31)),
            }),
        });
        let got = &ps.list()[0];
        assert_eq!(got.title, "probe.a");
        assert_eq!(got.action.as_ref().unwrap().label, "L".repeat(31));
    }

    #[test]
    fn at_most_32_are_set_at_once() {
        let ps = Problems::new();
        let ids: Vec<&'static str> = (0..=MAX_SET).map(|i| st(&format!("probe.p{i}"))).collect();
        let s = ps.register("probe", &ids).unwrap();
        for id in &ids {
            s.set(p(id, Severity::Warning, "x"));
        }
        let l = ps.list();
        assert_eq!(l.len(), MAX_SET);
        assert!(!l.iter().any(|q| q.id == ids[MAX_SET]), "the 33rd is dropped");
        // A set one is still updated; once one clears, a new one fits.
        s.set(p(ids[0], Severity::Error, "updated"));
        assert_eq!(ps.list()[0].title, "updated");
        s.clear(ids[1]);
        s.set(p(ids[MAX_SET], Severity::Warning, "x"));
        assert!(ps.list().iter().any(|q| q.id == ids[MAX_SET]));
        assert_eq!(ps.list().len(), MAX_SET);
    }

    fn connected() -> (Problems, Arc<ActivityLog>) {
        let ps = Problems::new();
        let log = Arc::new(ActivityLog::new());
        ps.inner
            .connect_activity(log.register("lifecycle", &[ACTIVITY_KIND]).unwrap());
        (ps, log)
    }

    /// Entries, oldest first, as `(title, detail, data)`.
    fn entries(log: &ActivityLog) -> Vec<(String, String, Value)> {
        let mut v: Vec<Entry> = log.recent(100);
        v.reverse();
        v.into_iter()
            .map(|e| {
                assert_eq!(e.kind, "problem");
                (e.title, e.detail, e.data.unwrap_or(Value::Null))
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn activity_entries_per_the_fixture() {
        let (ps, log) = connected();
        let f = fixture("activity_problem_entries.json");
        let link = ps.register("lifecycle", &["link.port_busy"]).unwrap();
        let ex = &fixture("problems_examples.json")["link.port_busy"];
        link.set(NewProblem {
            id: "link.port_busy",
            severity: Severity::Error,
            title: ex["title"].as_str().unwrap().into(),
            detail: ex["detail"].as_str().unwrap().into(),
            action: None,
        });
        // Updated only: nothing more.
        link.set(NewProblem {
            id: "link.port_busy",
            severity: Severity::Error,
            title: ex["title"].as_str().unwrap().into(),
            detail: "another detail".into(),
            action: None,
        });
        link.clear("link.port_busy");
        let want: Vec<(String, String, Value)> = f
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["title"].as_str().unwrap().into(),
                    e["detail"].as_str().unwrap().into(),
                    e["data"].clone(),
                )
            })
            .collect();
        assert_eq!(entries(&log), want);
    }

    #[tokio::test(start_paused = true)]
    async fn info_is_not_recorded_and_one_set_per_ten_minutes() {
        let (ps, log) = connected();
        let s = ps.register("probe", &["probe.err", "probe.info"]).unwrap();
        s.set(p("probe.info", Severity::Info, "info"));
        s.clear("probe.info");
        assert!(log.recent(10).is_empty(), "info problems are not recorded");
        s.set(p("probe.err", Severity::Error, "err"));
        s.clear("probe.err");
        tokio::time::advance(Duration::from_secs(9 * 60)).await;
        s.set(p("probe.err", Severity::Error, "err"));
        s.clear("probe.err");
        let titles = |log: &ActivityLog| {
            entries(log)
                .into_iter()
                .map(|e| (e.0, e.1, e.2["event"].as_str().unwrap().to_owned()))
                .collect::<Vec<_>>()
        };
        let t = |title: &str, detail: &str, event: &str| (title.into(), detail.into(), event.into());
        assert_eq!(
            titles(&log),
            [t("err", "", "set"), t("err", "Resolved", "cleared")],
            "the second set within 10 minutes is not recorded, nor its clear"
        );
        tokio::time::advance(Duration::from_secs(60)).await;
        s.set(p("probe.err", Severity::Warning, "err again"));
        assert_eq!(
            titles(&log),
            [
                t("err", "", "set"),
                t("err", "Resolved", "cleared"),
                t("err again", "", "set")
            ]
        );
        // An info problem that becomes an error is an update: not recorded.
        s.set(p("probe.info", Severity::Info, "info"));
        s.set(p("probe.info", Severity::Error, "info now error"));
        s.clear("probe.info");
        assert_eq!(titles(&log).len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn problems_set_before_the_history_is_connected_are_recorded_then() {
        let ps = Problems::new();
        let s = ps.register("probe", &["probe.err", "probe.info"]).unwrap();
        s.set(p("probe.err", Severity::Warning, "early"));
        s.set(p("probe.info", Severity::Info, "early info"));
        let log = Arc::new(ActivityLog::new());
        ps.inner
            .connect_activity(log.register("lifecycle", &[ACTIVITY_KIND]).unwrap());
        s.clear("probe.err");
        s.clear("probe.info");
        let e = entries(&log);
        assert_eq!(
            e.iter()
                .map(|e| (e.0.as_str(), e.1.as_str()))
                .collect::<Vec<_>>(),
            [("early", ""), ("early", "Resolved")]
        );
        assert_eq!(
            e[0].2,
            json!({"event": "set", "id": "probe.err", "severity": "warning", "feature": "probe"})
        );
    }

    #[test]
    fn activity_texts_are_cut() {
        let q = Problem {
            id: "probe.a".into(),
            severity: Severity::Error,
            title: "t".repeat(64),
            detail: "é".repeat(100),
            since_ms: 1,
            feature: "probe".into(),
            action: None,
        };
        let s = set_entry(&q);
        assert_eq!((s.title.len(), s.detail.len()), (64, 128));
        let c = cleared_entry(&q);
        assert_eq!(
            (c.title, c.detail),
            ("t".repeat(64), "Resolved".to_owned()),
            "the problem's own title; no prefix"
        );
    }

    #[test]
    fn incompatible_texts() {
        use texts::*;
        assert_eq!(Incompatibility::of(Some(2), 1), Incompatibility::Newer);
        assert_eq!(Incompatibility::of(Some(0), 1), Incompatibility::Older);
        assert_eq!(Incompatibility::of(None, 1), Incompatibility::Other);
        assert_eq!(Incompatibility::of(Some(1), 1), Incompatibility::Other);
        let ex = &fixture("problems_examples.json")["link.incompatible"];
        assert_eq!(incompatible_title(Incompatibility::Newer), ex["title"]);
        assert_eq!(
            incompatible_detail(Incompatibility::Newer, Some(2), 1, "device speaks protocol 2 (host supports 1)"),
            ex["detail"].as_str().unwrap()
        );
        assert_eq!(OPEN_DEVICE, ex["action"]["label"]);
        assert!(Incompatibility::Newer.opens_device() && Incompatibility::Other.opens_device());
        assert!(
            !Incompatibility::Older.opens_device(),
            "no button until the app can update firmware"
        );
        // The design's older and other cases ("Problem wording").
        assert_eq!(
            incompatible_title(Incompatibility::Older),
            "The keyboard’s firmware is older than this app"
        );
        assert_eq!(
            incompatible_detail(Incompatibility::Older, Some(0), 1, "device speaks protocol 0 (host supports 1)"),
            "The keyboard speaks protocol 0; this app speaks protocol 1. Install newer firmware on the keyboard."
        );
        assert_eq!(
            incompatible_title(Incompatibility::Other),
            "The keyboard’s firmware cannot talk to this app"
        );
        assert_eq!(
            incompatible_detail(Incompatibility::Other, None, 1, "device max_frame 64 is below the minimum of 256"),
            "The connection could not be set up: device max_frame 64 is below the minimum of 256. Newer firmware \
             on the keyboard may fix it."
        );
    }

    #[test]
    fn link_port_texts_match_the_examples() {
        use texts::*;
        let f = fixture("problems_examples.json");
        assert_eq!(PORT_BUSY_TITLE, f["link.port_busy"]["title"]);
        assert_eq!(
            port_busy_detail(Some("/dev/cu.usbmodem1101")),
            f["link.port_busy"]["detail"].as_str().unwrap()
        );
        assert_eq!(PORT_DENIED_TITLE, f["link.port_denied"]["title"]);
        assert_eq!(
            port_denied_detail(Some("/dev/ttyACM0"), true),
            f["link.port_denied"]["detail"].as_str().unwrap()
        );
        assert_eq!(port_denied_detail(None, false), "The keyboard’s port: permission denied.");
        assert_eq!(
            port_busy_detail(None),
            "The keyboard’s port is open in another program, such as a serial monitor or a flashing tool. \
             Close that program and the keyboard connects by itself."
        );
    }
}
