//! Connection to `m80d`: request forwarding, notification forwarding, reconnect.
//!
//! Besides one method per pre-existing IPC call, the bridge has a generic passthrough so new IPC
//! methods and notification topics need no change here: [`Bridge::rpc`] forwards any method, and
//! [`Bridge::subscribe_topics`] adds topics whose notifications are emitted as [`EV_NOTIFICATION`].
//!
//! Two ways to drive it: [`Bridge::run`] keeps a connection by itself (reconnect with back-off; what
//! the bridge did before the lifecycle contract, kept for its tests), or the app's
//! [`crate::lifecycle::Supervisor`] owns the connection and hands the bridge a client only while the
//! service is confirmed ([`Bridge::set_confirmed`]; `docs/contracts/lifecycle/README.md` "Confirmed"):
//! `m80:connection` then says `connected: true` exactly in the state `running`, and every passthrough
//! call answers `service_down` in every other state.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ipc::api::{method, notify};
use m80_ipc::rpc::Notification;
use m80_ipc::{Client, ClientError};
use serde::Serialize;
use serde_json::{json, Value};

/// Event: the connection to the service went up or down. Payload `{connected, endpoint}`.
pub const EV_CONNECTION: &str = "m80:connection";
/// Event: `link.state` notification payload (`LinkStatus`).
pub const EV_LINK: &str = "m80:link";
/// Event: `stats` notification payload (`StatsSnapshot`, protocol units).
pub const EV_STATS: &str = "m80:stats";
/// Event: a notification of a topic added with [`Bridge::subscribe_topics`]. Payload
/// `{"method": <notification method>, "params": <params, unchanged>}`.
pub const EV_NOTIFICATION: &str = "m80:notification";

/// Topics every connection subscribes to; their notifications have their own events. Everything
/// else (e.g. `transfers`, `power`) is a feature topic added with [`Bridge::subscribe_topics`].
const BASE_TOPICS: [&str; 2] = ["link", "stats"];

/// Whether a notification `method` belongs to `topic`: the method is the topic name or starts
/// with `<topic>.` (`power` → `power`, `power.changed`); topic `log` delivers `device.log`.
pub fn topic_covers(topic: &str, method: &str) -> bool {
    method == topic
        || method
            .strip_prefix(topic)
            .is_some_and(|rest| rest.starts_with('.'))
        || (topic == "log" && method == notify::DEVICE_LOG)
}

/// Where events go (Tauri's `AppHandle` in the app, a recorder in tests).
pub trait EventSink: Send + Sync + 'static {
    /// Emits `event` with `payload` to the frontend.
    fn emit(&self, event: &str, payload: Value);
}

/// Error returned to the frontend (serialised as `{kind, ...}`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiError {
    /// The service is not running / the connection dropped.
    ServiceDown {
        /// Human-readable detail.
        message: String,
    },
    /// The service answered with a JSON-RPC error.
    Rpc {
        /// JSON-RPC error code.
        code: i64,
        /// Message from the service.
        message: String,
        /// Optional structured data (e.g. device error).
        #[serde(skip_serializing_if = "Option::is_none")]
        data: Option<Value>,
    },
    /// Anything else (undecodable response, ...).
    Internal {
        /// Human-readable detail.
        message: String,
    },
}

impl From<ClientError> for UiError {
    fn from(e: ClientError) -> Self {
        match e {
            ClientError::Io(e) => UiError::ServiceDown {
                message: e.to_string(),
            },
            ClientError::Closed => UiError::ServiceDown {
                message: "connection to the service closed".into(),
            },
            ClientError::Rpc(o) => UiError::Rpc {
                code: o.code,
                message: o.message,
                data: o.data,
            },
            ClientError::Decode(m) => UiError::Internal { message: m },
        }
    }
}

/// The bridge to the service.
pub struct Bridge {
    endpoint: Mutex<String>,
    sink: Arc<dyn EventSink>,
    client: Mutex<Option<Arc<Client>>>,
    /// Extra topics asked for by the frontend; subscribed on every (re)connect.
    topics: Mutex<BTreeSet<String>>,
    /// The last `m80:connection` value emitted (`None`: none yet).
    announced: Mutex<Option<bool>>,
    retry_min: Duration,
    retry_max: Duration,
}

impl Bridge {
    /// New bridge for the socket / pipe at `endpoint`.
    pub fn new(endpoint: String, sink: Arc<dyn EventSink>) -> Self {
        Self::with_retry(
            endpoint,
            sink,
            Duration::from_millis(500),
            Duration::from_secs(3),
        )
    }

    /// Like [`Bridge::new`] with an explicit reconnect delay range.
    pub fn with_retry(
        endpoint: String,
        sink: Arc<dyn EventSink>,
        retry_min: Duration,
        retry_max: Duration,
    ) -> Self {
        Bridge {
            endpoint: Mutex::new(endpoint),
            sink,
            client: Mutex::new(None),
            topics: Mutex::new(BTreeSet::new()),
            announced: Mutex::new(None),
            retry_min,
            retry_max,
        }
    }

    /// The endpoint the bridge connects to (and names in `m80:connection`).
    pub fn endpoint(&self) -> String {
        self.endpoint
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Changes the endpoint (the Supervisor: `M80D_SOCKET`, else `Diagnosis.endpoint` of the app's m80d).
    /// Takes effect at the next connection.
    pub fn set_endpoint(&self, endpoint: impl Into<String>) {
        *self.endpoint.lock().unwrap_or_else(|e| e.into_inner()) = endpoint.into();
    }

    fn current(&self) -> Option<Arc<Client>> {
        self.client
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_client(&self, c: Option<Arc<Client>>) {
        *self.client.lock().unwrap_or_else(|e| e.into_inner()) = c;
    }

    fn connection_payload(&self, connected: bool) -> Value {
        json!({"connected": connected, "endpoint": self.endpoint()})
    }

    /// Current connection state, same shape as the [`EV_CONNECTION`] payload.
    pub fn connection_state(&self) -> Value {
        self.connection_payload(self.current().is_some())
    }

    /// Forwards one request. Fails with [`UiError::ServiceDown`] if not connected.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, UiError> {
        let client = self.current().ok_or_else(|| UiError::ServiceDown {
            message: format!(
                "the m80d service is not running (no connection to {})",
                self.endpoint()
            ),
        })?;
        Ok(client.call_raw(method, params).await?)
    }

    /// Generic passthrough: forwards any `method` with `params` (default `{}`) unchanged and
    /// returns the result unchanged, like the dedicated methods below. `subscribe`/`unsubscribe`
    /// are refused (the bridge owns the connection's topics): use [`Bridge::subscribe_topics`].
    pub async fn rpc(&self, method: &str, params: Option<Value>) -> Result<Value, UiError> {
        if method == method::SUBSCRIBE || method == method::UNSUBSCRIBE {
            return Err(UiError::Internal {
                message: format!("`{method}` is managed by the bridge; use subscribe_topics"),
            });
        }
        self.call(method, params.unwrap_or_else(|| json!({}))).await
    }

    /// Adds notification topics on top of `link`/`stats`. They are remembered for
    /// the life of the bridge and subscribed on every (re)connect, one by one; notifications
    /// belonging to them ([`topic_covers`]) are emitted as [`EV_NOTIFICATION`]. When connected,
    /// each given topic is also subscribed now and the first failure is returned after trying all
    /// of them (a service that does not know a topic answers `-32602`; the connection and the
    /// other topics are unaffected). Disconnected: `Ok`, they apply on connect.
    /// Result: `{"topics": [every remembered topic]}`.
    pub async fn subscribe_topics(&self, topics: Vec<String>) -> Result<Value, UiError> {
        self.topic_set().extend(topics.iter().cloned());
        if let Some(client) = self.current() {
            let mut first_err = None;
            for t in &topics {
                if let Err(e) = subscribe(&client, &[t.as_str()]).await {
                    first_err.get_or_insert(UiError::from(e));
                }
            }
            if let Some(e) = first_err {
                return Err(e);
            }
        }
        Ok(json!({"topics": self.topic_set().iter().collect::<Vec<_>>()}))
    }

    fn topic_set(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.topics.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wants(&self, method: &str) -> bool {
        self.topic_set().iter().any(|t| topic_covers(t, method))
    }

    /// `status`.
    pub async fn status(&self) -> Result<Value, UiError> {
        self.call(method::STATUS, json!({})).await
    }
    /// `devices.list`.
    pub async fn devices_list(&self) -> Result<Value, UiError> {
        self.call(method::DEVICES_LIST, json!({})).await
    }
    /// `time.sync`.
    pub async fn time_sync(&self) -> Result<Value, UiError> {
        self.call(method::TIME_SYNC, json!({})).await
    }
    /// `settings.get`.
    pub async fn settings_get(&self, key: &str) -> Result<Value, UiError> {
        self.call(method::SETTINGS_GET, json!({"key": key})).await
    }
    /// `settings.set`.
    pub async fn settings_set(&self, key: &str, value: Value) -> Result<Value, UiError> {
        self.call(method::SETTINGS_SET, json!({"key": key, "value": value}))
            .await
    }
    /// `plugins.list`.
    pub async fn plugins_list(&self) -> Result<Value, UiError> {
        self.call(method::PLUGINS_LIST, json!({})).await
    }
    /// `plugins.install`.
    pub async fn plugins_install(&self, path: &str, enable: bool) -> Result<Value, UiError> {
        self.call(
            method::PLUGINS_INSTALL,
            json!({"path": path, "enable": enable}),
        )
        .await
    }
    /// `plugins.enable`.
    pub async fn plugins_enable(&self, id: &str) -> Result<Value, UiError> {
        self.call(method::PLUGINS_ENABLE, json!({"id": id})).await
    }
    /// `plugins.disable`.
    pub async fn plugins_disable(&self, id: &str) -> Result<Value, UiError> {
        self.call(method::PLUGINS_DISABLE, json!({"id": id})).await
    }
    /// `plugins.uninstall`.
    pub async fn plugins_uninstall(&self, id: &str) -> Result<Value, UiError> {
        self.call(method::PLUGINS_UNINSTALL, json!({"id": id}))
            .await
    }

    /// Supervised mode: subscribes `client` to `link`/`stats` and, one by one, to every remembered
    /// topic (an unknown one fails alone and is ignored). Fails only when the base subscription fails.
    pub async fn attach(&self, client: &Client) -> Result<(), ClientError> {
        subscribe(client, &BASE_TOPICS).await?;
        let extra: Vec<String> = self.topic_set().iter().cloned().collect();
        for t in &extra {
            let _ = subscribe(client, &[t.as_str()]).await;
        }
        Ok(())
    }

    /// Supervised mode: the connection passthrough calls use, `Some` exactly while the service is
    /// confirmed (state `running`), `None` otherwise. Emits `m80:connection` when the value changes.
    pub fn set_confirmed(&self, client: Option<Arc<Client>>) {
        let connected = client.is_some();
        self.set_client(client);
        self.announce(connected);
    }

    /// Emits one notification as its event: `link.state` → [`EV_LINK`], `stats` → [`EV_STATS`], a
    /// remembered topic's → [`EV_NOTIFICATION`]; anything else is dropped.
    pub fn forward(&self, n: Notification) {
        let event = match n.method.as_str() {
            notify::LINK_STATE => EV_LINK,
            notify::STATS => EV_STATS,
            m if self.wants(m) => {
                self.sink.emit(
                    EV_NOTIFICATION,
                    json!({"method": n.method, "params": n.params}),
                );
                return;
            }
            _ => return,
        };
        self.sink.emit(event, n.params);
    }

    /// Maintains the connection forever: connect, subscribe, forward notifications, and
    /// reconnect with a short back-off when the service goes away. Never returns; abort the task
    /// to stop it. (The app uses the Supervisor instead; this is the bridge on its own.)
    pub async fn run(&self) {
        let mut delay = self.retry_min;
        loop {
            match self.connect_once().await {
                Ok((client, mut notes)) => {
                    delay = self.retry_min;
                    self.set_confirmed(Some(client.clone()));
                    // After `set_client`: a topic added from now on is subscribed by
                    // `subscribe_topics` itself. Unknown topics fail alone and are ignored.
                    let extra: Vec<String> = self.topic_set().iter().cloned().collect();
                    for t in &extra {
                        let _ = subscribe(&client, &[t.as_str()]).await;
                    }
                    while let Some(n) = notes.recv().await {
                        self.forward(n);
                    }
                    self.set_confirmed(None);
                }
                Err(_) => {
                    self.announce(false);
                }
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(self.retry_max);
        }
    }

    fn announce(&self, connected: bool) {
        let mut last = self.announced.lock().unwrap_or_else(|e| e.into_inner());
        // Held while emitting, so two changes are emitted in the order they happened.
        if *last != Some(connected) {
            *last = Some(connected);
            self.sink
                .emit(EV_CONNECTION, self.connection_payload(connected));
        }
    }

    async fn connect_once(
        &self,
    ) -> Result<
        (
            Arc<Client>,
            tokio::sync::mpsc::Receiver<m80_ipc::rpc::Notification>,
        ),
        ClientError,
    > {
        let mut client = Client::connect(&self.endpoint()).await?;
        let notes = client.take_notifications().ok_or(ClientError::Closed)?;
        subscribe(&client, &BASE_TOPICS).await?;
        Ok((Arc::new(client), notes))
    }
}

/// `subscribe` with topic names as plain strings: the result is not decoded, so topics this build
/// of `m80-ipc` does not know are fine.
async fn subscribe(client: &Client, topics: &[&str]) -> Result<Value, ClientError> {
    client
        .call_raw(method::SUBSCRIBE, json!({ "topics": topics }))
        .await
}
