//! The Supervisor (README "Service states"): starts, watches, restarts and stops the m80d the app carries,
//! owns the connection the bridge uses, and says why the service is not running.
//!
//! One monitor task ([`Supervisor::run`]) owns the connection: it connects and confirms (the handshake),
//! probes while connected, notices the end of a service and explains it, and polls while the service is
//! not there. The app commands change the service under one lock ("ops"), so one start, stop, restart or
//! login-item change runs at a time; the monitor's own automatic starts (at app start, after an unexpected
//! end) and the crash loop's `m80d stop` take the same lock. Every change of the state is one row of
//! `fixtures/transitions.json` ([`Supervisor::history`] records them, with the event's name).

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::method;
use m80_ipc::api::service::{StartedBy, API_MAJOR};
use m80_ipc::local::BoxStream;
use m80_ipc::rpc::Notification;
use m80_ipc::{Client, ClientError};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch, Notify};
use tokio::task::JoinHandle;
use tokio::time::{sleep, sleep_until, timeout, Instant};

use super::details::details_text;
use super::env::{AppEnv, Platform, Timing};
use super::handshake::handshake;
use super::machine::{actions, next, CrashCounter, Event};
use super::reason::{self, classify, ended_badly, from_record, from_status, EndFacts, Phase};
use super::runner::{Dialer, ExitInfo, ProcessRunner, Spawned};
use super::state_file::{self, Loaded, LoginItemDefault, StateFile};
use super::types::{
    Action, AppInfo, Diagnosis, Health, Incident, LastExit, LaunchdInfo, LogTail, LoginItem,
    Managed, Notice, Reason, ReasonKind, Restarts, ServiceLifecycle, ServiceSeen, StartHow,
    StartResult, State,
};
use crate::bridge::{Bridge, EventSink, UiError};

/// Event: the Supervisor's state changed. Payload: `ServiceLifecycle` (`ipc.md` §3).
pub const EV_SERVICE: &str = "m80:service";

/// The longest `--log-lines` the app asks for, and `service_log`'s default.
const LOG_LINES_MAX: u32 = 500;
const LOG_LINES_DEFAULT: u32 = 200;
/// "Copy details" carries the last 50 log lines.
const DETAILS_LOG_LINES: u32 = 50;
/// How many state changes [`Supervisor::history`] keeps.
const HISTORY_MAX: usize = 256;

/// One change of the state, as `fixtures/scenarios.json` lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// The event's name in `fixtures/transitions.json` (`boot` for the first).
    pub event: &'static str,
    pub from: Option<State>,
    pub to: State,
    /// `restarts.recent` and `gave_up` right after the change.
    pub recent: u32,
    pub gave_up: bool,
}

/// `reveal {"what"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevealWhat {
    Log,
    Config,
}

/// A failed run of the app's m80d.
#[derive(Debug, Clone)]
enum CmdError {
    /// The app has no m80d.
    NotFound,
    /// It could not be run (or did not finish in time).
    Io(String),
    /// It printed `{"error": {kind, message}}`.
    Reported { kind: String, message: String },
    /// It printed something else.
    Output(String),
}

impl CmdError {
    fn message(&self) -> String {
        match self {
            CmdError::NotFound => reason::text::NOT_FOUND.to_owned(),
            CmdError::Io(m) | CmdError::Output(m) => m.clone(),
            // A usage error carries no message (`{"error": {"kind": "usage"}}`).
            CmdError::Reported { kind, message } if message.is_empty() => format!("m80d: {kind}"),
            CmdError::Reported { message, .. } => message.clone(),
        }
    }
}

/// A start the app waits to confirm.
#[derive(Debug, Clone)]
struct Attempt {
    id: u64,
    /// Wall ms of the attempt (an exit record with no pid known belongs to it if it ended after).
    at_ms: u64,
    /// `m80d start` ran, or the bridge's child was spawned.
    issued: bool,
    /// An operation is issuing it now.
    issuing: bool,
    /// After an unexpected end: when the app starts the service itself if it is not back by then.
    issue_at: Option<Instant>,
    deadline: Instant,
    /// The pid of the started process, when known (`spawned`, the bridge's child).
    known_pid: Option<u32>,
    /// The pid of the run that just ended: its exit record and launchd status are not this attempt's.
    exclude_pid: Option<u32>,
    /// macOS: `m80d start` just bootstrapped launchd's job, so launchd's status is this attempt's.
    fresh_job: bool,
    /// macOS: a pid launchd showed for the job during this attempt.
    launchd_seen_pid: Option<u32>,
}

struct SessionRef {
    pid: u32,
    client: Arc<Client>,
    /// fw-update FU-C1: this service runs a firmware-update job ([`Supervisor::set_fw_job`]).
    fw_job: bool,
}

/// A confirmed connection the monitor runs.
struct Session {
    client: Arc<Client>,
    notes: mpsc::Receiver<Notification>,
    pid: u32,
}

enum Conn {
    Session(Session),
    WrongVersion,
}

enum Probe {
    /// `status` answered (its result, or none for an error answer).
    Answer(Option<Value>),
    Missed,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Connect,
    Child,
    Diag,
    Issue,
    Deadline,
}

struct Inner {
    state: State,
    since_ms: u64,
    managed: Option<Managed>,
    service: Option<ServiceSeen>,
    app: AppInfo,
    m80d: Option<PathBuf>,
    reason: Option<Reason>,
    incident: Option<Incident>,
    counter: CrashCounter,
    notice: Option<Notice>,
    stopping: bool,

    endpoint: String,
    session: Option<SessionRef>,
    /// The app asked for the end of the current session (Stop, the first half of Restart).
    expect_end: bool,
    attempt: Option<Attempt>,
    attempt_ids: u64,
    diag: Option<Diagnosis>,
    /// `failed_to_start`: the exit record on disk when it was entered or last counted (its pid and
    /// `ended_ms`; another one is a new end), and a pid launchd showed since (a retry running).
    last_end: Option<(u32, u64)>,
    fail_launchd_seen: Option<u32>,
    /// The state file as it is on disk (None: absent or not written).
    state_file: Option<StateFile>,
    first_run_done: bool,
    /// The first confirmation of this app run is still to come (README "Incidents": found at start).
    first_confirm: bool,
    last_connect: Option<Instant>,
    last_diag_at: Option<Instant>,
    last_child_at: Option<Instant>,
    history: Vec<Transition>,
}

impl Inner {
    /// Moves the state by `ev` when `fixtures/transitions.json` allows it.
    fn go(&mut self, ev: Event) -> bool {
        let from = self.state;
        let Some(to) = next(from, ev) else {
            return false;
        };
        let now = Instant::now();
        if ev.resets() {
            self.counter.reset();
        }
        if ev.counted() {
            self.counter.record(now);
        }
        self.state = to;
        self.since_ms = wall_ms();
        if matches!(
            to,
            State::Checking
                | State::Starting
                | State::Stopped
                | State::FailedToStart
                | State::Crashed
        ) {
            self.managed = None;
        }
        self.history.push(Transition {
            event: ev.name(),
            from: (ev != Event::Boot).then_some(from),
            to,
            recent: self.counter.recent(now),
            gave_up: self.counter.gave_up(),
        });
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
        true
    }

    fn new_attempt(&mut self, confirm: Duration, issue_at: Option<Instant>) -> u64 {
        self.attempt_ids += 1;
        let base = issue_at.unwrap_or_else(Instant::now);
        self.attempt = Some(Attempt {
            id: self.attempt_ids,
            at_ms: wall_ms(),
            issued: false,
            issuing: false,
            issue_at,
            deadline: base + confirm,
            known_pid: None,
            exclude_pid: self.service.as_ref().map(|s| s.pid),
            fresh_job: false,
            launchd_seen_pid: None,
        });
        self.attempt_ids
    }

    fn log_known(&self) -> bool {
        self.service.as_ref().is_some_and(|s| s.log_path.is_some())
            || self.diag.as_ref().is_some_and(|d| d.log.exists)
    }
}

/// Wall-clock Unix ms: the system clock, plus how far tokio's clock runs ahead of the real one. That is
/// nothing in the app (tokio's clock is the real one); on a paused test clock it is the time advanced, so
/// `since_ms`, the attempt's time and the fake exit records' `ended_ms` keep their order.
pub fn wall_ms() -> u64 {
    let ahead = Instant::now()
        .into_std()
        .saturating_duration_since(std::time::Instant::now());
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d + ahead).as_millis() as u64)
        .unwrap_or(0)
}

/// Aborts a task when dropped (the event task ends with the monitor).
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// README "Who manages it": launchd's job runs the service's pid → `app` (the session job) or
/// `login_item`; otherwise by `started_by`.
fn managed_for(seen: &ServiceSeen, launchd: Option<&LaunchdInfo>) -> Managed {
    if launchd.is_some_and(|ld| ld.loaded && ld.pid == Some(seen.pid)) {
        return if seen.started_by == StartedBy::App {
            Managed::App
        } else {
            Managed::LoginItem
        };
    }
    match seen.started_by {
        StartedBy::App => Managed::App,
        StartedBy::LoginItem => Managed::LoginItem,
        StartedBy::Other => Managed::Elsewhere,
    }
}

fn exit_of(e: ExitInfo) -> LastExit {
    match e {
        ExitInfo::Code(code) => LastExit::Code { code },
        ExitInfo::Signal(s) => LastExit::Signal {
            signal: s.unsigned_abs(),
        },
    }
}

/// The supervisor of the app's service.
pub struct Supervisor {
    env: AppEnv,
    runner: Arc<dyn ProcessRunner>,
    dialer: Arc<dyn Dialer>,
    bridge: Arc<Bridge>,
    sink: Arc<dyn EventSink>,
    t: Timing,
    inner: Mutex<Inner>,
    changed: watch::Sender<u64>,
    kick: Notify,
    ops: tokio::sync::Mutex<()>,
    child: Mutex<Option<Box<dyn Spawned>>>,
    file_lock: Mutex<()>,
}

impl Supervisor {
    /// A Supervisor in `checking`; [`Supervisor::run`] starts it. `bridge` gets its connection from it
    /// (its endpoint as constructed is the platform default, used when neither `$M80D_SOCKET` nor the
    /// app's m80d says otherwise).
    pub fn new(
        env: AppEnv,
        runner: Arc<dyn ProcessRunner>,
        dialer: Arc<dyn Dialer>,
        bridge: Arc<Bridge>,
        sink: Arc<dyn EventSink>,
        t: Timing,
    ) -> Arc<Supervisor> {
        let endpoint = env
            .socket_override
            .clone()
            .unwrap_or_else(|| bridge.endpoint());
        let inner = Inner {
            state: State::Checking,
            since_ms: wall_ms(),
            managed: None,
            service: None,
            app: AppInfo {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                api_major: API_MAJOR,
                m80d: None,
                m80d_version: None,
                platform: env.platform,
            },
            m80d: None,
            reason: None,
            incident: None,
            counter: CrashCounter::new(t.crash_window, t.crash_limit),
            notice: None,
            stopping: false,
            endpoint,
            session: None,
            expect_end: false,
            attempt: None,
            attempt_ids: 0,
            diag: None,
            last_end: None,
            fail_launchd_seen: None,
            state_file: None,
            first_run_done: false,
            first_confirm: true,
            last_connect: None,
            last_diag_at: None,
            last_child_at: None,
            history: Vec::new(),
        };
        Arc::new(Supervisor {
            env,
            runner,
            dialer,
            bridge,
            sink,
            t,
            inner: Mutex::new(inner),
            changed: watch::channel(0).0,
            kick: Notify::new(),
            ops: tokio::sync::Mutex::new(()),
            child: Mutex::new(None),
            file_lock: Mutex::new(()),
        })
    }

    fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g)
    }

    /// Like `with`, then announces a change (the `m80:service` event, waiters).
    fn update<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let r = self.with(f);
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
        r
    }

    fn snapshot(&self, i: &Inner) -> ServiceLifecycle {
        let now = Instant::now();
        let shows_managed = matches!(
            i.state,
            State::Running | State::NotResponding | State::WrongVersion | State::Restarting
        );
        let managed = if shows_managed { i.managed } else { None };
        let shows_reason = matches!(
            i.state,
            State::Stopped
                | State::FailedToStart
                | State::Crashed
                | State::WrongVersion
                | State::NotResponding
        );
        let reason = if shows_reason { i.reason.clone() } else { None };
        let update = managed.is_some_and(Managed::own)
            && i.service.as_ref().is_some_and(|s| {
                s.api_major == API_MAJOR
                    && i.app.m80d_version.as_ref().is_some_and(|v| *v != s.version)
            });
        let config = reason.as_ref().is_some_and(|r| r.file.is_some())
            || i.diag.as_ref().is_some_and(|d| !d.config.path.is_empty());
        let mut actions = actions(
            i.state,
            managed,
            reason.as_ref().map(|r| r.kind),
            i.log_known(),
            config,
            i.stopping,
        );
        // fw-update FU-C1 (`docs/contracts/fw-update/ipc.md` §3): no Restart or Stop (nor the update's restart, which
        // is Restart) while the service writes the keyboard's firmware.
        if i.session.as_ref().is_some_and(|s| s.fw_job) {
            actions.retain(|a| !matches!(a, Action::Restart | Action::Stop));
        }
        ServiceLifecycle {
            state: i.state,
            since_ms: i.since_ms,
            managed,
            service: i.service.clone(),
            app: i.app.clone(),
            update,
            actions,
            reason,
            incident: i.incident.clone(),
            restarts: Restarts {
                recent: i.counter.recent(now),
                limit: i.counter.limit(),
                window_s: i.counter.window().as_secs(),
                gave_up: i.counter.gave_up(),
            },
            notice: i.notice,
            stopping: i.stopping,
        }
    }

    /// `service_state`.
    pub fn state(&self) -> ServiceLifecycle {
        self.with(|i| self.snapshot(i))
    }

    /// Every change of the state so far (at most the last 256), for tests and diagnostics.
    pub fn history(&self) -> Vec<Transition> {
        self.with(|i| i.history.clone())
    }

    fn endpoint(&self) -> String {
        self.with(|i| i.endpoint.clone())
    }

    fn set_endpoint(&self, e: String) {
        self.bridge.set_endpoint(e.clone());
        self.with(|i| i.endpoint = e);
    }

    fn m80d_path(&self) -> Option<PathBuf> {
        self.with(|i| i.m80d.clone())
    }

    fn allowed(&self, a: Action) -> bool {
        self.state().actions.contains(&a)
    }

    // ---- running the app's m80d ------------------------------------------------------------------------------

    async fn run_m80d(
        &self,
        args: &[&str],
        limit: Duration,
    ) -> Result<super::runner::RunOutput, CmdError> {
        let program = self.m80d_path().ok_or(CmdError::NotFound)?;
        let runner = self.runner.clone();
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        tokio::task::spawn_blocking(move || runner.run(&program, &args, limit))
            .await
            .map_err(|e| CmdError::Io(e.to_string()))?
            .map_err(|e| CmdError::Io(e.to_string()))
    }

    /// Runs `<m80d> args` (each ends with `--json`) and decodes its one JSON object.
    async fn m80d_json(&self, args: &[&str], limit: Duration) -> Result<Value, CmdError> {
        let out = self.run_m80d(args, limit).await?;
        let v: Value = serde_json::from_str(out.stdout.trim()).map_err(|_| {
            CmdError::Output(format!(
                "m80d {} printed no result (exit {:?}): {}",
                args.join(" "),
                out.code,
                out.stderr.trim()
            ))
        })?;
        if let Some(e) = v.get("error") {
            return Err(CmdError::Reported {
                kind: e["kind"].as_str().unwrap_or_default().to_owned(),
                message: e["message"].as_str().unwrap_or_default().to_owned(),
            });
        }
        if out.code != Some(0) {
            return Err(CmdError::Output(format!(
                "m80d {} exited with {:?}",
                args.join(" "),
                out.code
            )));
        }
        Ok(v)
    }

    /// `m80d diagnose --json --log-lines N`; also follows its endpoint (README "Confirmed", 1.).
    async fn diagnose(&self, lines: u32) -> Option<Diagnosis> {
        let n = lines.to_string();
        let v = self
            .m80d_json(
                &["diagnose", "--json", "--log-lines", &n],
                self.t.command_timeout,
            )
            .await
            .ok()?;
        let d: Diagnosis = serde_json::from_value(v).ok()?;
        if self.env.socket_override.is_none()
            && !d.endpoint.is_empty()
            && d.endpoint != self.endpoint()
        {
            self.set_endpoint(d.endpoint.clone());
        }
        self.update(|i| i.diag = Some(d.clone()));
        Some(d)
    }

    async fn login_item_cmd(&self, op: &str) -> Result<LoginItem, CmdError> {
        let v = self
            .m80d_json(&["login-item", op, "--json"], self.t.command_timeout)
            .await?;
        serde_json::from_value(v).map_err(|e| CmdError::Output(e.to_string()))
    }

    /// Finds the app's m80d and reads its version (once at start; again at Start while it is missing).
    async fn resolve_m80d(&self) {
        let path = self.env.m80d();
        self.with(|i| i.m80d = path.clone());
        let version = match &path {
            Some(_) => self
                .run_m80d(&["--version"], self.t.version_timeout)
                .await
                .ok()
                .filter(|o| o.code == Some(0))
                .and_then(|o| {
                    let s = o.stdout.trim();
                    let v = s.strip_prefix("m80d").unwrap_or(s).trim();
                    (!v.is_empty()).then(|| v.to_owned())
                }),
            None => None,
        };
        self.update(|i| {
            i.app.m80d = path.as_ref().map(|p| p.display().to_string());
            i.app.m80d_version = version;
        });
    }

    // ---- the state file and the first run --------------------------------------------------------------------

    fn store(&self, f: &StateFile) -> std::io::Result<()> {
        let _g = self.file_lock.lock().unwrap_or_else(|e| e.into_inner());
        state_file::store(&self.env.state_file(), f)
    }

    fn load_state_file(&self) {
        if let Loaded::Valid(f) = state_file::load(&self.env.state_file()) {
            self.update(|i| {
                i.notice = f.notice;
                i.state_file = Some(f);
            });
        }
    }

    /// README "Start at login is on by default" (the caller holds `ops`). The file is written before the
    /// login item; a file that cannot be written enables nothing; a damaged one counts as done.
    async fn first_run_step(&self) {
        if self.with(|i| std::mem::replace(&mut i.first_run_done, true)) {
            return;
        }
        if self.m80d_path().is_none() {
            // Nothing to ask: no marker either, so the first run happens once the app has its m80d.
            return;
        }
        let mut sf = match state_file::load(&self.env.state_file()) {
            Loaded::Absent => {
                let mut sf = StateFile {
                    v: 1,
                    first_run_ms: Some(wall_ms()),
                    login_item_default: LoginItemDefault::Unknown,
                    notice: None,
                    incident_ack_pid: None,
                };
                if self.store(&sf).is_err() {
                    return;
                }
                self.with(|i| i.state_file = Some(sf.clone()));
                let (default, notice) = match self.login_item_cmd("status").await {
                    Err(_) => (LoginItemDefault::Unknown, None),
                    Ok(li) if !li.supported || li.health == Health::Unsupported => {
                        (LoginItemDefault::Unsupported, None)
                    }
                    Ok(li) => match li.health {
                        Health::Off => match self.login_item_cmd("on").await {
                            Ok(_) => (LoginItemDefault::Enabled, Some(Notice::LoginItemEnabled)),
                            Err(_) => (LoginItemDefault::Failed, None),
                        },
                        Health::MissingProgram => match self.login_item_cmd("repair").await {
                            Ok(_) => (LoginItemDefault::AlreadyOn, Some(Notice::LoginItemRepaired)),
                            Err(_) => (LoginItemDefault::AlreadyOn, None),
                        },
                        Health::Blocked => (LoginItemDefault::Blocked, None),
                        Health::Ok | Health::OtherProgram => (LoginItemDefault::AlreadyOn, None),
                        Health::Unsupported | Health::Unknown => (LoginItemDefault::Unknown, None),
                    },
                };
                sf.login_item_default = default;
                sf.notice = notice;
                let _ = self.store(&sf);
                self.update(|i| {
                    i.notice = notice;
                    i.state_file = Some(sf);
                });
                return;
            }
            Loaded::Valid(sf) => sf,
            Loaded::Damaged => {
                let sf = StateFile::replacement();
                let stored = self.store(&sf).is_ok();
                self.update(|i| {
                    i.notice = None;
                    i.state_file = stored.then(|| sf.clone());
                });
                sf
            }
        };
        // A later run: the app writes the login item only to repair a `missing_program` one.
        if let Ok(li) = self.login_item_cmd("status").await {
            if li.health == Health::MissingProgram && self.login_item_cmd("repair").await.is_ok() {
                sf.notice = Some(Notice::LoginItemRepaired);
                let stored = self.store(&sf).is_ok();
                self.update(|i| {
                    i.notice = sf.notice;
                    if stored {
                        i.state_file = Some(sf);
                    }
                });
            }
        }
    }

    fn spawn_first_run(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            let _g = me.ops.lock().await;
            me.first_run_step().await;
        });
    }

    // ---- the monitor -----------------------------------------------------------------------------------------

    /// Runs the Supervisor: never returns (abort the task to stop it). Quitting the app does not stop the
    /// service (README "Quitting").
    pub async fn run(self: Arc<Self>) {
        let me = self.clone();
        let _events = AbortOnDrop(tokio::spawn(async move { me.emit_loop().await }));
        let mut pending = self.boot().await;
        loop {
            if let Some(s) = pending.take() {
                self.run_session(s).await;
            }
            pending = self.tick().await;
        }
    }

    /// `m80:service` after every change; several within `event_coalesce`: the last one.
    async fn emit_loop(&self) {
        let mut rx = self.changed.subscribe();
        let mut last: Option<Value> = None;
        loop {
            if rx.changed().await.is_err() {
                return;
            }
            sleep(self.t.event_coalesce).await;
            rx.borrow_and_update();
            let v = serde_json::to_value(self.state()).unwrap_or(Value::Null);
            if last.as_ref() != Some(&v) {
                self.sink.emit(EV_SERVICE, v.clone());
                last = Some(v);
            }
        }
    }

    /// App start: `checking`, the first connection, else the first-run step and the automatic start.
    async fn boot(self: &Arc<Self>) -> Option<Session> {
        self.update(|i| i.go(Event::Boot));
        self.set_endpoint(self.endpoint());
        self.bridge.set_confirmed(None);
        self.resolve_m80d().await;
        self.load_state_file();
        if let Ok(c) = self.connect(self.t.first_connect).await {
            self.spawn_first_run();
            return match c {
                Conn::Session(s) => Some(s),
                Conn::WrongVersion => None,
            };
        }
        // The app's m80d knows the endpoint when the user's config sets `[ipc] path`.
        if self.env.socket_override.is_none() && self.m80d_path().is_some() {
            let before = self.endpoint();
            if self.diagnose(0).await.is_some() && self.endpoint() != before {
                if let Ok(c) = self.connect(self.t.first_connect).await {
                    self.spawn_first_run();
                    return match c {
                        Conn::Session(s) => Some(s),
                        Conn::WrongVersion => None,
                    };
                }
            }
        }
        {
            let _g = self.ops.lock().await;
            self.first_run_step().await;
        }
        self.auto_start().await;
        None
    }

    /// Not reachable in `checking`: the app starts the service itself (or has no m80d).
    async fn auto_start(self: &Arc<Self>) {
        let _g = self.ops.lock().await;
        if self.with(|i| i.state != State::Checking) {
            return;
        }
        if self.m80d_path().is_none() {
            let f = EndFacts {
                m80d_found: false,
                ..EndFacts::new(self.env.platform, Phase::Start)
            };
            self.update(|i| {
                if i.go(Event::NoM80d) {
                    i.reason = Some(classify(&f));
                }
            });
            return;
        }
        let confirm = self.t.confirm;
        let started = self.update(|i| {
            if !i.go(Event::ConnectFailed) {
                return false;
            }
            i.reason = None;
            i.new_attempt(confirm, None);
            true
        });
        if started {
            self.issue_start().await;
        }
    }

    /// Connects to the endpoint and runs the handshake, within `limit`.
    async fn connect(self: &Arc<Self>, limit: Duration) -> Result<Conn, ()> {
        let ep = self.endpoint();
        let r = timeout(limit, async {
            let stream = self.dialer.dial(&ep).await?;
            handshake(stream).await
        })
        .await;
        match r {
            Ok(Ok((status, stream))) => self.on_handshake(status, stream).await,
            _ => Err(()),
        }
    }

    async fn on_handshake(self: &Arc<Self>, status: Value, stream: BoxStream) -> Result<Conn, ()> {
        let seen = ServiceSeen::from_status(&status);
        // macOS: whether launchd's job runs this pid (who manages it; the incident found at start).
        let diag = if self.env.platform == Platform::Macos && self.m80d_path().is_some() {
            self.diagnose(0).await
        } else {
            None
        };
        let launchd = diag.as_ref().and_then(|d| d.launchd.clone());
        let managed = managed_for(&seen, launchd.as_ref());
        if seen.api_major != API_MAJOR {
            let r = reason::wrong_api(&seen.version, seen.api_major);
            self.update(|i| {
                if i.state == State::WrongVersion || i.go(Event::ConnectedOtherApi) {
                    i.service = Some(seen);
                    i.managed = Some(managed);
                    i.reason = Some(r);
                    i.attempt = None;
                }
            });
            // Closed for good: the bridge does not drive a service of another major.
            drop(stream);
            return Ok(Conn::WrongVersion);
        }
        let mut client = Client::from_stream(stream);
        let notes = client.take_notifications().ok_or(())?;
        let client = Arc::new(client);
        match timeout(self.t.handshake, self.bridge.attach(&client)).await {
            Ok(Ok(())) => {}
            _ => return Err(()),
        }
        let pid = seen.pid;
        let platform = self.env.platform;
        let ok = self.update(|i| {
            if i.state == State::WrongVersion {
                i.go(Event::LostAny);
            }
            if !i.go(Event::ConnectedOk) {
                return false;
            }
            if std::mem::take(&mut i.first_confirm) {
                let acked = i.state_file.as_ref().and_then(|f| f.incident_ack_pid);
                if let Some(le) = launchd
                    .as_ref()
                    .filter(|ld| ld.loaded && ld.pid == Some(pid))
                    .and_then(|ld| ld.last_exit)
                {
                    if ended_badly(platform, &le) && acked != Some(pid) {
                        i.incident = Some(Incident {
                            at_ms: None,
                            recovered: true,
                            reason: from_status(
                                platform,
                                Phase::Run,
                                &le,
                                super::types::ReasonSource::Launchd,
                            ),
                        });
                    }
                }
            }
            if let Some(inc) = i.incident.as_mut() {
                inc.recovered = true;
            }
            i.service = Some(seen);
            i.managed = Some(managed);
            i.reason = None;
            i.attempt = None;
            i.session = Some(SessionRef {
                pid,
                client: client.clone(),
                fw_job: false,
            });
            // In the same change as the state (README "Confirmed": connected exactly while running).
            self.bridge.set_confirmed(Some(client.clone()));
            true
        });
        if !ok {
            return Err(());
        }
        Ok(Conn::Session(Session { client, notes, pid }))
    }

    /// While confirmed: forwards notifications, probes, and returns when the connection ends.
    async fn run_session(self: &Arc<Self>, mut s: Session) {
        let every = self.t.probe_every;
        let mut next_probe = Instant::now() + every;
        let mut misses = 0u32;
        let mut probe: Option<Pin<Box<dyn Future<Output = Probe> + Send>>> = None;
        loop {
            tokio::select! {
                n = s.notes.recv() => match n {
                    Some(n) => self.bridge.forward(n),
                    None => break,
                },
                _ = sleep_until(next_probe), if probe.is_none() => {
                    let c = s.client.clone();
                    let limit = self.t.probe_timeout;
                    probe = Some(Box::pin(async move {
                        match timeout(limit, c.call_raw(method::STATUS, json!({}))).await {
                            Ok(Ok(v)) => Probe::Answer(Some(v)),
                            Ok(Err(ClientError::Rpc(_))) => Probe::Answer(None),
                            Ok(Err(_)) => Probe::Closed,
                            Err(_) => Probe::Missed,
                        }
                    }));
                }
                p = async { probe.as_mut().expect("guarded by is_some").await }, if probe.is_some() => {
                    probe = None;
                    next_probe = (next_probe + every).max(Instant::now());
                    match p {
                        Probe::Answer(v) => {
                            misses = 0;
                            self.probe_answered(v, &s.client);
                        }
                        Probe::Missed => {
                            misses += 1;
                            if misses >= self.t.probe_misses {
                                self.probe_missed();
                            }
                        }
                        Probe::Closed => {}
                    }
                }
                _ = self.kick.notified() => self.session_kick(&s),
            }
        }
        self.on_lost(s.pid).await;
    }

    fn probe_answered(&self, v: Option<Value>, client: &Arc<Client>) {
        self.update(|i| {
            if let Some(v) = v {
                let seen = ServiceSeen::from_status(&v);
                if i.service.as_ref().is_some_and(|s| s.pid == seen.pid) {
                    i.service = Some(seen);
                }
            }
            i.state == State::NotResponding && !i.stopping && i.go(Event::ProbeOk) && {
                i.reason = None;
                self.bridge.set_confirmed(Some(client.clone()));
                true
            }
        });
    }

    fn probe_missed(&self) {
        self.update(|i| {
            i.state == State::Running && !i.stopping && i.go(Event::ProbeMissedTwice) && {
                i.reason = Some(reason::not_responding());
                // The pages lose the service in the same change that leaves `running`.
                self.bridge.set_confirmed(None);
                true
            }
        });
    }

    /// A Restart whose stop did not end the service: it is still the confirmed one.
    fn session_kick(&self, s: &Session) {
        self.update(|i| {
            i.state == State::Restarting
                && !i.stopping
                && i.attempt.is_none()
                && i.session.is_some()
                && i.go(Event::ConnectedOk)
                && {
                    self.bridge.set_confirmed(Some(s.client.clone()));
                    true
                }
        });
    }

    /// The connection of a confirmed service ended.
    async fn on_lost(self: &Arc<Self>, pid: u32) {
        self.bridge.set_confirmed(None);
        let (expected, own) = self.update(|i| {
            i.session = None;
            (
                std::mem::take(&mut i.expect_end),
                i.managed.is_some_and(Managed::own),
            )
        });
        if expected {
            return;
        }
        let f = self.run_end_facts(pid).await;
        let r = classify(&f);
        let platform = self.env.platform;
        let wait = if platform == Platform::Macos {
            self.t.launchd_restart_wait
        } else {
            self.t.restart_delay
        };
        let confirm = self.t.confirm;
        let gave_up_now = self.update(|i| {
            if !matches!(i.state, State::Running | State::NotResponding) {
                return false;
            }
            if r.kind == ReasonKind::Stopped {
                if i.go(Event::LostStopped) {
                    i.reason = Some(r);
                }
                return false;
            }
            if !own {
                if i.go(Event::LostElsewhere) {
                    i.reason = Some(r);
                }
                return false;
            }
            let now = Instant::now();
            if i.counter.would_reach_limit(now) {
                let was = i.counter.gave_up();
                if i.go(Event::LostOwnLimit) {
                    i.reason = Some(r);
                    i.incident = None;
                    i.attempt = None;
                }
                return !was && i.counter.gave_up();
            }
            if i.go(Event::LostOwn) {
                i.reason = None;
                i.incident = Some(Incident {
                    at_ms: Some(wall_ms()),
                    recovered: false,
                    reason: r,
                });
                i.new_attempt(confirm, Some(now + wait));
            }
            false
        });
        if gave_up_now {
            self.give_up_stop();
        }
        self.kick.notify_one();
    }

    /// What is known about the end of the confirmed service `pid` (phase `run`): the exit record, the
    /// bridge's child's status, launchd's. Waits up to 2 s for the process to be gone, so the record
    /// written on the way out is there.
    async fn run_end_facts(&self, pid: u32) -> EndFacts {
        let mut f = EndFacts::new(self.env.platform, Phase::Run);
        f.known_pid = Some(pid);
        f.endpoint = self.endpoint();
        let has_m80d = self.m80d_path().is_some();
        for round in 0..8 {
            if f.process.is_none() {
                f.process = self.reap_child(Some(pid)).map(exit_of);
            }
            let d = if has_m80d {
                self.diagnose(0).await
            } else {
                None
            };
            let gone = match &d {
                None => true,
                Some(d) => {
                    d.exit_record.as_ref().is_some_and(|r| r.pid == pid)
                        || !(d.launchd.as_ref().is_some_and(|ld| ld.pid == Some(pid))
                            || (d.lock.pid == Some(pid) && d.lock.alive))
                }
            };
            if let Some(d) = d {
                f.exit_record = d.exit_record;
                f.launchd = d.launchd;
                f.config_path = d.config.path.clone();
                f.config = Some(d.config);
            }
            if (gone && (f.process.is_some() || !self.has_child(pid))) || round == 7 {
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
        f
    }

    fn has_child(&self, pid: u32) -> bool {
        self.child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|c| c.pid() == pid)
    }

    /// The exit status of the bridge's child (`pid`, or any when None), once it has ended; forgets it.
    fn reap_child(&self, pid: Option<u32>) -> Option<ExitInfo> {
        let mut c = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let ch = c.as_mut()?;
        if pid.is_some_and(|p| p != ch.pid()) {
            return None;
        }
        match ch.try_wait() {
            Ok(Some(e)) => {
                *c = None;
                Some(e)
            }
            Ok(None) => None,
            Err(_) => {
                *c = None;
                None
            }
        }
    }

    fn schedule(&self, i: &Inner, has_child: bool) -> Vec<(Item, Instant)> {
        let now = Instant::now();
        let after = |last: Option<Instant>, every: Duration| last.map_or(now, |l| l + every);
        let mut v = Vec::new();
        if i.stopping || i.session.is_some() {
            return v;
        }
        let has_m80d = i.m80d.is_some();
        match i.state {
            State::Checking | State::Running | State::NotResponding => v.push((Item::Connect, now)),
            State::Starting | State::Restarting => {
                let Some(a) = &i.attempt else {
                    return v;
                };
                let live = a.issued || a.issue_at.is_some();
                v.push((Item::Connect, after(i.last_connect, self.t.start_poll)));
                if has_child {
                    v.push((Item::Child, after(i.last_child_at, self.t.start_poll)));
                }
                if live && has_m80d && self.env.platform == Platform::Macos {
                    v.push((
                        Item::Diag,
                        after(i.last_diag_at, self.t.start_diagnose_every),
                    ));
                }
                if !a.issued && !a.issuing {
                    if let Some(at) = a.issue_at {
                        v.push((Item::Issue, at));
                    }
                }
                if live {
                    v.push((Item::Deadline, a.deadline));
                }
            }
            State::Stopped | State::FailedToStart | State::Crashed => {
                v.push((Item::Connect, after(i.last_connect, self.t.reconnect_every)));
                if has_m80d {
                    v.push((Item::Diag, after(i.last_diag_at, self.t.diagnose_every)));
                }
                if has_child {
                    v.push((Item::Child, after(i.last_child_at, self.t.reconnect_every)));
                }
            }
            State::WrongVersion => v.push((
                Item::Connect,
                after(i.last_connect, self.t.wrong_version_recheck),
            )),
        }
        v
    }

    fn has_any_child(&self) -> bool {
        self.child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// While no session runs: waits for what is due next and does it.
    async fn tick(self: &Arc<Self>) -> Option<Session> {
        let has_child = self.has_any_child();
        let next_at = self
            .with(|i| self.schedule(i, has_child))
            .into_iter()
            .map(|(_, at)| at)
            .min();
        match next_at {
            Some(at) if at <= Instant::now() => {}
            Some(at) => {
                tokio::select! {
                    _ = sleep_until(at) => {}
                    _ = self.kick.notified() => return None,
                }
            }
            None => {
                tokio::select! {
                    _ = sleep(self.t.reconnect_every) => {}
                    _ = self.kick.notified() => {}
                }
                return None;
            }
        }
        let now = Instant::now();
        let has_child = self.has_any_child();
        let item = self
            .with(|i| self.schedule(i, has_child))
            .into_iter()
            .filter(|(_, at)| *at <= now)
            .min_by_key(|(_, at)| *at)
            .map(|(it, _)| it)?;
        match item {
            Item::Connect => {
                self.with(|i| i.last_connect = Some(now));
                match self.connect(self.t.handshake).await {
                    Ok(Conn::Session(s)) => return Some(s),
                    Ok(Conn::WrongVersion) => {}
                    Err(()) => self.connect_failed().await,
                }
            }
            Item::Child => {
                self.with(|i| i.last_child_at = Some(now));
                let pid = self
                    .child
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .map(|c| c.pid());
                if let (Some(pid), Some(e)) = (pid, self.reap_child(None)) {
                    self.child_ended(pid, e).await;
                }
            }
            Item::Diag => {
                self.with(|i| i.last_diag_at = Some(now));
                if let Some(d) = self.diagnose(0).await {
                    self.on_diag(d).await;
                } else {
                    self.update(|_| ());
                }
            }
            Item::Issue => {
                let go = self.with(|i| {
                    i.attempt
                        .as_mut()
                        .filter(|a| !a.issued && !a.issuing)
                        .map(|a| a.issuing = true)
                        .is_some()
                });
                if go {
                    let me = self.clone();
                    tokio::spawn(async move {
                        let _g = me.ops.lock().await;
                        me.issue_start().await;
                    });
                }
            }
            Item::Deadline => self.attempt_timed_out().await,
        }
        None
    }

    async fn connect_failed(self: &Arc<Self>) {
        match self.with(|i| i.state) {
            // A `wrong_version` service went away: re-check, then the app starts its own.
            State::WrongVersion => {
                self.update(|i| i.go(Event::LostAny));
            }
            State::Checking => self.auto_start().await,
            _ => {}
        }
    }

    /// Issues the current attempt: macOS `m80d start --json`, elsewhere the bridge's own detached child
    /// (the caller holds `ops`).
    async fn issue_start(self: &Arc<Self>) {
        let Some(id) = self.with(|i| {
            i.attempt.as_mut().filter(|a| !a.issued).map(|a| {
                a.issuing = true;
                a.id
            })
        }) else {
            return;
        };
        let platform = self.env.platform;
        let Some(m80d) = self.m80d_path() else {
            let f = EndFacts {
                m80d_found: false,
                ..EndFacts::new(platform, Phase::Start)
            };
            self.fail_attempt(id, Event::StartFailed, classify(&f), None);
            return;
        };
        let confirm = self.t.confirm;
        let issued = |i: &mut Inner, pid: Option<u32>, fresh: bool| {
            if let Some(a) = i.attempt.as_mut().filter(|a| a.id == id) {
                a.issued = true;
                a.issuing = false;
                a.issue_at = None;
                a.at_ms = wall_ms();
                a.deadline = Instant::now() + confirm;
                a.known_pid = pid;
                a.fresh_job = fresh;
            }
        };
        if platform == Platform::Macos {
            match self
                .m80d_json(&["start", "--json"], self.t.command_timeout)
                .await
            {
                Ok(v) => {
                    let sr: Option<StartResult> = serde_json::from_value(v).ok();
                    let pid = sr.as_ref().and_then(|s| s.pid);
                    let fresh = sr
                        .as_ref()
                        .is_some_and(|s| matches!(s.how, StartHow::LoginItem | StartHow::Session));
                    self.update(|i| issued(i, pid, fresh));
                }
                Err(CmdError::Reported { kind, .. }) if kind == "not_answering" => {
                    // It runs but does not answer: a start that cannot be confirmed (rule 6).
                    let d = self.diagnose(0).await;
                    let f = self.with(|i| {
                        let mut f = self.start_facts(i, id, d.as_ref());
                        f.timed_out = true;
                        f.alive_pid = alive_pid(d.as_ref(), None);
                        f
                    });
                    self.fail_attempt(id, Event::StartFailed, classify(&f), d.as_ref());
                }
                Err(e) => {
                    let f = EndFacts {
                        spawn_error: Some(e.message()),
                        ..EndFacts::new(platform, Phase::Start)
                    };
                    self.fail_attempt(id, Event::StartFailed, classify(&f), None);
                }
            }
        } else {
            let runner = self.runner.clone();
            let stderr = self.env.spawn_stderr.clone();
            let args: Vec<String> = ["run", "--log-file", "default", "--started-by", "app"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect();
            let r =
                tokio::task::spawn_blocking(move || runner.spawn_detached(&m80d, &args, &stderr))
                    .await
                    .map_err(|e| std::io::Error::other(e.to_string()))
                    .and_then(|r| r);
            match r {
                Ok(child) => {
                    let pid = child.pid();
                    *self.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                    self.update(|i| issued(i, Some(pid), false));
                }
                Err(e) => {
                    let f = EndFacts {
                        spawn_error: Some(e.to_string()),
                        ..EndFacts::new(platform, Phase::Start)
                    };
                    self.fail_attempt(id, Event::StartFailed, classify(&f), None);
                }
            }
        }
        self.kick.notify_one();
    }

    /// The facts of the end of attempt `id` (phase `start`).
    fn start_facts(&self, i: &Inner, id: u64, d: Option<&Diagnosis>) -> EndFacts {
        let mut f = EndFacts::new(self.env.platform, Phase::Start);
        f.endpoint = i.endpoint.clone();
        let a = i.attempt.as_ref().filter(|a| a.id == id);
        f.known_pid = a.and_then(|a| a.known_pid);
        f.attempt_ms = a.map(|a| a.at_ms);
        if let Some(d) = d {
            let excl = a.and_then(|a| a.exclude_pid);
            f.exit_record = d.exit_record.clone().filter(|r| Some(r.pid) != excl);
            let launchd_is_ours = a.is_some_and(|a| a.fresh_job || a.launchd_seen_pid.is_some());
            f.launchd = d.launchd.clone().filter(|_| launchd_is_ours);
            f.config_path = d.config.path.clone();
            f.config = Some(d.config.clone());
        }
        f
    }

    /// Ends attempt `id` with `ev` (`start_failed`, `confirm_timeout`): `failed_to_start`.
    fn fail_attempt(self: &Arc<Self>, id: u64, ev: Event, r: Reason, d: Option<&Diagnosis>) {
        let gave_up_now = self.update(|i| {
            if i.attempt.as_ref().map(|a| a.id) != Some(id) {
                return false;
            }
            let was = i.counter.gave_up();
            i.attempt = None;
            if !i.go(ev) {
                return false;
            }
            i.reason = Some(r);
            // Whatever record is on disk now is seen; only another one is a new end.
            i.last_end = d
                .or(i.diag.as_ref())
                .and_then(|d| d.exit_record.as_ref())
                .map(|rec| (rec.pid, rec.ended_ms));
            i.fail_launchd_seen = None;
            !was && i.counter.gave_up()
        });
        if gave_up_now {
            self.give_up_stop();
        }
        self.kick.notify_one();
    }

    /// The bridge's child ended (Windows, Linux).
    async fn child_ended(self: &Arc<Self>, pid: u32, e: ExitInfo) {
        let Some(id) = self.with(|i| {
            i.attempt
                .as_ref()
                .filter(|a| a.known_pid == Some(pid))
                .map(|a| a.id)
        }) else {
            return;
        };
        let d = self.diagnose(0).await;
        let f = self.with(|i| {
            let mut f = self.start_facts(i, id, d.as_ref());
            f.process = Some(exit_of(e));
            f
        });
        self.fail_attempt(id, Event::StartFailed, classify(&f), d.as_ref());
    }

    async fn attempt_timed_out(self: &Arc<Self>) {
        let Some(id) = self.with(|i| {
            i.attempt
                .as_ref()
                .filter(|a| a.deadline <= Instant::now())
                .map(|a| a.id)
        }) else {
            return;
        };
        let d = self.diagnose(0).await;
        let f = self.with(|i| {
            let mut f = self.start_facts(i, id, d.as_ref());
            f.timed_out = true;
            let excl = i
                .attempt
                .as_ref()
                .filter(|a| a.id == id)
                .and_then(|a| a.exclude_pid);
            f.alive_pid = alive_pid(d.as_ref(), excl);
            f
        });
        self.fail_attempt(id, Event::ConfirmTimeout, classify(&f), d.as_ref());
    }

    async fn on_diag(self: &Arc<Self>, d: Diagnosis) {
        match self.with(|i| i.state) {
            State::Starting | State::Restarting => {
                let ended = self.with(|i| {
                    let a = i.attempt.as_mut()?;
                    if !(a.issued || a.issue_at.is_some()) {
                        return None;
                    }
                    if let Some(p) = d.launchd.as_ref().and_then(|ld| ld.pid) {
                        if Some(p) != a.exclude_pid {
                            a.launchd_seen_pid = Some(p);
                        }
                    }
                    ended_by_diag(a, &d).then_some(a.id)
                });
                if let Some(id) = ended {
                    let f = self.with(|i| self.start_facts(i, id, Some(&d)));
                    self.fail_attempt(id, Event::StartFailed, classify(&f), Some(&d));
                } else {
                    self.update(|_| ());
                }
            }
            State::FailedToStart => self.ended_again(&d),
            _ => self.update(|_| ()),
        }
    }

    /// `failed_to_start` while launchd keeps retrying the job: a new failed exit is counted.
    fn ended_again(self: &Arc<Self>, d: &Diagnosis) {
        let platform = self.env.platform;
        let gave_up_now = self.update(|i| {
            if i.state != State::FailedToStart {
                return false;
            }
            let mut new_end: Option<Reason> = None;
            if let Some(r) = &d.exit_record {
                if r.code != 0 && Some((r.pid, r.ended_ms)) != i.last_end {
                    new_end = Some(from_record(r));
                    i.last_end = Some((r.pid, r.ended_ms));
                    i.fail_launchd_seen = None;
                }
            }
            if new_end.is_none() {
                if let Some(ld) = &d.launchd {
                    match ld.pid {
                        Some(p) => i.fail_launchd_seen = Some(p),
                        None => {
                            if i.fail_launchd_seen.take().is_some() {
                                new_end =
                                    ld.last_exit
                                        .filter(|le| ended_badly(platform, le))
                                        .map(|le| {
                                            from_status(
                                                platform,
                                                Phase::Start,
                                                &le,
                                                super::types::ReasonSource::Launchd,
                                            )
                                        });
                            }
                        }
                    }
                }
            }
            let Some(r) = new_end else {
                return false;
            };
            if i.counter.gave_up() {
                i.reason = Some(r);
                return false;
            }
            let ev = if i.counter.would_reach_limit(Instant::now()) {
                Event::EndedAgainLimit
            } else {
                Event::EndedAgain
            };
            i.go(ev);
            i.reason = Some(r);
            ev == Event::EndedAgainLimit
        });
        if gave_up_now {
            self.give_up_stop();
        }
    }

    /// The crash loop gave up: macOS also unloads launchd's job (`m80d stop`, i.e. `launchctl bootout`),
    /// so launchd stops retrying. Elsewhere nothing restarts the service but the app.
    fn give_up_stop(self: &Arc<Self>) {
        if self.env.platform != Platform::Macos {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            let _g = me.ops.lock().await;
            let ms = me.t.stop_grace.as_millis().to_string();
            let _ = me
                .m80d_json(&["stop", "--json", "--timeout-ms", &ms], me.stop_limit())
                .await;
            me.update(|_| ());
        });
    }

    fn stop_limit(&self) -> Duration {
        // `--timeout-ms`, then launchd's or the signal's own wait, with room to spare.
        self.t.stop_grace * 2 + Duration::from_secs(5)
    }

    // ---- the app commands ------------------------------------------------------------------------------------

    async fn wait_settled(&self, id: u64) {
        let mut rx = self.changed.subscribe();
        let limit =
            Instant::now() + self.t.confirm + self.t.launchd_restart_wait + Duration::from_secs(30);
        loop {
            if self.with(|i| i.attempt.as_ref().map(|a| a.id) != Some(id)) {
                return;
            }
            tokio::select! {
                r = rx.changed() => if r.is_err() { return },
                _ = sleep_until(limit) => return,
            }
        }
    }

    /// The first half of Stop and Restart: `m80d stop` (or `service.stop` when the app has no m80d), then
    /// waits for the connection to end (the caller holds `ops`).
    async fn stop_half(&self) {
        let client = self.update(|i| {
            i.stopping = true;
            let c = i.session.as_ref().map(|s| s.client.clone());
            if c.is_some() {
                i.expect_end = true;
            }
            c
        });
        let ms = self.t.stop_grace.as_millis().to_string();
        let r = self
            .m80d_json(&["stop", "--json", "--timeout-ms", &ms], self.stop_limit())
            .await;
        if let (Err(CmdError::NotFound), Some(c)) = (r, &client) {
            let _ = timeout(
                self.t.stop_grace,
                c.call_raw(m80_ipc::api::service::method::SERVICE_STOP, json!({})),
            )
            .await;
        }
        if client.is_some() {
            let mut rx = self.changed.subscribe();
            let limit = Instant::now() + Duration::from_secs(2);
            while self.with(|i| i.session.is_some()) {
                tokio::select! {
                    r = rx.changed() => if r.is_err() { break },
                    _ = sleep_until(limit) => break,
                }
            }
        }
        self.with(|i| i.expect_end = false);
    }

    /// `start_service`: the result once the attempt has settled.
    pub async fn start(self: &Arc<Self>) -> ServiceLifecycle {
        let _g = self.ops.lock().await;
        if !self.allowed(Action::Start) {
            return self.state();
        }
        if self.m80d_path().is_none() {
            self.resolve_m80d().await;
        }
        let confirm = self.t.confirm;
        let id = self.update(|i| {
            if !i.go(Event::StartRequested) {
                return None;
            }
            i.reason = None;
            Some(i.new_attempt(confirm, None))
        });
        let Some(id) = id else {
            return self.state();
        };
        self.kick.notify_one();
        self.issue_start().await;
        self.wait_settled(id).await;
        self.state()
    }

    /// `stop_service`: `stopped` with `stopped_by_user`.
    pub async fn stop(self: &Arc<Self>) -> ServiceLifecycle {
        let _g = self.ops.lock().await;
        if !self.allowed(Action::Stop) {
            return self.state();
        }
        self.stop_half().await;
        self.update(|i| {
            i.stopping = false;
            if i.session.is_none() && i.go(Event::StopDone) {
                i.reason = Some(reason::stopped_by_user());
            }
        });
        self.kick.notify_one();
        self.state()
    }

    /// `restart_service`: `m80d stop`, then start; the result once settled.
    pub async fn restart(self: &Arc<Self>) -> ServiceLifecycle {
        let _g = self.ops.lock().await;
        if !self.allowed(Action::Restart) {
            return self.state();
        }
        // `stopping` in the same change, so the session cannot take the service back before the stop.
        let ok = self.update(|i| {
            i.go(Event::RestartRequested) && {
                i.reason = None;
                i.stopping = true;
                self.bridge.set_confirmed(None);
                true
            }
        });
        if !ok {
            return self.state();
        }
        self.stop_half().await;
        let confirm = self.t.confirm;
        let id = self.update(|i| {
            i.stopping = false;
            // Still connected: the stop did not end it, and the session takes it back.
            (i.session.is_none()).then(|| i.new_attempt(confirm, None))
        });
        self.kick.notify_one();
        match id {
            Some(id) => {
                self.issue_start().await;
                self.wait_settled(id).await;
            }
            None => {
                let mut rx = self.changed.subscribe();
                let limit = Instant::now() + Duration::from_secs(2);
                while self.with(|i| i.state == State::Restarting) {
                    tokio::select! {
                        r = rx.changed() => if r.is_err() { break },
                        _ = sleep_until(limit) => break,
                    }
                }
            }
        }
        self.state()
    }

    /// fw-update FU-C1 (`docs/contracts/fw-update/ipc.md` §3): the bridge's `fw` relay says whether the confirmed
    /// service runs a firmware-update job (`FwStatus.job` without a `result`). While it does, `actions` lacks
    /// `restart` and `stop`, so `restart_service` and `stop_service` change nothing (lifecycle `ipc.md` §3: a command
    /// whose action is not in `actions` changes nothing). The fact belongs to the connection: a new one starts
    /// without it, and without a connection this does nothing.
    pub fn set_fw_job(&self, running: bool) {
        let changed = self.with(|i| match i.session.as_mut() {
            Some(s) if s.fw_job != running => {
                s.fw_job = running;
                true
            }
            _ => false,
        });
        if changed {
            self.changed.send_modify(|v| *v = v.wrapping_add(1));
        }
    }

    /// `login_item` (`health` `unknown` when the app has no m80d).
    pub async fn login_item(&self) -> LoginItem {
        self.login_item_cmd("status")
            .await
            .unwrap_or_else(|_| LoginItem::unknown())
    }

    /// `set_login_item {"enabled"}`: `m80d login-item on` / `off`.
    pub async fn set_login_item(&self, enabled: bool) -> Result<LoginItem, UiError> {
        let _g = self.ops.lock().await;
        self.login_item_cmd(if enabled { "on" } else { "off" })
            .await
            .map_err(|e| UiError::Internal {
                message: e.message(),
            })
    }

    /// `use_this_copy`: `m80d login-item repair`.
    pub async fn use_this_copy(&self) -> Result<LoginItem, UiError> {
        let _g = self.ops.lock().await;
        self.login_item_cmd("repair")
            .await
            .map_err(|e| UiError::Internal {
                message: e.message(),
            })
    }

    /// `service_log {"lines"?}` (1–500, default 200; outside: clamped).
    pub async fn service_log(&self, lines: Option<u32>) -> LogTail {
        let n = lines.unwrap_or(LOG_LINES_DEFAULT).clamp(1, LOG_LINES_MAX);
        match self.diagnose(n).await {
            Some(d) => d.log,
            None => LogTail {
                path: self.env.spawn_stderr.display().to_string(),
                exists: self.env.spawn_stderr.is_file(),
                lines: Vec::new(),
                truncated: false,
            },
        }
    }

    /// `reveal {"what"}`: the path is the bridge's own (from `m80d diagnose`), never the webview's.
    pub async fn reveal(&self, what: RevealWhat) -> Result<Value, UiError> {
        let internal = |m: &str| UiError::Internal {
            message: m.to_owned(),
        };
        let d = self.diagnose(0).await;
        let path: PathBuf = match what {
            RevealWhat::Log => match &d {
                Some(d) if d.log.exists && !d.log.path.is_empty() => PathBuf::from(&d.log.path),
                None if self.env.spawn_stderr.is_file() => self.env.spawn_stderr.clone(),
                _ => return Err(internal("the service writes no log file")),
            },
            RevealWhat::Config => match &d {
                Some(d) if !d.config.path.is_empty() && Path::new(&d.config.path).is_file() => {
                    PathBuf::from(&d.config.path)
                }
                _ => return Err(internal("there is no configuration file")),
            },
        };
        let runner = self.runner.clone();
        tokio::task::spawn_blocking(move || runner.reveal(&path))
            .await
            .map_err(|e| internal(&e.to_string()))?
            .map_err(|e| internal(&e.to_string()))?;
        Ok(json!({}))
    }

    /// `service_details`: the "Copy details" text.
    pub async fn service_details(&self) -> Value {
        let d = self.diagnose(DETAILS_LOG_LINES).await;
        json!({"text": details_text(&self.state(), d.as_ref())})
    }

    /// `ack_notice`: the notice is cleared (in the state file too).
    pub async fn ack_notice(&self) -> ServiceLifecycle {
        let f = self.update(|i| {
            i.notice = None;
            i.state_file.as_mut().map(|f| {
                f.notice = None;
                f.clone()
            })
        });
        if let Some(f) = f {
            let _ = self.store(&f);
        }
        self.state()
    }

    /// `dismiss_incident`: the incident is cleared; the running service's pid is remembered, so the same
    /// run's end is not shown again at the next app start.
    pub async fn dismiss_incident(&self) -> ServiceLifecycle {
        let f = self.update(|i| {
            i.incident = None;
            let pid = i
                .session
                .as_ref()
                .map(|s| s.pid)
                .or(i.service.as_ref().map(|s| s.pid));
            i.state_file.as_mut().map(|f| {
                if pid.is_some() {
                    f.incident_ack_pid = pid;
                }
                f.clone()
            })
        });
        if let Some(f) = f {
            let _ = self.store(&f);
        }
        self.state()
    }
}

/// A live process that does not answer: launchd's job's, else the lock file's.
fn alive_pid(d: Option<&Diagnosis>, exclude: Option<u32>) -> Option<u32> {
    let d = d?;
    d.launchd
        .as_ref()
        .and_then(|ld| ld.pid)
        .or(d.lock.pid.filter(|_| d.lock.alive))
        .filter(|p| Some(*p) != exclude)
}

/// Whether `m80d diagnose` shows the attempt's process ended.
fn ended_by_diag(a: &Attempt, d: &Diagnosis) -> bool {
    if let Some(r) = &d.exit_record {
        if Some(r.pid) != a.exclude_pid {
            let mine = match a.known_pid {
                Some(p) => r.pid == p,
                None => r.ended_ms >= a.at_ms.saturating_sub(1000),
            };
            if mine {
                return true;
            }
        }
    }
    // launchd's job ran for this attempt and runs no more: it showed a pid during the attempt, or it was
    // just bootstrapped and its status is a failure (a clean exit 0 leaves a `stopped` record instead).
    if let Some(ld) = d
        .launchd
        .as_ref()
        .filter(|ld| ld.loaded && ld.pid.is_none())
    {
        if let Some(st) = &ld.last_exit {
            let failed = !matches!(st, LastExit::Code { code: 0 });
            if a.launchd_seen_pid.is_some() || (a.fresh_job && failed) {
                return true;
            }
        }
    }
    a.known_pid
        .is_some_and(|p| d.lock.pid == Some(p) && !d.lock.alive)
}
