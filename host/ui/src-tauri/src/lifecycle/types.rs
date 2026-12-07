//! Wire types: the app commands' results and the `m80:service` payload (`docs/contracts/lifecycle/ipc.md`
//! §3), and the JSON the m80d control subcommands print (§2), as the bridge reads it.
//!
//! The m80d side is decoded leniently (`#[serde(default)]`, unknown values tolerated where a newer m80d
//! could add one): the bridge must keep working with the m80d it carries even when a field is missing.

use m80_ipc::api::service::{ExitRecord, StartedBy};
use serde::{Deserialize, Deserializer, Serialize};

use super::env::Platform;

/// The Supervisor's states (README "The states").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// The app has not decided yet.
    Checking,
    /// The app is starting the service.
    Starting,
    /// Confirmed.
    Running,
    /// Connected, but `status` missed twice.
    NotResponding,
    /// Not running and nothing went wrong.
    Stopped,
    /// A start ended without a confirmed service.
    FailedToStart,
    /// A confirmed service ended unexpectedly and the app is not restarting it.
    Crashed,
    /// The app (or launchd for it) is bringing the app's own service back.
    Restarting,
    /// A service answered but speaks another `api_major`.
    WrongVersion,
}

impl State {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Checking => "checking",
            State::Starting => "starting",
            State::Running => "running",
            State::NotResponding => "not_responding",
            State::Stopped => "stopped",
            State::FailedToStart => "failed_to_start",
            State::Crashed => "crashed",
            State::Restarting => "restarting",
            State::WrongVersion => "wrong_version",
        }
    }
}

/// Who keeps the service running (README "Who manages it").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Managed {
    /// The login item's job (macOS launchd) or the Run value (Windows).
    LoginItem,
    /// The app's own start (the session job, or the bridge's child).
    App,
    /// Someone else (`m80d run` in a terminal): left alone.
    Elsewhere,
}

impl Managed {
    /// The app's own service: it may stop and restart it.
    pub fn own(self) -> bool {
        matches!(self, Managed::LoginItem | Managed::App)
    }
}

/// The running service, or the last one seen in this app run (`ServiceLifecycle.service`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceSeen {
    pub version: String,
    pub api_major: u32,
    pub pid: u32,
    pub exe: Option<String>,
    pub started_by: StartedBy,
    pub log_path: Option<String>,
    pub uptime_ms: u64,
}

impl ServiceSeen {
    /// Reads `status.service` leniently: a service of another major may have another shape, and an
    /// older one lacks the lifecycle members (their defaults are `ipc.md` §1's).
    pub fn from_status(status: &serde_json::Value) -> ServiceSeen {
        let s = &status["service"];
        let num = |k: &str| s[k].as_u64();
        ServiceSeen {
            version: s["version"].as_str().unwrap_or_default().to_owned(),
            api_major: num("api_major")
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(m80_ipc::api::service::API_MAJOR),
            pid: num("pid").and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
            exe: s["exe"].as_str().map(str::to_owned),
            started_by: serde_json::from_value(s["started_by"].clone()).unwrap_or_default(),
            log_path: s["log_path"].as_str().map(str::to_owned),
            uptime_ms: num("uptime_ms").unwrap_or(0),
        }
    }
}

/// The app and the m80d it carries (`ServiceLifecycle.app`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub version: String,
    pub api_major: u32,
    /// The app's m80d; null when not found.
    pub m80d: Option<String>,
    /// Its `--version`, read once at start.
    pub m80d_version: Option<String>,
    pub platform: Platform,
}

/// `Reason.kind` (README "Reason kinds").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonKind {
    NotFound,
    SpawnFailed,
    NoAnswer,
    AlreadyRunning,
    ConfigInvalid,
    Socket,
    Failed,
    Usage,
    Panic,
    Crashed,
    Killed,
    Terminated,
    Exited,
    Stopped,
    StoppedByUser,
    Unknown,
    WrongApi,
    NotResponding,
}

/// Where a reason came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonSource {
    ExitRecord,
    Process,
    Launchd,
    Diagnose,
    App,
}

/// `Reason.exit`: `{"code", "name"?}` or `{"signal", "name"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExitDesc {
    /// An exit code (Windows exception codes carry their name).
    Code {
        code: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A signal and its name.
    Signal { signal: u32, name: String },
}

/// Why the service is not running or not usable (`ipc.md` §3 `Reason`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub kind: ReasonKind,
    /// The plain sentence for people.
    pub text: String,
    /// The service's own message (at most 2048 bytes) or the app's explanation.
    pub detail: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub exit: Option<ExitDesc>,
    pub source: ReasonSource,
}

/// The last unexpected end the app saw or found at start (README "Incidents").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Incident {
    /// When the app saw it; null for one found at start.
    pub at_ms: Option<u64>,
    /// True once the service runs again.
    pub recovered: bool,
    pub reason: Reason,
}

/// `ServiceLifecycle.restarts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restarts {
    /// Counted ends in the last `window_s` seconds.
    pub recent: u32,
    pub limit: u32,
    pub window_s: u64,
    /// `recent` reached `limit` (until Start or Restart).
    pub gave_up: bool,
}

/// A one-time notice the app must show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    LoginItemEnabled,
    LoginItemRepaired,
}

/// What the app offers now (`fixtures/actions.json` `order`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Start,
    Restart,
    Stop,
    ShowConfig,
    OpenLogs,
    CopyDetails,
}

/// The Supervisor's state as the webview sees it (`service_state`, the `m80:service` event).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceLifecycle {
    pub state: State,
    pub since_ms: u64,
    pub managed: Option<Managed>,
    pub service: Option<ServiceSeen>,
    pub app: AppInfo,
    pub update: bool,
    pub reason: Option<Reason>,
    pub incident: Option<Incident>,
    pub restarts: Restarts,
    pub notice: Option<Notice>,
    pub stopping: bool,
    pub actions: Vec<Action>,
}

// ---- m80d's control subcommands (ipc.md §2) ---------------------------------------------------------------------

/// `LoginItem.health`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Off,
    Ok,
    OtherProgram,
    MissingProgram,
    Blocked,
    Unsupported,
    /// Only from the app, when it has no m80d to ask (and for a value this build does not know).
    #[default]
    #[serde(other)]
    Unknown,
}

/// `LoginItem.mechanism`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mechanism {
    LaunchAgent,
    RunKey,
}

/// `m80d login-item … --json` (and `Diagnosis.login_item`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LoginItem {
    pub supported: bool,
    pub enabled: bool,
    pub path: Option<String>,
    pub program: Option<String>,
    pub health: Health,
    #[serde(deserialize_with = "lenient")]
    pub mechanism: Option<Mechanism>,
}

impl LoginItem {
    /// What the app reports when it has no m80d to ask (`health` `unknown`).
    pub fn unknown() -> LoginItem {
        LoginItem {
            supported: true,
            enabled: false,
            path: None,
            program: None,
            health: Health::Unknown,
            mechanism: None,
        }
    }
}

/// `Diagnosis.log` and the `service_log` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogTail {
    pub path: String,
    pub exists: bool,
    pub lines: Vec<String>,
    pub truncated: bool,
}

/// `Diagnosis.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LockInfo {
    pub path: String,
    pub pid: Option<u32>,
    pub alive: bool,
}

/// A last exit status: `{"code"}` or `{"signal"}` (launchd's, a process's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LastExit {
    Code { code: i64 },
    Signal { signal: u32 },
}

/// `Diagnosis.launchd` (macOS): the job's line of `launchctl list`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchdInfo {
    pub label: String,
    pub loaded: bool,
    pub pid: Option<u32>,
    #[serde(deserialize_with = "lenient")]
    pub last_exit: Option<LastExit>,
}

/// `Diagnosis.config`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigCheck {
    pub path: String,
    pub ok: bool,
    pub error: Option<String>,
    pub line: Option<u32>,
}

impl Default for ConfigCheck {
    fn default() -> Self {
        ConfigCheck {
            path: String::new(),
            ok: true,
            error: None,
            line: None,
        }
    }
}

/// `m80d diagnose --json`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagnosis {
    pub v: u32,
    pub version: String,
    pub exe: String,
    pub endpoint: String,
    pub answering: bool,
    pub pid: Option<u32>,
    pub lock: LockInfo,
    #[serde(deserialize_with = "lenient")]
    pub launchd: Option<LaunchdInfo>,
    /// An exit record this build cannot decode reads as none.
    #[serde(deserialize_with = "lenient")]
    pub exit_record: Option<ExitRecord>,
    pub config: ConfigCheck,
    pub log: LogTail,
    pub login_item: LoginItem,
}

/// `m80d start --json` `how`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartHow {
    AlreadyRunning,
    LoginItem,
    Session,
    Spawned,
}

/// `m80d start --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartResult {
    pub how: StartHow,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub repaired: bool,
}

/// `m80d stop --json` `how`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopHow {
    Ipc,
    Launchd,
    Signal,
    NotRunning,
}

/// `m80d stop --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopResult {
    pub how: StopHow,
    #[serde(default)]
    pub pid: Option<u32>,
}

/// Decodes `T`, or `None` when the value is null or does not have `T`'s shape (never an error).
fn lenient<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}
