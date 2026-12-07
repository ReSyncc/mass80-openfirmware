//! MASS80 Manager backend: a thin bridge between the webview and the `m80d` service, and the
//! Supervisor that manages that service.
//!
//! [`bridge::Bridge`] forwards requests unchanged and re-emits notifications as Tauri events; the
//! [`lifecycle::Supervisor`] owns the connection it uses (`docs/contracts/lifecycle/`): it starts the
//! m80d the app carries, confirms and probes it, restarts it, and serves the app commands
//! (`service_state`, `start_service`, ...; `ipc.md` §3) and the `m80:service` event.
//!
//! New IPC methods and notification topics need no command here: the frontend uses the generic
//! `rpc` and `subscribe_topics` commands (see `src/service/transport.ts`). The one exception is
//! firmware update ([`fw`]): `fw.*` is reachable only through the `fw_*` commands, its topic
//! arrives as `m80:fw`.

pub mod bridge;
pub mod fw;
pub mod lifecycle;

use std::sync::Arc;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use bridge::{Bridge, EventSink, UiError};
use lifecycle::{
    AppEnv, LocalDialer, LogTail, LoginItem, RealRunner, RevealWhat, ServiceLifecycle, Supervisor,
    Timing,
};

struct TauriSink(AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
}

type Br<'a> = State<'a, Arc<Bridge>>;
type Sup<'a> = State<'a, Arc<Supervisor>>;

#[tauri::command]
fn connection_state(b: Br<'_>) -> Value {
    b.connection_state()
}

/// Generic passthrough: any IPC method, params and result unchanged, except `fw.*`, which only the `fw_*` commands
/// reach (`docs/contracts/fw-update/README.md` "Who may start an update").
#[tauri::command]
async fn rpc(b: Br<'_>, method: String, params: Option<Value>) -> Result<Value, UiError> {
    fw::passthrough(&b, &method, params).await
}

/// Adds notification topics, delivered as `m80:notification` events (remembered across reconnects).
#[tauri::command]
async fn subscribe_topics(b: Br<'_>, topics: Vec<String>) -> Result<Value, UiError> {
    b.subscribe_topics(topics).await
}

#[tauri::command]
async fn status(b: Br<'_>) -> Result<Value, UiError> {
    b.status().await
}

#[tauri::command]
async fn devices_list(b: Br<'_>) -> Result<Value, UiError> {
    b.devices_list().await
}

#[tauri::command]
async fn time_sync(b: Br<'_>) -> Result<Value, UiError> {
    b.time_sync().await
}

#[tauri::command]
async fn settings_get(b: Br<'_>, key: String) -> Result<Value, UiError> {
    b.settings_get(&key).await
}

#[tauri::command]
async fn settings_set(b: Br<'_>, key: String, value: Value) -> Result<Value, UiError> {
    b.settings_set(&key, value).await
}

#[tauri::command]
async fn plugins_list(b: Br<'_>) -> Result<Value, UiError> {
    b.plugins_list().await
}

#[tauri::command]
async fn plugins_install(b: Br<'_>, path: String, enable: bool) -> Result<Value, UiError> {
    b.plugins_install(&path, enable).await
}

#[tauri::command]
async fn plugins_enable(b: Br<'_>, id: String) -> Result<Value, UiError> {
    b.plugins_enable(&id).await
}

#[tauri::command]
async fn plugins_disable(b: Br<'_>, id: String) -> Result<Value, UiError> {
    b.plugins_disable(&id).await
}

#[tauri::command]
async fn plugins_uninstall(b: Br<'_>, id: String) -> Result<Value, UiError> {
    b.plugins_uninstall(&id).await
}

// ---- the app commands of the lifecycle contract (`docs/contracts/lifecycle/ipc.md` §3) ----

#[tauri::command]
fn service_state(s: Sup<'_>) -> ServiceLifecycle {
    s.state()
}

#[tauri::command]
async fn start_service(s: Sup<'_>) -> Result<ServiceLifecycle, UiError> {
    Ok(s.start().await)
}

#[tauri::command]
async fn stop_service(s: Sup<'_>) -> Result<ServiceLifecycle, UiError> {
    Ok(s.stop().await)
}

#[tauri::command]
async fn restart_service(s: Sup<'_>) -> Result<ServiceLifecycle, UiError> {
    Ok(s.restart().await)
}

#[tauri::command]
async fn login_item(s: Sup<'_>) -> Result<LoginItem, UiError> {
    Ok(s.login_item().await)
}

#[tauri::command]
async fn set_login_item(s: Sup<'_>, enabled: bool) -> Result<LoginItem, UiError> {
    s.set_login_item(enabled).await
}

#[tauri::command]
async fn use_this_copy(s: Sup<'_>) -> Result<LoginItem, UiError> {
    s.use_this_copy().await
}

#[tauri::command]
async fn service_log(s: Sup<'_>, lines: Option<u32>) -> Result<LogTail, UiError> {
    Ok(s.service_log(lines).await)
}

#[tauri::command]
async fn reveal(s: Sup<'_>, what: RevealWhat) -> Result<Value, UiError> {
    s.reveal(what).await
}

#[tauri::command]
async fn service_details(s: Sup<'_>) -> Result<Value, UiError> {
    Ok(s.service_details().await)
}

#[tauri::command]
async fn ack_notice(s: Sup<'_>) -> Result<ServiceLifecycle, UiError> {
    Ok(s.ack_notice().await)
}

#[tauri::command]
async fn dismiss_incident(s: Sup<'_>) -> Result<ServiceLifecycle, UiError> {
    Ok(s.dismiss_incident().await)
}

/// Starts the app. The Supervisor runs in the bridge, independent of the window; closing the window or
/// quitting the app never stops the service (README "Quitting").
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let sink: Arc<dyn EventSink> = Arc::new(TauriSink(app.handle().clone()));
            // The topic `fw` leaves the bridge as `m80:fw` and tells the Supervisor about a running job.
            let (fw_relay, bridge_sink) = fw::FwRelay::new(sink.clone());
            // The platform default (and `$M80D_SOCKET`); the Supervisor may follow the app's m80d.
            let bridge = Arc::new(Bridge::new(m80_ipc::paths::endpoint(None), bridge_sink));
            let supervisor = Supervisor::new(
                AppEnv::real(app.handle()),
                Arc::new(RealRunner),
                Arc::new(LocalDialer),
                bridge.clone(),
                sink,
                Timing::default(),
            );
            app.manage(bridge.clone());
            app.manage(supervisor.clone());
            let gate = {
                let s = supervisor.clone();
                Arc::new(move |running| s.set_fw_job(running))
            };
            tauri::async_runtime::spawn(fw_relay.run(bridge.clone(), gate));
            tauri::async_runtime::spawn(async move {
                fw::remember_topic(&bridge).await;
                supervisor.run().await
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            service_state,
            start_service,
            stop_service,
            restart_service,
            login_item,
            set_login_item,
            use_this_copy,
            service_log,
            reveal,
            service_details,
            ack_notice,
            dismiss_incident,
            connection_state,
            rpc,
            subscribe_topics,
            status,
            devices_list,
            time_sync,
            settings_get,
            settings_set,
            plugins_list,
            plugins_install,
            plugins_enable,
            plugins_disable,
            plugins_uninstall,
            fw::fw_status,
            fw::fw_check,
            fw::fw_start,
            fw::fw_cancel,
            fw::fw_retry,
            fw::fw_dismiss,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the MASS80 Manager");
}
