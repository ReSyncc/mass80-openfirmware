//! `service.*` and the topic `problems` (`host/docs/ipc/service.md`; contract
//! `docs/contracts/lifecycle/ipc.md` §1, which replaces gaps1 row 2's `service.login_item.*`): the
//! service's own process facts and problems. Served by the core feature `lifecycle` (`service` stays a
//! reserved feature id). Also the exit record `m80d run` writes.

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Stop the service (`{}`; the answer is sent first).
    pub const SERVICE_STOP: &str = "service.stop";
}

/// Notification method names.
pub mod notify {
    /// The whole problem list ([`super::ProblemsNotification`]). Topic `problems`.
    pub const PROBLEMS: &str = "problems";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["problems"];

/// The app protocol major this build speaks (`status.service.api_major`).
pub const API_MAJOR: u32 = 1;

/// Who started this service run (`m80d run --started-by`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedBy {
    /// The login item.
    LoginItem,
    /// The desktop app.
    App,
    /// Anything else, and an unknown value.
    #[default]
    #[serde(other)]
    Other,
}

fn api_major_default() -> u32 {
    API_MAJOR
}

/// This contract's `status.service` members, flattened into `ServiceInfo` (`#[serde(flatten)] pub process`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessInfo {
    /// The app protocol major (absent from an older service: 1).
    #[serde(default = "api_major_default")]
    pub api_major: u32,
    /// The canonical path of the running executable; null when unknown (and in test services).
    #[serde(default)]
    pub exe: Option<String>,
    /// Who started this run.
    #[serde(default)]
    pub started_by: StartedBy,
    /// The log file (README "The log"); null when none.
    #[serde(default)]
    pub log_path: Option<String>,
}

impl Default for ProcessInfo {
    fn default() -> Self {
        ProcessInfo {
            api_major: API_MAJOR,
            exe: None,
            started_by: StartedBy::Other,
            log_path: None,
        }
    }
}

/// How urgent a problem is; this order is the sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Something the user expects does not work now.
    Error,
    /// Works partly or will stop working.
    Warning,
    /// A deliberate configuration the user may have forgotten.
    Info,
}

/// What a problem's action does in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Open a page.
    Open,
    /// Call a service method of the problem's own area.
    Call,
    /// Run an app command.
    App,
}

/// A problem's action (`Problem.action`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemAction {
    pub kind: ActionKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
    pub label: String,
}

/// One problem set now (`status.problems`, the `problems` notification).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    /// `<area>.<name>`, allocated in the lifecycle contract's "Problem ids".
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
    /// When this id was set, Unix ms.
    pub since_ms: u64,
    /// The id's area.
    pub feature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ProblemAction>,
}

/// Params of the `problems` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemsNotification {
    pub problems: Vec<Problem>,
}

/// Why `m80d run` ended (the exit record); each reason has one exit code ([`ExitReason::code`],
/// README "How m80d ends").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitReason {
    /// 0: SIGTERM, SIGINT (Ctrl-C) or `service.stop`.
    Stopped,
    /// 1: any other failure before the service runs (runtime, lock file I/O, connector).
    Failed,
    /// 2: the command line is not understood.
    Usage,
    /// 3: another m80d holds the instance lock.
    AlreadyRunning,
    /// 4: `config.toml` unreadable or invalid, or an invalid `--endpoint` / override.
    ConfigInvalid,
    /// 5: the IPC socket or pipe cannot be created.
    Socket,
    /// 101: a panic on the main thread.
    Panic,
}

impl ExitReason {
    /// Every reason, in the order of the exit-code table.
    pub const ALL: [ExitReason; 7] = [
        ExitReason::Stopped,
        ExitReason::Failed,
        ExitReason::Usage,
        ExitReason::AlreadyRunning,
        ExitReason::ConfigInvalid,
        ExitReason::Socket,
        ExitReason::Panic,
    ];

    /// The process exit code of `m80d run` for this reason.
    pub const fn code(self) -> i32 {
        match self {
            ExitReason::Stopped => 0,
            ExitReason::Failed => 1,
            ExitReason::Usage => 2,
            ExitReason::AlreadyRunning => 3,
            ExitReason::ConfigInvalid => 4,
            ExitReason::Socket => 5,
            ExitReason::Panic => 101,
        }
    }

    /// The reason of an exit code of `m80d run`; None for any other code.
    pub fn from_code(code: i32) -> Option<ExitReason> {
        ExitReason::ALL.into_iter().find(|r| r.code() == code)
    }
}

/// The current [`ExitRecord::v`].
pub const EXIT_RECORD_VERSION: u32 = 1;

/// The longest [`ExitRecord::message`], in bytes.
pub const EXIT_MESSAGE_MAX: usize = 2048;

/// `<data dir>/m80d.exit.json` (README "The exit record"): written atomically by `m80d run` before
/// every exit it controls, next to its lock file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitRecord {
    /// 1.
    pub v: u32,
    /// The process that ended.
    pub pid: u32,
    /// Its version.
    pub version: String,
    /// When it started (Unix ms).
    pub started_ms: u64,
    /// When it ended (Unix ms).
    pub ended_ms: u64,
    /// Its exit code ([`ExitReason::code`]).
    pub code: i32,
    pub reason: ExitReason,
    /// The error's full text as logged (`m80d: <message>`); at most 2048 bytes.
    pub message: String,
    /// config_invalid: the config file.
    pub file: Option<String>,
    /// config_invalid: the 1-based line of the mistake, when known.
    pub line: Option<u32>,
    /// already_running: the pid in the lock file.
    pub holder_pid: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_round_trip() {
        for r in ExitReason::ALL {
            assert_eq!(ExitReason::from_code(r.code()), Some(r));
        }
        assert_eq!(ExitReason::from_code(78), None);
        assert_eq!(ExitReason::ConfigInvalid.code(), 4);
    }
}
