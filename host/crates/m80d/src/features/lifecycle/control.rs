//! The control subcommands `m80d start`, `stop` and `diagnose` (`docs/contracts/lifecycle/ipc.md`
//! §2), as functions of [`LifecycleEnv`] returning the values `--json` prints. None of them loads
//! or needs a valid `config.toml` (`diagnose` reports one that is broken); none writes the exit
//! record; the only commands they run are the `launchctl` ones of `fixtures/launchd_commands.json`
//! (and `reg query` through the login item), always through `env.runner`.

use std::path::Path;
use std::time::Duration;

use m80_ipc::api::service::ExitRecord;
use m80_ipc::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::time::Instant;

use crate::config::Config;
use crate::install::{launchd, with_program, APP_ARGS};

use super::env::{LifecycleEnv, Platform};
use super::launchctl::{self, LaunchdJob};
use super::log_tail::{self, LogTail};
use super::login_item::{self, read_item, LoginItemStatus};

/// How long the endpoint may take to answer `status` (start, stop, diagnose).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
/// `m80d stop --timeout-ms` default, and its range.
pub const STOP_TIMEOUT_DEFAULT_MS: u64 = 5000;
/// The smallest and largest `--timeout-ms`.
pub const STOP_TIMEOUT_RANGE_MS: (u64, u64) = (100, 60_000);
/// After SIGTERM, how long the process may take before SIGKILL.
pub const SIGTERM_GRACE: Duration = Duration::from_secs(2);
/// `m80d diagnose --log-lines` default.
pub const LOG_LINES_DEFAULT: usize = 20;
/// Polling interval while waiting for a stop.
const POLL: Duration = Duration::from_millis(50);

/// The `kind` of a control subcommand's error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// No login item on this system.
    Unsupported,
    /// A file or command failed.
    Io,
    /// `repair` without an item.
    NoItem,
    /// launchd runs the service, but its endpoint does not answer (`start`).
    NotAnswering,
    /// The service could not be spawned (`start`).
    Spawn,
    /// The command line is not understood.
    Usage,
}

/// A control subcommand's failure: `--json` prints `{"error": {"kind", "message"}}` and exits 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct CmdError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CmdError {
    /// A failure of `kind`.
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> CmdError {
        CmdError {
            kind,
            message: message.into(),
        }
    }

    /// An I/O failure (its text names the file).
    pub fn io(e: std::io::Error) -> CmdError {
        CmdError::new(ErrorKind::Io, e.to_string())
    }

    /// No login item on this system.
    pub fn unsupported() -> CmdError {
        CmdError::new(
            ErrorKind::Unsupported,
            "Start at login is not supported on this system",
        )
    }

    /// `repair` without an item.
    pub fn no_item() -> CmdError {
        CmdError::new(ErrorKind::NoItem, "there is no login item to repair")
    }

    /// What `--json` prints.
    pub fn to_json(&self) -> Value {
        json!({"error": self})
    }
}

/// `m80d start` → `how`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartHow {
    /// The endpoint answered: nothing was started.
    AlreadyRunning,
    /// launchd started the login item's job.
    LoginItem,
    /// launchd started the session job.
    Session,
    /// A detached process.
    Spawned,
}

/// What `m80d start --json` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartResult {
    pub how: StartHow,
    /// The running (`already_running`) or spawned process; null when launchd starts it.
    pub pid: Option<u32>,
    /// A login item with a missing program was repaired first.
    pub repaired: bool,
}

/// `m80d stop` → `how`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopHow {
    /// `service.stop` over IPC.
    Ipc,
    /// `launchctl bootout`.
    Launchd,
    /// SIGTERM (then SIGKILL) to the lock holder; Windows: TerminateProcess.
    Signal,
    /// Nothing runs.
    NotRunning,
}

/// What `m80d stop --json` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopResult {
    pub how: StopHow,
    pub pid: Option<u32>,
}

/// `Diagnosis.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockInfo {
    pub path: String,
    /// The pid the lock file records.
    pub pid: Option<u32>,
    /// That process exists.
    pub alive: bool,
}

/// `Diagnosis.config`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigCheck {
    pub path: String,
    /// Parsed and validated as `m80d run` would (a missing file is ok).
    pub ok: bool,
    /// The full message.
    pub error: Option<String>,
    pub line: Option<u32>,
}

/// What `m80d diagnose --json` prints (`ipc.md` §2 `Diagnosis`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnosis {
    /// 1.
    pub v: u32,
    pub version: String,
    pub exe: String,
    pub endpoint: String,
    pub answering: bool,
    pub pid: Option<u32>,
    pub lock: LockInfo,
    /// macOS: the job as `launchctl list` shows it; null elsewhere.
    pub launchd: Option<LaunchdJob>,
    pub exit_record: Option<ExitRecord>,
    pub config: ConfigCheck,
    pub log: LogTail,
    pub login_item: LoginItemStatus,
}

/// What `status` told about the running service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub pid: Option<u32>,
    pub log_path: Option<String>,
}

/// `status` on `endpoint`, answered within `timeout`; None when nothing answers. Read loosely (a
/// service of another version answers too).
pub async fn probe(endpoint: &str, timeout: Duration) -> Option<Answer> {
    let ask = async {
        let c = Client::connect(endpoint).await.ok()?;
        c.call_raw(m80_ipc::api::method::STATUS, json!({})).await.ok()
    };
    let v = tokio::time::timeout(timeout, ask).await.ok()??;
    let service = &v["service"];
    Some(Answer {
        pid: service["pid"].as_u64().and_then(|p| u32::try_from(p).ok()),
        log_path: service["log_path"].as_str().map(str::to_owned),
    })
}

/// `service.stop` on `endpoint`, answered within `timeout`.
async fn request_stop(endpoint: &str, timeout: Duration) -> bool {
    let ask = async {
        let c = Client::connect(endpoint).await.ok()?;
        c.call_raw(m80_ipc::api::service::method::SERVICE_STOP, json!({}))
            .await
            .ok()
    };
    matches!(tokio::time::timeout(timeout, ask).await, Ok(Some(_)))
}

fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

/// Waits until `endpoint` refuses connections (the service closed it), at most until `deadline`;
/// whether it did. A service that accepts but does not answer is not gone.
async fn gone(endpoint: &str, deadline: Instant) -> bool {
    loop {
        let connect = m80_ipc::local::connect(endpoint);
        match tokio::time::timeout(left(deadline).max(POLL), connect).await {
            Ok(Err(_)) => return true,
            Ok(Ok(stream)) => drop(stream),
            Err(_) => {}
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL).await;
    }
}

fn macos_uid(env: &LifecycleEnv) -> Option<u32> {
    (env.platform == Platform::Macos).then_some(env.uid).flatten()
}

/// Runs `argv`; whether it exited 0.
fn run_ok(env: &LifecycleEnv, argv: &[String]) -> bool {
    matches!(env.runner.run(argv), Ok(o) if o.ok())
}

/// `m80d start` (README "How the app starts the service"), in this order:
/// 1. the endpoint answers `status` within 1 s → `already_running`;
/// 2. macOS: launchd runs the job (a pid) without an answer → error `not_answering`;
/// 3. macOS with a login item: a missing program is repaired first; `launchctl bootout` (ignored),
///    `launchctl bootstrap` of the login item → `login_item` (refused: on to 4);
/// 4. macOS: the session job (`<data dir>/launchd/dev.m80.m80d.plist` with `--started-by app`),
///    `launchctl bootstrap` → `session` (refused: on to 5);
/// 5. `<this m80d> run --log-file default --started-by app`, detached → `spawned` (Windows and Linux:
///    the only way). Error kind `spawn`.
///
/// It does not wait for the service to answer.
pub async fn start(env: &LifecycleEnv) -> Result<StartResult, CmdError> {
    if let Some(a) = probe(&env.endpoint, PROBE_TIMEOUT).await {
        return Ok(StartResult {
            how: StartHow::AlreadyRunning,
            pid: a.pid,
            repaired: false,
        });
    }
    let mut repaired = false;
    if let Some(uid) = macos_uid(env) {
        let job = launchctl::job(env.runner.as_ref());
        if let Some(pid) = job.pid {
            return Err(CmdError::new(
                ErrorKind::NotAnswering,
                format!(
                    "the service runs (pid {pid}) but does not answer at {}",
                    env.endpoint
                ),
            ));
        }
        let mut booted_out = false;
        let mut bootout = |env: &LifecycleEnv| {
            if !booted_out {
                // errors ignored: it clears a job loaded from an older plist (or nothing)
                let _ = env.runner.run(&launchctl::bootout_argv(uid));
                booted_out = true;
            }
        };
        if let (Some((args, exists)), Some(plist)) = (read_item(env), env.login_item.location()) {
            let mut usable = true;
            if !exists {
                usable = env
                    .login_item
                    .write(&login_item::repaired_args(env, args))
                    .is_ok();
                repaired = usable;
            }
            if usable {
                bootout(env);
                if run_ok(env, &launchctl::bootstrap_argv(uid, &plist)) {
                    return Ok(StartResult {
                        how: StartHow::LoginItem,
                        pid: None,
                        repaired,
                    });
                }
            }
        }
        let session = env.session_plist_path();
        let text = launchd::plist(&with_program(&env.exe_text(), &APP_ARGS), &env.plist_log_path());
        if write_file(&session, &text).is_ok() {
            bootout(env);
            if run_ok(
                env,
                &launchctl::bootstrap_argv(uid, &session.display().to_string()),
            ) {
                return Ok(StartResult {
                    how: StartHow::Session,
                    pid: None,
                    repaired,
                });
            }
        }
    }
    let argv = with_program(&env.exe_text(), &APP_ARGS);
    match env.spawner.spawn_detached(&argv, &env.log_file) {
        Ok(pid) => Ok(StartResult {
            how: StartHow::Spawned,
            pid: Some(pid),
            repaired,
        }),
        Err(e) => Err(CmdError::new(
            ErrorKind::Spawn,
            format!("cannot start {}: {e}", env.exe.display()),
        )),
    }
}

fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, text)
}

/// The lock holder's pid: the recorded pid while the lock is held (a stale pid is never returned).
fn lock_holder(env: &LifecycleEnv) -> Option<u32> {
    let path = env.lock_path();
    if !crate::instance::is_held(&path).unwrap_or(false) {
        return None;
    }
    crate::instance::recorded_pid(&path).filter(|p| env.spawner.alive(*p))
}

/// SIGTERM, up to 2 s, then SIGKILL.
async fn terminate(env: &LifecycleEnv, pid: u32) -> Result<(), CmdError> {
    env.spawner.signal(pid, false).map_err(CmdError::io)?;
    let until = Instant::now() + SIGTERM_GRACE;
    while env.spawner.alive(pid) {
        if Instant::now() >= until {
            env.spawner.signal(pid, true).map_err(CmdError::io)?;
            break;
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(())
}

/// `m80d stop` (`ipc.md` §2): 1. `service.stop` over IPC, then until the endpoint stops answering
/// and (macOS) `launchctl list` shows no pid for the label, at most `timeout` → `ipc`. 2. No answer
/// or still running: macOS with the label loaded → `launchctl bootout` (launchd sends SIGTERM, then
/// SIGKILL) → `launchd`; else the lock holder: SIGTERM, 2 s, SIGKILL → `signal`. 3. Nothing runs →
/// `not_running`. `timeout` is clamped to 100–60000 ms.
pub async fn stop(env: &LifecycleEnv, timeout: Duration) -> Result<StopResult, CmdError> {
    let (lo, hi) = STOP_TIMEOUT_RANGE_MS;
    let timeout = timeout.clamp(Duration::from_millis(lo), Duration::from_millis(hi));
    let deadline = Instant::now() + timeout;
    let answer = probe(&env.endpoint, PROBE_TIMEOUT.min(timeout)).await;
    let mut pid = answer.as_ref().and_then(|a| a.pid);
    let ipc_ok = match answer {
        Some(_) => {
            request_stop(&env.endpoint, PROBE_TIMEOUT.min(left(deadline)).max(POLL)).await
                && gone(&env.endpoint, deadline).await
        }
        None => false,
    };
    let mut bootout_failed = None;
    if let Some(uid) = macos_uid(env) {
        let mut job = launchctl::job(env.runner.as_ref());
        if ipc_ok {
            while job.pid.is_some() && Instant::now() < deadline {
                tokio::time::sleep(POLL).await;
                job = launchctl::job(env.runner.as_ref());
            }
            if job.pid.is_none() {
                return Ok(StopResult {
                    how: StopHow::Ipc,
                    pid,
                });
            }
        }
        if job.loaded {
            let argv = launchctl::bootout_argv(uid);
            let r = env.runner.run(&argv);
            if matches!(&r, Ok(o) if o.ok()) {
                return Ok(StopResult {
                    how: StopHow::Launchd,
                    pid: pid.or(job.pid),
                });
            }
            pid = pid.or(job.pid);
            bootout_failed = Some(launchctl::failure_text(&argv, &r));
        }
    } else if ipc_ok {
        return Ok(StopResult {
            how: StopHow::Ipc,
            pid,
        });
    }
    // the lock holder, else the process that answered on the endpoint (it named its own pid)
    let holder = lock_holder(env).or(pid.filter(|p| env.spawner.alive(*p)));
    if let Some(holder) = holder {
        terminate(env, holder).await?;
        return Ok(StopResult {
            how: StopHow::Signal,
            pid: Some(holder),
        });
    }
    match bootout_failed {
        Some(msg) if probe(&env.endpoint, PROBE_TIMEOUT).await.is_some() => {
            Err(CmdError::new(ErrorKind::Io, msg))
        }
        Some(_) => Ok(StopResult {
            how: StopHow::Launchd,
            pid,
        }),
        None => Ok(StopResult {
            how: StopHow::NotRunning,
            pid: None,
        }),
    }
}

/// `Diagnosis.config` for `path`.
pub fn check_config(path: &Path) -> ConfigCheck {
    match Config::load_located(path) {
        Ok(_) => ConfigCheck {
            path: path.display().to_string(),
            ok: true,
            error: None,
            line: None,
        },
        Err(f) => ConfigCheck {
            path: path.display().to_string(),
            ok: false,
            error: Some(f.message),
            line: f.line,
        },
    }
}

/// `m80d diagnose` (`ipc.md` §2 `Diagnosis`): what is known about the service without starting,
/// stopping or locking anything. Never fails. `lines` is clamped to 0–500.
pub async fn diagnose(env: &LifecycleEnv, lines: usize) -> Diagnosis {
    let answer = probe(&env.endpoint, PROBE_TIMEOUT).await;
    let lock_path = env.lock_path();
    // never takes the lock (a probe could make a starting m80d fail with already_running)
    let lock_pid = crate::instance::recorded_pid(&lock_path);
    let log_path = answer
        .as_ref()
        .and_then(|a| a.log_path.clone())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| env.log_file.clone());
    let login_item = login_item::status(env).unwrap_or_else(|_| LoginItemStatus {
        supported: env.login_item.supported(),
        enabled: false,
        path: env.login_item.location(),
        program: None,
        health: login_item::Health::Unknown,
        mechanism: None,
    });
    Diagnosis {
        v: 1,
        version: env!("CARGO_PKG_VERSION").into(),
        exe: env.exe_text(),
        endpoint: env.endpoint.clone(),
        answering: answer.is_some(),
        pid: answer.as_ref().and_then(|a| a.pid),
        lock: LockInfo {
            path: lock_path.display().to_string(),
            pid: lock_pid,
            alive: lock_pid.is_some_and(|p| env.spawner.alive(p)),
        },
        launchd: launchctl::job_of(env),
        exit_record: super::exit::read(&env.exit_record_path()),
        config: check_config(&env.config_path),
        log: log_tail::tail(&log_path, lines),
        login_item,
    }
}

impl StartResult {
    /// For people.
    pub fn text(&self) -> String {
        let how = match self.how {
            StartHow::AlreadyRunning => "the service is already running".to_string(),
            StartHow::LoginItem => "started through the login item (launchd)".to_string(),
            StartHow::Session => "started as a launchd session job".to_string(),
            StartHow::Spawned => "started".to_string(),
        };
        let pid = self.pid.map(|p| format!(" (pid {p})")).unwrap_or_default();
        let rep = if self.repaired {
            "; the login item now starts this m80d"
        } else {
            ""
        };
        format!("{how}{pid}{rep}\n")
    }
}

impl StopResult {
    /// For people.
    pub fn text(&self) -> String {
        let pid = self.pid.map(|p| format!(" (pid {p})")).unwrap_or_default();
        match self.how {
            StopHow::Ipc => format!("stopped{pid}\n"),
            StopHow::Launchd => format!("stopped through launchd{pid}\n"),
            StopHow::Signal => format!("stopped by a signal{pid}\n"),
            StopHow::NotRunning => "the service is not running\n".into(),
        }
    }
}

impl Diagnosis {
    /// For people: the same facts as `--json`.
    pub fn text(&self) -> String {
        let mut s = format!("m80d {} ({})\n", self.version, self.exe);
        let running = match (self.answering, self.pid) {
            (true, Some(p)) => format!("running, pid {p}"),
            (true, None) => "running".into(),
            (false, _) => "not answering".into(),
        };
        s.push_str(&format!("Service: {running} at {}\n", self.endpoint));
        s.push_str(&format!(
            "Lock: {}{}\n",
            self.lock.path,
            match self.lock.pid {
                Some(p) if self.lock.alive => format!(" (pid {p}, alive)"),
                Some(p) => format!(" (pid {p}, ended)"),
                None => String::new(),
            }
        ));
        if let Some(j) = &self.launchd {
            let last = match j.last_exit {
                Some(launchctl::LastExit::Code(c)) => format!(", last exit code {c}"),
                Some(launchctl::LastExit::Signal(n)) => format!(", last ended by signal {n}"),
                None => String::new(),
            };
            match (j.loaded, j.pid) {
                (false, _) => s.push_str(&format!("launchd: {} not loaded\n", j.label)),
                (true, Some(p)) => s.push_str(&format!("launchd: {} running, pid {p}{last}\n", j.label)),
                (true, None) => s.push_str(&format!("launchd: {} loaded, not running{last}\n", j.label)),
            }
        }
        if let Some(r) = &self.exit_record {
            s.push_str(&format!(
                "Last exit: pid {} code {} ({:?}): {}\n",
                r.pid, r.code, r.reason, r.message
            ));
        }
        match &self.config.error {
            None => s.push_str(&format!("Config: {} (ok)\n", self.config.path)),
            Some(e) => s.push_str(&format!("Config: {} (invalid)\n  {e}\n", self.config.path)),
        }
        s.push_str(&self.login_item.text());
        if self.log.exists {
            s.push_str(&format!("Log: {}, last {} lines:\n", self.log.path, self.log.lines.len()));
            for l in &self.log.lines {
                s.push_str(&format!("  {l}\n"));
            }
        } else {
            s.push_str(&format!("Log: {} (none)\n", self.log.path));
        }
        s
    }
}
