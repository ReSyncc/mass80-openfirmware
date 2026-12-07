//! settings_device — settings changed on the keyboard (`docs/contracts/settings-device/`, IPC
//! `host/docs/ipc/settings_device.md`).
//!
//! When a person changes a setting on the keyboard's own Settings page while this computer is attached,
//! the device reports it with control method 8 CHANGED `{"key", "value"}`. This feature:
//!
//! * serves that device REQ ([`Feature::serves`]): the controller only queues it (one queue for every
//!   key, [`QUEUE`] deep; a full queue or a service shutting down is answered ERR 3 "busy" at once);
//! * applies the queued reports one at a time, in arrival order, on its own task: decode ([`wire`]; ERR 2
//!   naming `key` or `value`), find the handler registered for the key ([`DeviceSettings`]; none: ERR 4
//!   "unknown key"), run [`DeviceSettingHandler::apply`] in a task of its own and answer as soon as it
//!   returns: `{"ok": true}` on Ok, `{"ok": false, "reason"}` on a [`Rejection`] (cut to 48 bytes at a
//!   character boundary). A handler that panics is answered ERR 3 (the device retries); at shutdown the
//!   report being applied and those still queued are answered ERR 3 too;
//! * keeps every answered report in the report log (the last [`RECENT_MAX`] of this run, newest first) and
//!   sends it as a `settings_device` notification, after the answer;
//! * serves `settings_device.get` (`keys` with a handler, `recent` reports);
//! * records each report a person made (applied, refused, or with no owner) in the activity history, kind
//!   `keyboard_setting` ([`entry`]), after the answer.
//!
//! The handler is the owning feature's code (theme: `theme`, power: `power.override`), registered from its
//! `start` through [`device_settings`]; it applies the value exactly as that feature's own IPC "set" would.
//! The service stays the source of truth: the resulting state reaches the device by the feature's normal
//! path, not through the answer.

pub mod entry;
pub mod handler;
pub mod wire;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::settings_device::{
    self as api, method, notify, Outcome, Report, SettingsDeviceState, RECENT_MAX,
};
use m80_link::IncomingRequest;
use m80_proto::Kind;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::convert::cbor_to_json;
use crate::feature::{
    forward, method_not_found, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, NotifySink,
    RpcResult,
};
use crate::features::activity::{activity, ActivitySink};
use crate::service::ServiceHandle;
use wire::Answer;

pub use handler::{device_settings, DeviceSettingHandler, DeviceSettings, Rejection};

/// No `[settings_device]` config section.
pub const CONFIG: Option<ConfigSection> = None;

/// Reports waiting to be applied, all keys together. The device keeps at most one CHANGED per key in
/// flight, so this only fills when something misbehaves; then the next reports are answered ERR 3 "busy".
pub const QUEUE: usize = 16;

/// Builds the feature.
pub fn build(_init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    Arc::new(SettingsDeviceFeature::new())
}

/// The settings_device feature.
pub struct SettingsDeviceFeature {
    /// The handlers registered by other features ([`device_settings`]).
    settings: Arc<DeviceSettings>,
    /// Reports for the worker ([`QUEUE`]).
    queue: mpsc::Sender<IncomingRequest>,
    /// The worker's end, taken by `start`.
    queue_rx: Mutex<Option<mpsc::Receiver<IncomingRequest>>>,
    /// The report log, newest first.
    recent: Mutex<VecDeque<Report>>,
    /// One `settings_device` notification per answered report.
    notes: broadcast::Sender<Report>,
    /// The activity sink of the kind `keyboard_setting` (claimed at start; none without the activity feature).
    activity: OnceLock<Arc<dyn ActivitySink>>,
}

impl std::fmt::Debug for SettingsDeviceFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsDeviceFeature")
            .field("settings", &self.settings)
            .field("recent", &lock(&self.recent).len())
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Service wall clock, Unix ms.
fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Once the service is shutting down, how long a reply may wait for room on the link.
const LAST_SEND: Duration = Duration::from_millis(500);

/// Sends `a` as the reply to `req`. False if it could not be sent: the service shut down while the link
/// had no room for it (the device's 10 s timeout and retry cover that).
async fn reply(req: IncomingRequest, a: &Answer, shutdown: &CancellationToken) -> bool {
    let payload = a.payload();
    let send = async move {
        match a.kind() {
            Kind::Rsp => req.respond_raw(payload).await,
            _ => req.error_raw(payload).await,
        }
    };
    if shutdown.is_cancelled() {
        return tokio::time::timeout(LAST_SEND, send).await.is_ok();
    }
    tokio::select! {
        biased;
        _ = send => true,
        _ = shutdown.cancelled() => false,
    }
}

/// The key and value of a payload as far as they can be read, for the report log.
fn readable(payload: &[u8]) -> (String, Value) {
    match wire::decode(payload) {
        Ok(c) => (c.key, cbor_to_json(&c.value)),
        Err(b) => (
            b.key.unwrap_or_default(),
            b.value.as_ref().map_or(Value::Null, cbor_to_json),
        ),
    }
}

impl SettingsDeviceFeature {
    fn new() -> SettingsDeviceFeature {
        let (queue, queue_rx) = mpsc::channel(QUEUE);
        SettingsDeviceFeature {
            settings: Arc::new(DeviceSettings::default()),
            queue,
            queue_rx: Mutex::new(Some(queue_rx)),
            recent: Mutex::new(VecDeque::with_capacity(RECENT_MAX)),
            notes: broadcast::channel(64).0,
            activity: OnceLock::new(),
        }
    }

    /// `settings_device.get`.
    pub fn get(&self) -> SettingsDeviceState {
        SettingsDeviceState {
            keys: self
                .settings
                .keys()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            recent: lock(&self.recent).iter().cloned().collect(),
        }
    }

    /// Every answered report from now on (the `settings_device` notifications).
    pub fn subscribe_reports(&self) -> broadcast::Receiver<Report> {
        self.notes.subscribe()
    }

    /// Logs an answered report, notifies it and records it in the activity history.
    fn record(&self, key: String, value: Value, a: &Answer) {
        let (outcome, reason) = match a {
            Answer::Ok => (Outcome::Ok, None),
            Answer::Rejected(r) => (Outcome::Rejected, Some(r.clone())),
            Answer::BadPayload(_) => (Outcome::BadPayload, None),
            Answer::UnknownKey => (Outcome::UnknownKey, None),
            Answer::Busy => (Outcome::Busy, None),
        };
        match a {
            Answer::Ok | Answer::Rejected(_) => {
                tracing::info!(key, outcome = outcome.as_str(), reason, "keyboard setting changed")
            }
            _ => tracing::debug!(key, outcome = outcome.as_str(), "keyboard setting report"),
        }
        let r = Report {
            t_ms: wall_ms(),
            key,
            value,
            outcome,
            reason,
        };
        {
            let mut q = lock(&self.recent);
            q.push_front(r.clone());
            q.truncate(RECENT_MAX);
        }
        if let (Some(sink), Some(e)) = (self.activity.get(), entry::entry(&r)) {
            sink.record(e);
        }
        let _ = self.notes.send(r);
    }

    /// Answers ERR 3 "busy" (queue full, shutting down) and logs it.
    async fn refuse_busy(&self, req: IncomingRequest, shutdown: &CancellationToken) {
        let (key, value) = readable(&req.payload);
        if reply(req, &Answer::Busy, shutdown).await {
            self.record(key, value, &Answer::Busy);
        }
    }

    /// Runs the handler in a task of its own (so a panic is contained) until it returns or the service
    /// shuts down.
    async fn apply(
        &self,
        h: &ServiceHandle,
        handler: Arc<dyn DeviceSettingHandler>,
        value: m80_proto::Value,
        shutdown: &CancellationToken,
    ) -> Answer {
        let key = handler.key();
        let hh = h.clone();
        let mut task = tokio::spawn(async move { handler.apply(&hh, value).await });
        tokio::select! {
            biased;
            r = &mut task => match r {
                Ok(Ok(())) => Answer::Ok,
                Ok(Err(Rejection(reason))) => Answer::rejected(&reason),
                Err(e) => {
                    tracing::error!(key, error = %e, "settings_device: handler failed; answered busy");
                    Answer::Busy
                }
            },
            _ = shutdown.cancelled() => {
                // Cancel it and wait until its future is gone (dropping it is prompt).
                task.abort();
                let _ = task.await;
                Answer::Busy
            }
        }
    }

    /// One queued report: decode, apply, answer, log.
    async fn process(&self, h: &ServiceHandle, req: IncomingRequest, shutdown: &CancellationToken) {
        let (answer, key, value) = match wire::decode(&req.payload) {
            Err(bad) => (
                Answer::BadPayload(bad.field),
                bad.key.unwrap_or_default(),
                bad.value.as_ref().map_or(Value::Null, cbor_to_json),
            ),
            Ok(c) => {
                let json = cbor_to_json(&c.value);
                let answer = match self.settings.handler(&c.key) {
                    None => Answer::UnknownKey,
                    Some(handler) => self.apply(h, handler, c.value, shutdown).await,
                };
                (answer, c.key, json)
            }
        };
        if reply(req, &answer, shutdown).await {
            self.record(key, value, &answer);
        }
    }

    /// The worker: reports one at a time in arrival order; at shutdown the rest are answered busy.
    async fn run(self: Arc<Self>, h: ServiceHandle, mut rx: mpsc::Receiver<IncomingRequest>) {
        let shutdown = h.shutdown_token();
        loop {
            let req = tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                r = rx.recv() => match r {
                    Some(r) => r,
                    None => break,
                },
            };
            self.process(&h, req, &shutdown).await;
        }
        rx.close();
        // Shutting down: what is still queued gets ERR 3 while the link takes it.
        while let Ok(req) = rx.try_recv() {
            self.refuse_busy(req, &shutdown).await;
        }
    }
}

impl Feature for SettingsDeviceFeature {
    fn name(&self) -> &'static str {
        "settings_device"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let rx = lock(&self.queue_rx).take()?;
        if let Some(log) = activity(&h) {
            match log.register("settings_device", &[entry::KIND]) {
                Ok(sink) => {
                    let _ = self.activity.set(sink);
                }
                Err(e) => tracing::warn!(error = %e, "settings_device: reports are not recorded in the activity history"),
            }
        }
        Some(tokio::spawn(self.run(h, rx)))
    }

    fn serves(&self, chan: u8, method: u16) -> bool {
        chan == m80_proto::chan::CONTROL && method == wire::CHANGED
    }

    fn on_request<'a>(&'a self, h: &'a ServiceHandle, req: IncomingRequest) -> BoxFuture<'a, ()> {
        // On the controller task: queue it and return; only a refusal is answered here.
        Box::pin(async move {
            let shutdown = h.shutdown_token();
            if shutdown.is_cancelled() {
                return self.refuse_busy(req, &shutdown).await;
            }
            if let Err(e) = self.queue.try_send(req) {
                let req = match e {
                    mpsc::error::TrySendError::Full(r) | mpsc::error::TrySendError::Closed(r) => r,
                };
                self.refuse_busy(req, &shutdown).await;
            }
        })
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::SETTINGS_DEVICE_GET]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        _params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::SETTINGS_DEVICE_GET => to_json(self.get()),
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        // Nothing on subscribe: one notification per report answered from now on.
        Some(forward(self.notes.subscribe(), notify::SETTINGS_DEVICE, out))
    }
}
