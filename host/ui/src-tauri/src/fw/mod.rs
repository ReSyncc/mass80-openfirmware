//! Firmware update from the app, the bridge's part (`docs/contracts/fw-update/ipc.md` §3, owner fw-bridge).
//!
//! Thin: the bridge holds no flashing logic and opens no port. Each `fw_*` command is one service call `fw.*`
//! through the connection the Supervisor confirmed ([`Bridge::call`]: `service_down` in every state but `running`,
//! the service's JSON-RPC errors as `rpc` with their `code`, `message` and `data`). The topic `fw` is forwarded as
//! the event [`EV_FW`], and the job it shows feeds the one lifecycle rule this feature adds
//! ([`crate::lifecycle::Supervisor::set_fw_job`]: no Restart or Stop while a job runs, README FU-C1).
//!
//! Who may start an update (README "Who may start an update"): only these commands reach `fw.*`. The generic `rpc`
//! command goes through [`passthrough`], which refuses every method in the `fw` namespace without calling the
//! service; the commands are granted to the main window only (`capabilities/fw.json`, permission
//! `allow-fw-commands` in `permissions/commands.toml`).
//!
//! | piece | what |
//! |---|---|
//! | [`fw_status`] … [`fw_dismiss`] | the six app commands (bodies: [`status`] … [`dismiss`], testable without Tauri) |
//! | [`passthrough`] | the generic `rpc` command's body: everything but `fw.*`, unchanged |
//! | [`FwRelay`] | the topic `fw` → [`EV_FW`] (several within [`COALESCE`]: the last), `fw.status` when the service becomes `running`, the job → the Supervisor |

use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ipc::api::fw::{method, notify};
use serde_json::{json, Value};
use tauri::State;
use tokio::sync::mpsc;
use tokio::time::{sleep_until, timeout, Instant};

use crate::bridge::{Bridge, EventSink, UiError, EV_CONNECTION, EV_NOTIFICATION};

/// Event: the service's `FwStatus` (`ipc.md` §3), after every `fw` notification (several within [`COALESCE`]: the
/// last) and once when the service becomes `running` (from `fw.status`).
pub const EV_FW: &str = "m80:fw";
/// The service's topic (and its notification method).
pub const TOPIC: &str = notify::FW;
/// What the generic `rpc` command answers (`internal`) for any `fw.*` method (`fixtures/app_fw_rpc_forbidden.json`).
pub const RPC_REFUSED: &str = "fw.* is only reachable through the fw_* commands";
/// Several `fw` notifications within this long are one [`EV_FW`] event, the last.
pub const COALESCE: Duration = Duration::from_millis(100);
/// How long the `fw.status` asked for when the service becomes `running` may take.
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
/// JSON-RPC "method not found": a service without the `fw` feature.
const METHOD_NOT_FOUND: i64 = -32601;

/// Whether `method` is in the `fw` namespace (`fw.<verb>`).
pub fn is_fw_method(method: &str) -> bool {
    method.starts_with("fw.")
}

/// Whether an `FwStatus` shows a job that runs: `job` exists without a `result` (`ipc.md` §3, the actions rule).
pub fn job_running(status: &Value) -> bool {
    status
        .get("job")
        .filter(|j| j.is_object())
        .is_some_and(|j| j.get("result").is_none_or(Value::is_null))
}

// ---- the calls -------------------------------------------------------------------------------------------------

/// The generic `rpc` command (`lib.rs`): any method and params unchanged ([`Bridge::rpc`]), except the `fw`
/// namespace, which is refused with `internal` [`RPC_REFUSED`] and never reaches the service.
pub async fn passthrough(
    b: &Bridge,
    method: &str,
    params: Option<Value>,
) -> Result<Value, UiError> {
    if is_fw_method(method) {
        return Err(UiError::Internal {
            message: RPC_REFUSED.into(),
        });
    }
    b.rpc(method, params).await
}

/// `fw.status`.
pub async fn status(b: &Bridge) -> Result<Value, UiError> {
    b.call(method::FW_STATUS, json!({})).await
}

/// `fw.check {"source"}`.
pub async fn check(b: &Bridge, source: Value) -> Result<Value, UiError> {
    b.call(method::FW_CHECK, json!({ "source": source })).await
}

/// `fw.start {"source", "confirm"}`: never `dry_run`, `route` or `hold_s` (the app does not rehearse, README Q9).
pub async fn start(b: &Bridge, source: Value, confirm: Value) -> Result<Value, UiError> {
    b.call(
        method::FW_START,
        json!({ "source": source, "confirm": confirm }),
    )
    .await
}

/// `fw.cancel {"job_id"}`.
pub async fn cancel(b: &Bridge, job_id: u64) -> Result<Value, UiError> {
    b.call(method::FW_CANCEL, json!({ "job_id": job_id })).await
}

/// `fw.retry {"job_id"}`.
pub async fn retry(b: &Bridge, job_id: u64) -> Result<Value, UiError> {
    b.call(method::FW_RETRY, json!({ "job_id": job_id })).await
}

/// `fw.dismiss {"job_id"}`.
pub async fn dismiss(b: &Bridge, job_id: u64) -> Result<Value, UiError> {
    b.call(method::FW_DISMISS, json!({ "job_id": job_id }))
        .await
}

// ---- the app commands (`ipc.md` §3; arguments as the webview's `TauriFwClient` sends them) ----------------------

type Br<'a> = State<'a, Arc<Bridge>>;

/// `fw_status` → `FwStatus`.
#[tauri::command]
pub async fn fw_status(b: Br<'_>) -> Result<Value, UiError> {
    status(&b).await
}

/// `fw_check {"source"}` → `FwCheck`.
#[tauri::command]
pub async fn fw_check(b: Br<'_>, source: Value) -> Result<Value, UiError> {
    check(&b, source).await
}

/// `fw_start {"source", "confirm"}` → `{"job_id"}`.
#[tauri::command]
pub async fn fw_start(b: Br<'_>, source: Value, confirm: Value) -> Result<Value, UiError> {
    start(&b, source, confirm).await
}

/// `fw_cancel {"job_id"}` → `FwStatus`.
#[tauri::command(rename_all = "snake_case")]
pub async fn fw_cancel(b: Br<'_>, job_id: u64) -> Result<Value, UiError> {
    cancel(&b, job_id).await
}

/// `fw_retry {"job_id"}` → `FwStatus`.
#[tauri::command(rename_all = "snake_case")]
pub async fn fw_retry(b: Br<'_>, job_id: u64) -> Result<Value, UiError> {
    retry(&b, job_id).await
}

/// `fw_dismiss {"job_id"}` → `FwStatus`.
#[tauri::command(rename_all = "snake_case")]
pub async fn fw_dismiss(b: Br<'_>, job_id: u64) -> Result<Value, UiError> {
    dismiss(&b, job_id).await
}

// ---- the topic -------------------------------------------------------------------------------------------------

/// What the Supervisor is told: whether the service runs a job (see [`crate::lifecycle::Supervisor::set_fw_job`]).
pub type JobGate = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Debug)]
enum Msg {
    /// A `fw` notification's `FwStatus`.
    Status(Value),
    /// The service became `running` (`m80:connection` connected).
    Running,
    /// The answer to the `fw.status` asked for at `Running` number `session`, when `seen` statuses had arrived;
    /// None when it did not answer in time.
    Reply {
        session: u64,
        seen: u64,
        result: Option<Result<Value, UiError>>,
    },
}

/// The sink the [`Bridge`] is built with: the topic `fw`'s notifications go to the relay (and leave as [`EV_FW`]
/// only), and the service becoming `running` asks it for `fw.status`; every event passes through unchanged
/// otherwise. Never blocks: `m80:connection` is emitted while the Supervisor holds its state.
struct Tap {
    inner: Arc<dyn EventSink>,
    tx: mpsc::UnboundedSender<Msg>,
}

impl EventSink for Tap {
    fn emit(&self, event: &str, mut payload: Value) {
        if event == EV_NOTIFICATION && payload.get("method").and_then(Value::as_str) == Some(TOPIC)
        {
            let _ = self.tx.send(Msg::Status(payload["params"].take()));
            return;
        }
        let up = event == EV_CONNECTION && payload.get("connected") == Some(&Value::Bool(true));
        self.inner.emit(event, payload);
        if up {
            let _ = self.tx.send(Msg::Running);
        }
    }
}

/// The topic `fw`: holds the last `FwStatus`, emits [`EV_FW`] and tells the Supervisor whether a job runs.
///
/// Wiring (`lib.rs`): [`FwRelay::new`] gives the relay and the sink to build the [`Bridge`] with; [`remember_topic`]
/// before the Supervisor runs (so its every confirmed connection subscribes `fw`); [`FwRelay::run`] with the bridge
/// and the gate.
pub struct FwRelay {
    sink: Arc<dyn EventSink>,
    tx: mpsc::UnboundedSender<Msg>,
    rx: Mutex<Option<mpsc::UnboundedReceiver<Msg>>>,
    last: Mutex<Option<Value>>,
}

/// Adds the topic `fw` to the bridge's remembered topics, so every connection subscribes it (the service sends the
/// whole `FwStatus` at once on subscribe). Call it before the Supervisor runs.
pub async fn remember_topic(b: &Bridge) {
    let _ = b.subscribe_topics(vec![TOPIC.to_owned()]).await;
}

impl FwRelay {
    /// A relay emitting [`EV_FW`] to `sink`, and the sink to build the [`Bridge`] with (`sink` wrapped).
    pub fn new(sink: Arc<dyn EventSink>) -> (Arc<FwRelay>, Arc<dyn EventSink>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let tap = Arc::new(Tap {
            inner: sink.clone(),
            tx: tx.clone(),
        });
        let relay = Arc::new(FwRelay {
            sink,
            tx,
            rx: Mutex::new(Some(rx)),
            last: Mutex::new(None),
        });
        (relay, tap)
    }

    /// The last `FwStatus` the service sent (None before the first, or for a service without `fw.*`).
    pub fn last(&self) -> Option<Value> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn apply(&self, status: Option<Value>, gate: &JobGate) {
        let running = status.as_ref().is_some_and(job_running);
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = status;
        gate(running);
    }

    /// Runs the relay (never returns while the bridge exists; abort the task to stop it; runs once).
    ///
    /// Every `fw` notification is applied at once (the gate) and emitted within [`COALESCE`]. When the service
    /// becomes `running`, `fw.status` is asked for; its answer is applied only if no notification arrived meanwhile
    /// (the service sends one after every change, so the last notification is never left behind by a later change,
    /// while the answer may be older than it), and an answer from an earlier connection is ignored. A service
    /// without `fw.*` (`-32601`) leaves no status and no job.
    pub async fn run(self: Arc<Self>, bridge: Arc<Bridge>, gate: JobGate) {
        let Some(mut rx) = self.rx.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        let mut session = 0u64;
        let mut seen = 0u64;
        let mut due: Option<Instant> = None;
        loop {
            tokio::select! {
                m = rx.recv() => {
                    let Some(m) = m else { return };
                    match m {
                        Msg::Status(v) => {
                            seen += 1;
                            self.apply(Some(v), &gate);
                            due.get_or_insert_with(|| Instant::now() + COALESCE);
                        }
                        Msg::Running => {
                            session += 1;
                            let (b, tx, at) = (bridge.clone(), self.tx.clone(), seen);
                            let s = session;
                            tokio::spawn(async move {
                                let result = timeout(STATUS_TIMEOUT, status(&b)).await.ok();
                                let _ = tx.send(Msg::Reply { session: s, seen: at, result });
                            });
                        }
                        Msg::Reply { session: s, seen: at, result } if s == session => match result {
                            Some(Ok(v)) => {
                                if at == seen {
                                    self.apply(Some(v), &gate);
                                }
                                due.get_or_insert_with(|| Instant::now() + COALESCE);
                            }
                            Some(Err(UiError::Rpc { code: METHOD_NOT_FOUND, .. })) if at == seen => {
                                self.apply(None, &gate);
                            }
                            _ => {}
                        },
                        Msg::Reply { .. } => {}
                    }
                }
                _ = async { sleep_until(due.expect("guarded by is_some")).await }, if due.is_some() => {
                    due = None;
                    if let Some(v) = self.last() {
                        self.sink.emit(EV_FW, v);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;
    impl EventSink for Nothing {
        fn emit(&self, _: &str, _: Value) {}
    }

    #[test]
    fn the_fw_namespace_is_fw_dot_anything() {
        for m in [
            "fw.start",
            "fw.status",
            "fw.check",
            "fw.cancel",
            "fw.retry",
            "fw.dismiss",
            "fw.x",
            "fw.",
        ] {
            assert!(is_fw_method(m), "{m}");
        }
        for m in [
            "fw",
            "fwx.get",
            "firmware.start",
            "status",
            "devices.reboot",
            "files.fw.start",
            "FW",
        ] {
            assert!(!is_fw_method(m), "{m}");
        }
    }

    #[test]
    fn a_job_runs_until_it_has_a_result() {
        assert!(!job_running(&json!({"v": 1, "job": null})));
        assert!(!job_running(&json!({"v": 1})));
        assert!(job_running(
            &json!({"job": {"stage": "writing", "result": null}})
        ));
        assert!(job_running(&json!({"job": {"stage": "catch"}})));
        assert!(!job_running(
            &json!({"job": {"stage": "finished", "result": {"outcome": "updated"}}})
        ));
    }

    #[tokio::test]
    async fn passthrough_refuses_fw_before_anything_else() {
        let b = Bridge::new("/nonexistent/m80d.sock".into(), Arc::new(Nothing));
        let e = passthrough(&b, "fw.start", None).await.unwrap_err();
        assert_eq!(
            e,
            UiError::Internal {
                message: RPC_REFUSED.into()
            }
        );
        // Anything else is the plain passthrough: here, no service.
        let e = passthrough(&b, "power.get", None).await.unwrap_err();
        assert!(matches!(e, UiError::ServiceDown { .. }), "{e:?}");
    }
}
