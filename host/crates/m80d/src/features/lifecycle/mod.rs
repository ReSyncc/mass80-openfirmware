//! lifecycle — the service's own process facts and problems (`docs/contracts/lifecycle/`, IPC
//! `host/docs/ipc/service.md`): a **core** feature (in `CORE_FEATURES`, never left out) that serves
//! `service.stop` and the topic `problems`, reports `status.service`'s process members
//! ([`process_info`]) and holds the service's problems ([`problems`], the seam other features report
//! into). It writes no file while a test service runs: the exit record and the log file are `main.rs`'s
//! process code.
//!
//! Beside the feature, this module holds what `m80d`'s command line runs outside a service: the
//! control subcommands `login-item`, `start`, `stop`, `diagnose` ([`control`], [`login_item`]) as
//! functions of the [`LifecycleEnv`] seam ([`env`]), the log file ([`log_file`], [`log_tail`]), the
//! exit record and the panic hook ([`exit`]), launchd ([`launchctl`]) and the few OS calls
//! ([`sys`]; FFI in `macos.rs` and `windows.rs`).
//!
//! `service.stop` answers `{}` and cancels [`stop_requested`]'s token; `main.rs` waits for it and
//! stops the service as on SIGTERM (exit 0, record `stopped`). [`RunInfo`] and [`LogFileError`] come
//! from `ServiceOptions::extensions` (inserted by `main.rs` only; a test service reports the
//! defaults). Owners: lifecycle-host (this file but the two below), lifecycle-problems
//! (`problems.rs`, `link_problems.rs`).

pub mod control;
pub mod env;
pub mod exit;
pub mod launchctl;
pub mod link_problems;
pub mod log_file;
pub mod log_tail;
pub mod login_item;
pub mod problems;
pub mod sys;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::sync::Arc;

use m80_ipc::api::service::{self as api, method, ProcessInfo, Severity, StartedBy, API_MAJOR};
use m80_ipc::api::Empty;
use serde_json::Value;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::feature::{
    method_not_found, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, NotifySink,
    RpcResult,
};
use crate::service::ServiceHandle;

pub use control::{diagnose, start, stop, CmdError, Diagnosis, StartResult, StopResult};
pub use env::{CommandOutput, CommandRunner, LifecycleEnv, Platform, Spawner};
pub use login_item::{login_item_cmd, LoginItem, LoginItemStatus, LoginOp};
pub use problems::{forward, problems, NewProblem, ProblemError, ProblemSink, Problems};

/// How this service run was started (`status.service` `started_by`, `log_path`, `exe`), put into
/// `ServiceOptions::extensions` by `main.rs` only; default: `other`, None, None.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunInfo {
    pub started_by: StartedBy,
    pub log_path: Option<String>,
    pub exe: Option<String>,
}

/// The log file of `--log-file` could not be opened (the problem `service.log_file`), put into
/// `ServiceOptions::extensions` by `main.rs` only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogFileError {
    /// The file.
    pub path: String,
    /// The OS error.
    pub error: String,
}

/// The problem id this feature reports for the process (README "Problem ids").
pub const LOG_FILE_PROBLEM: &str = "service.log_file";

/// No `[lifecycle]` config section.
pub const CONFIG: Option<ConfigSection> = None;

/// Builds the feature, taking the [`RunInfo`] and a [`LogFileError`] from the extensions.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(LifecycleFeature {
        run: init.extensions.take::<RunInfo>().unwrap_or_default(),
        log_error: init.extensions.take::<LogFileError>(),
        problems: Arc::new(Problems::new()),
        stop: CancellationToken::new(),
    })
}

/// The lifecycle feature.
#[derive(Debug)]
pub struct LifecycleFeature {
    run: RunInfo,
    log_error: Option<LogFileError>,
    /// The service's problems ([`problems`]).
    problems: Arc<Problems>,
    /// Cancelled by `service.stop` ([`stop_requested`]).
    stop: CancellationToken,
}

impl Feature for LifecycleFeature {
    fn name(&self) -> &'static str {
        "lifecycle"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        match self.problems.register("lifecycle", &[LOG_FILE_PROBLEM]) {
            Ok(sink) => {
                if let Some(e) = &self.log_error {
                    sink.set(NewProblem {
                        id: LOG_FILE_PROBLEM,
                        severity: Severity::Warning,
                        title: "The MASS80 service cannot write its log file".into(),
                        detail: format!(
                            "{}: {}. Nothing is logged until the file can be written.",
                            e.path, e.error
                        ),
                        action: None,
                    });
                }
            }
            Err(e) => tracing::warn!(error = %e, "lifecycle: cannot register its problems"),
        }
        link_problems::start(&h)
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::SERVICE_STOP]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        _params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::SERVICE_STOP => {
                    if !self.stop.is_cancelled() {
                        tracing::info!("stop requested over IPC (service.stop)");
                    }
                    self.stop.cancel();
                    to_json(Empty {})
                }
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        Some(forward(h, out))
    }
}

/// This run's `status.service` process members.
pub fn process_info(h: &ServiceHandle) -> ProcessInfo {
    let run = &h.feature_ref::<LifecycleFeature>().run;
    ProcessInfo {
        api_major: API_MAJOR,
        exe: run.exe.clone(),
        started_by: run.started_by,
        log_path: run.log_path.clone(),
    }
}

/// Cancelled when `service.stop` was called (`main.rs` stops the service on it).
pub fn stop_requested(h: &ServiceHandle) -> CancellationToken {
    h.feature_ref::<LifecycleFeature>().stop.clone()
}
