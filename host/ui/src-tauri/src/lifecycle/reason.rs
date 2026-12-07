//! Why the service is not running: the rule of README "Why it is not running" (normative, in order) and
//! the texts of "Reason kinds" (`fixtures/reason_cases.json` runs every case).

use m80_ipc::api::service::{ExitReason, ExitRecord};
use serde::Deserialize;

use super::env::Platform;
use super::types::{
    ConfigCheck, ExitDesc, LastExit, LaunchdInfo, Reason, ReasonKind, ReasonSource,
};

/// `Reason.text` templates (`fixtures/reason_cases.json` `texts`; *decided by the design*,
/// `design/screens/desktop/states.md` "Reason sentences": no signal or exit code in the sentence, which
/// the details view gives from `Reason.exit`; apostrophes typographic, U+2019).
pub mod text {
    pub const NOT_FOUND: &str =
        "This app’s copy of the service is missing. Reinstall MASS80 Manager.";
    pub const SPAWN_FAILED: &str = "The service could not be started: {error}.";
    pub const SPAWN_FAILED_LAUNCHD: &str = "macOS could not run the service’s program.";
    pub const NO_ANSWER: &str = "The service started but did not answer within 10 seconds.";
    pub const ALREADY_RUNNING: &str =
        "Another copy of the service is already running (process {pid}).";
    pub const ALREADY_RUNNING_NOPID: &str = "Another copy of the service is already running.";
    pub const CONFIG_INVALID: &str =
        "The service’s configuration file has a mistake on line {line}.";
    pub const CONFIG_INVALID_NOLINE: &str = "The service’s configuration file could not be used.";
    pub const SOCKET: &str = "The service could not open its connection for apps.";
    pub const FAILED: &str = "The service stopped while starting.";
    pub const USAGE: &str = "The service was started with options it does not understand.";
    pub const PANIC: &str = "The service hit an internal error and stopped.";
    pub const CRASHED: &str = "The service crashed.";
    pub const KILLED: &str = "The service was force-quit by the system or another program.";
    pub const TERMINATED: &str = "The service was ended by the system or another program.";
    pub const EXITED: &str = "The service ended with error code {code}.";
    pub const STOPPED: &str = "The service was stopped outside the app.";
    pub const STOPPED_BY_USER: &str = "You stopped the service.";
    pub const UNKNOWN: &str = "The service stopped without saying why.";
    /// The running service speaks a higher app protocol than this app's `API_MAJOR`.
    pub const WRONG_API: &str =
        "The running service (version {version}) is newer than this app works with.";
    /// The running service speaks a lower app protocol than this app's `API_MAJOR`.
    pub const WRONG_API_OLDER: &str =
        "The running service (version {version}) is older than this app works with.";
    pub const NOT_RESPONDING: &str = "The service is running but has stopped answering.";

    /// Every template by its `texts` key (tests compare them with the fixture).
    pub const ALL: &[(&str, &str)] = &[
        ("not_found", NOT_FOUND),
        ("spawn_failed", SPAWN_FAILED),
        ("spawn_failed_launchd", SPAWN_FAILED_LAUNCHD),
        ("no_answer", NO_ANSWER),
        ("already_running", ALREADY_RUNNING),
        ("already_running_nopid", ALREADY_RUNNING_NOPID),
        ("config_invalid", CONFIG_INVALID),
        ("config_invalid_noline", CONFIG_INVALID_NOLINE),
        ("socket", SOCKET),
        ("failed", FAILED),
        ("usage", USAGE),
        ("panic", PANIC),
        ("crashed", CRASHED),
        ("killed", KILLED),
        ("terminated", TERMINATED),
        ("exited", EXITED),
        ("stopped", STOPPED),
        ("stopped_by_user", STOPPED_BY_USER),
        ("unknown", UNKNOWN),
        ("wrong_api", WRONG_API),
        ("wrong_api_older", WRONG_API_OLDER),
        ("not_responding", NOT_RESPONDING),
    ];
}

/// The longest `Reason.detail`, in bytes.
pub const DETAIL_MAX: usize = 2048;

/// The crash signals (README rule 4).
pub const CRASH_SIGNALS: &[&str] = &[
    "SIGILL", "SIGTRAP", "SIGABRT", "SIGFPE", "SIGBUS", "SIGSEGV", "SIGSYS",
];

/// Windows exception codes from 0xC0000000 with a name (`fixtures/reason_cases.json` `windows_crashes`).
pub const WINDOWS_CRASHES: &[(i64, &str)] = &[
    (0xC000_0005, "access violation"),
    (0xC000_001D, "illegal instruction"),
    (0xC000_00FD, "stack overflow"),
    (0xC000_0409, "stack buffer overrun"),
];

/// A signal's name on `platform` (`fixtures/reason_cases.json` `signals`), else `signal <n>`.
pub fn signal_name(platform: Platform, n: u32) -> String {
    let known: &[(u32, &str)] = match platform {
        Platform::Macos => &[
            (1, "SIGHUP"),
            (2, "SIGINT"),
            (3, "SIGQUIT"),
            (4, "SIGILL"),
            (5, "SIGTRAP"),
            (6, "SIGABRT"),
            (8, "SIGFPE"),
            (9, "SIGKILL"),
            (10, "SIGBUS"),
            (11, "SIGSEGV"),
            (12, "SIGSYS"),
            (13, "SIGPIPE"),
            (15, "SIGTERM"),
        ],
        Platform::Linux => &[
            (1, "SIGHUP"),
            (2, "SIGINT"),
            (3, "SIGQUIT"),
            (4, "SIGILL"),
            (5, "SIGTRAP"),
            (6, "SIGABRT"),
            (7, "SIGBUS"),
            (8, "SIGFPE"),
            (9, "SIGKILL"),
            (11, "SIGSEGV"),
            (13, "SIGPIPE"),
            (15, "SIGTERM"),
            (31, "SIGSYS"),
        ],
        Platform::Windows => &[],
    };
    known
        .iter()
        .find(|(k, _)| *k == n)
        .map(|(_, v)| (*v).to_owned())
        .unwrap_or_else(|| format!("signal {n}"))
}

/// Whether the service had been confirmed when it ended (`run`) or never was (`start`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Start,
    Run,
}

/// What caused an end, when the app knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndCause {
    /// The app's own Stop.
    AppStop,
}

/// Everything the rule looks at; the field names are those of `fixtures/reason_cases.json` `input`.
#[derive(Debug, Clone, Deserialize)]
pub struct EndFacts {
    pub platform: Platform,
    #[serde(default)]
    pub phase: Phase,
    /// The pid of the ended process, when the app knew it.
    #[serde(default)]
    pub known_pid: Option<u32>,
    /// When the start was attempted (wall ms), for an exit record with no pid known.
    #[serde(default)]
    pub attempt_ms: Option<u64>,
    #[serde(default)]
    pub exit_record: Option<ExitRecord>,
    /// The exit status of the bridge's own child (Windows, Linux).
    #[serde(default)]
    pub process: Option<LastExit>,
    /// launchd's view of the job (macOS).
    #[serde(default)]
    pub launchd: Option<LaunchdInfo>,
    /// `m80d diagnose`'s config check.
    #[serde(default)]
    pub config: Option<ConfigCheck>,
    /// A start that was not confirmed in time.
    #[serde(default)]
    pub timed_out: bool,
    /// A live process (launchd's or the lock file's) that does not answer.
    #[serde(default)]
    pub alive_pid: Option<u32>,
    #[serde(default = "yes")]
    pub m80d_found: bool,
    /// Starting failed in the OS: its message.
    #[serde(default)]
    pub spawn_error: Option<String>,
    #[serde(default)]
    pub cause: Option<EndCause>,
    /// For the `no_answer` detail: where the app connects, and the config file.
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub config_path: String,
}

fn yes() -> bool {
    true
}

impl EndFacts {
    /// Facts with nothing known yet.
    pub fn new(platform: Platform, phase: Phase) -> EndFacts {
        EndFacts {
            platform,
            phase,
            known_pid: None,
            attempt_ms: None,
            exit_record: None,
            process: None,
            launchd: None,
            config: None,
            timed_out: false,
            alive_pid: None,
            m80d_found: true,
            spawn_error: None,
            cause: None,
            endpoint: String::new(),
            config_path: String::new(),
        }
    }
}

/// At most `max` bytes of `s`, cut at a character boundary.
pub fn cut_utf8(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn reason(kind: ReasonKind, text: String, source: ReasonSource) -> Reason {
    Reason {
        kind,
        text,
        detail: None,
        file: None,
        line: None,
        exit: None,
        source,
    }
}

fn with_detail(mut r: Reason, detail: Option<&str>) -> Reason {
    r.detail = detail.map(|d| cut_utf8(d, DETAIL_MAX));
    r
}

/// Whether `f.exit_record` belongs to the ended process (rule 3): its pid is the pid the app knew, or,
/// with no pid known, it ended at most 1 s before the start attempt or later.
pub fn record_matches(f: &EndFacts) -> bool {
    let Some(r) = &f.exit_record else {
        return false;
    };
    match (f.known_pid, f.attempt_ms) {
        (Some(pid), _) => r.pid == pid,
        (None, Some(at)) => r.ended_ms >= at.saturating_sub(1000),
        (None, None) => false,
    }
}

/// The reason an exit record gives (rule 3).
pub fn from_record(r: &ExitRecord) -> Reason {
    use ExitReason as E;
    let (kind, text) = match r.reason {
        E::Stopped => (ReasonKind::Stopped, text::STOPPED.to_owned()),
        E::Failed => (ReasonKind::Failed, text::FAILED.to_owned()),
        E::Usage => (ReasonKind::Usage, text::USAGE.to_owned()),
        E::AlreadyRunning => (
            ReasonKind::AlreadyRunning,
            match r.holder_pid {
                Some(p) => text::ALREADY_RUNNING.replace("{pid}", &p.to_string()),
                None => text::ALREADY_RUNNING_NOPID.to_owned(),
            },
        ),
        E::ConfigInvalid => (
            ReasonKind::ConfigInvalid,
            match r.line {
                Some(l) => text::CONFIG_INVALID.replace("{line}", &l.to_string()),
                None => text::CONFIG_INVALID_NOLINE.to_owned(),
            },
        ),
        E::Socket => (ReasonKind::Socket, text::SOCKET.to_owned()),
        E::Panic => (ReasonKind::Panic, text::PANIC.to_owned()),
    };
    let mut out = with_detail(
        reason(kind, text, ReasonSource::ExitRecord),
        Some(&r.message),
    );
    out.file = r.file.clone();
    out.line = r.line;
    out.exit = Some(ExitDesc::Code {
        code: i64::from(r.code),
        name: None,
    });
    out
}

/// The reason an exit status gives (rule 4): `st` is a process's or launchd's.
pub fn from_status(
    platform: Platform,
    phase: Phase,
    st: &LastExit,
    source: ReasonSource,
) -> Reason {
    match *st {
        LastExit::Signal { signal } => {
            let name = signal_name(platform, signal);
            let exit = Some(ExitDesc::Signal {
                signal,
                name: name.clone(),
            });
            let mut r = if CRASH_SIGNALS.contains(&name.as_str()) {
                reason(ReasonKind::Crashed, text::CRASHED.to_owned(), source)
            } else if name == "SIGKILL" {
                reason(ReasonKind::Killed, text::KILLED.to_owned(), source)
            } else {
                reason(ReasonKind::Terminated, text::TERMINATED.to_owned(), source)
            };
            r.exit = exit;
            r
        }
        LastExit::Code { code } => {
            if platform == Platform::Windows && code >= 0xC000_0000 {
                let name = WINDOWS_CRASHES
                    .iter()
                    .find(|(c, _)| *c == code)
                    .map(|(_, n)| (*n).to_owned())
                    .unwrap_or_else(|| format!("exception 0x{code:08X}"));
                let mut r = reason(ReasonKind::Crashed, text::CRASHED.to_owned(), source);
                r.exit = Some(ExitDesc::Code {
                    code,
                    name: Some(name),
                });
                return r;
            }
            let (kind, t) =
                if platform == Platform::Macos && source == ReasonSource::Launchd && code == 78 {
                    (
                        ReasonKind::SpawnFailed,
                        text::SPAWN_FAILED_LAUNCHD.to_owned(),
                    )
                } else if code == 0 {
                    (ReasonKind::Stopped, text::STOPPED.to_owned())
                } else if code == 101 {
                    (ReasonKind::Panic, text::PANIC.to_owned())
                } else if phase == Phase::Start && (1..=5).contains(&code) {
                    match code {
                        1 => (ReasonKind::Failed, text::FAILED.to_owned()),
                        2 => (ReasonKind::Usage, text::USAGE.to_owned()),
                        3 => (
                            ReasonKind::AlreadyRunning,
                            text::ALREADY_RUNNING_NOPID.to_owned(),
                        ),
                        4 => (
                            ReasonKind::ConfigInvalid,
                            text::CONFIG_INVALID_NOLINE.to_owned(),
                        ),
                        _ => (ReasonKind::Socket, text::SOCKET.to_owned()),
                    }
                } else {
                    (
                        ReasonKind::Exited,
                        text::EXITED.replace("{code}", &code.to_string()),
                    )
                };
            let mut r = reason(kind, t, source);
            r.exit = Some(ExitDesc::Code { code, name: None });
            r
        }
    }
}

/// README "Why it is not running", the rule, in this order.
pub fn classify(f: &EndFacts) -> Reason {
    // 1.
    if !f.m80d_found {
        return reason(
            ReasonKind::NotFound,
            text::NOT_FOUND.to_owned(),
            ReasonSource::App,
        );
    }
    if let Some(e) = &f.spawn_error {
        return reason(
            ReasonKind::SpawnFailed,
            text::SPAWN_FAILED.replace("{error}", e),
            ReasonSource::App,
        );
    }
    // 2.
    if f.cause == Some(EndCause::AppStop) {
        return stopped_by_user();
    }
    // 3.
    if record_matches(f) {
        if let Some(r) = &f.exit_record {
            return from_record(r);
        }
    }
    // 4.
    if let Some(st) = &f.process {
        return from_status(f.platform, f.phase, st, ReasonSource::Process);
    }
    if let Some(ld) = &f.launchd {
        if let (Some(st), None) = (&ld.last_exit, ld.pid) {
            return from_status(f.platform, f.phase, st, ReasonSource::Launchd);
        }
    }
    // 5.
    if let Some(c) = f.config.as_ref().filter(|c| !c.ok) {
        let t = match c.line {
            Some(l) => text::CONFIG_INVALID.replace("{line}", &l.to_string()),
            None => text::CONFIG_INVALID_NOLINE.to_owned(),
        };
        let mut r = with_detail(
            reason(ReasonKind::ConfigInvalid, t, ReasonSource::Diagnose),
            c.error.as_deref(),
        );
        r.file = Some(c.path.clone());
        r.line = c.line;
        return r;
    }
    // 6.
    if f.timed_out {
        let detail = f.alive_pid.map(|pid| {
            format!(
                "It runs as process {pid} but does not answer at {}. Check [ipc] path in {}.",
                f.endpoint, f.config_path
            )
        });
        return with_detail(
            reason(
                ReasonKind::NoAnswer,
                text::NO_ANSWER.to_owned(),
                ReasonSource::App,
            ),
            detail.as_deref(),
        );
    }
    // 7.
    reason(
        ReasonKind::Unknown,
        text::UNKNOWN.to_owned(),
        ReasonSource::App,
    )
}

/// `stopped_by_user`: the app's own Stop caused the end.
pub fn stopped_by_user() -> Reason {
    reason(
        ReasonKind::StoppedByUser,
        text::STOPPED_BY_USER.to_owned(),
        ReasonSource::App,
    )
}

/// `wrong_api`: the service speaks another app protocol, worded by direction (`theirs` below this
/// app's `API_MAJOR`: older; else newer). The protocol numbers are the details view's ("PROTOCOL").
pub fn wrong_api(version: &str, theirs: u32) -> Reason {
    let template = if theirs < m80_ipc::api::service::API_MAJOR {
        text::WRONG_API_OLDER
    } else {
        text::WRONG_API
    };
    reason(
        ReasonKind::WrongApi,
        template.replace("{version}", version),
        ReasonSource::App,
    )
}

/// `not_responding`: connected, but `status` has not answered.
pub fn not_responding() -> Reason {
    reason(
        ReasonKind::NotResponding,
        text::NOT_RESPONDING.to_owned(),
        ReasonSource::App,
    )
}

/// Whether launchd's last exit status of a job that runs now says the previous run ended badly
/// (README "Incidents": a crash signal, a SIGKILL or a non-zero code).
pub fn ended_badly(platform: Platform, st: &LastExit) -> bool {
    match *st {
        LastExit::Code { code } => code != 0,
        LastExit::Signal { signal } => {
            let name = signal_name(platform, signal);
            name == "SIGKILL" || CRASH_SIGNALS.contains(&name.as_str())
        }
    }
}
