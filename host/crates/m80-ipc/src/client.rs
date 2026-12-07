//! Async JSON-RPC client for the service.
//!
//! ```no_run
//! # async fn demo() -> Result<(), m80_ipc::ClientError> {
//! let mut client = m80_ipc::Client::connect(&m80_ipc::paths::endpoint(None)).await?;
//! let status = client.status().await?;
//! println!("{}", status.link.state);
//! let mut notes = client.take_notifications().unwrap();
//! client.subscribe(&[m80_ipc::api::Topic::Stats]).await?;
//! while let Some(n) = notes.recv().await {
//!     println!("{} {}", n.method, n.params);
//! }
//! # Ok(()) }
//! ```

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use crate::api::{self, method, Topic};
use crate::local;
use crate::rpc::{ErrorObject, Notification, Request, Response, ServerMessage, V2};

/// Client errors.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// Could not connect / I/O failure.
    #[error("ipc i/o: {0}")]
    Io(#[from] std::io::Error),
    /// The server returned a JSON-RPC error.
    #[error("{0}")]
    Rpc(ErrorObject),
    /// The result did not have the expected shape.
    #[error("unexpected response: {0}")]
    Decode(String),
    /// The connection closed before a response arrived.
    #[error("connection closed")]
    Closed,
}

impl ClientError {
    /// The JSON-RPC error code, if this is an RPC error.
    pub fn rpc_code(&self) -> Option<i64> {
        match self {
            ClientError::Rpc(e) => Some(e.code),
            _ => None,
        }
    }
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Response>>>>;

/// A connection to the service.
#[derive(Debug)]
pub struct Client {
    out: mpsc::Sender<String>,
    pending: Pending,
    next_id: AtomicU64,
    notifications: Option<mpsc::Receiver<Notification>>,
}

impl Client {
    /// Connects to the endpoint at `path` (see [`crate::paths::endpoint`]).
    pub async fn connect(path: &str) -> Result<Client, ClientError> {
        let stream = local::connect(path).await?;
        Ok(Client::from_stream(stream))
    }

    /// Wraps an already-connected stream.
    pub fn from_stream(stream: local::BoxStream) -> Client {
        let (rd, mut wr) = tokio::io::split(stream);
        let (out_tx, mut out_rx) = mpsc::channel::<String>(64);
        let (note_tx, note_rx) = mpsc::channel::<Notification>(1024);
        let pending: Pending = Arc::default();

        tokio::spawn(async move {
            while let Some(mut line) = out_rx.recv().await {
                line.push('\n');
                if wr.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });

        let p2 = pending.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(rd).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match serde_json::from_str::<ServerMessage>(&line) {
                    Ok(ServerMessage::Response(r)) => {
                        let tx = r.id.as_u64().and_then(|id| {
                            p2.lock().unwrap_or_else(|e| e.into_inner()).remove(&id)
                        });
                        if let Some(tx) = tx {
                            let _ = tx.send(r);
                        }
                    }
                    Ok(ServerMessage::Notification(n)) => {
                        // Drop notifications if the consumer is not keeping up.
                        let _ = note_tx.try_send(n);
                    }
                    Err(_) => {}
                }
            }
            // Connection closed: fail all waiters.
            p2.lock().unwrap_or_else(|e| e.into_inner()).clear();
        });

        Client {
            out: out_tx,
            pending,
            next_id: AtomicU64::new(1),
            notifications: Some(note_rx),
        }
    }

    /// Takes the notification stream (once).
    pub fn take_notifications(&mut self) -> Option<mpsc::Receiver<Notification>> {
        self.notifications.take()
    }

    /// Calls `method` with raw JSON params.
    pub async fn call_raw(&self, method: &str, params: Value) -> Result<Value, ClientError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = Request {
            jsonrpc: V2,
            id: Some(json!(id)),
            method: method.to_owned(),
            params: Some(params),
        };
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        let line = serde_json::to_string(&req).map_err(|e| ClientError::Decode(e.to_string()))?;
        self.out.send(line).await.map_err(|_| ClientError::Closed)?;
        let rsp = rx.await.map_err(|_| ClientError::Closed)?;
        match (rsp.error, rsp.result) {
            (Some(e), _) => Err(ClientError::Rpc(e)),
            (None, r) => Ok(r.unwrap_or(Value::Null)),
        }
    }

    /// Calls `method` with typed params and result.
    pub async fn call<P: Serialize, R: DeserializeOwned>(
        &self,
        method: &str,
        params: &P,
    ) -> Result<R, ClientError> {
        let p = serde_json::to_value(params).map_err(|e| ClientError::Decode(e.to_string()))?;
        let v = self.call_raw(method, p).await?;
        serde_json::from_value(v).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// `status`.
    pub async fn status(&self) -> Result<api::Status, ClientError> {
        self.call(method::STATUS, &json!({})).await
    }

    /// `devices.list`.
    pub async fn devices_list(&self) -> Result<api::DevicesList, ClientError> {
        self.call(method::DEVICES_LIST, &json!({})).await
    }

    /// `devices.reboot`.
    pub async fn devices_reboot(&self, mode: &str) -> Result<api::Empty, ClientError> {
        self.call(method::DEVICES_REBOOT, &json!({ "mode": mode }))
            .await
    }

    /// `time.sync`.
    pub async fn time_sync(&self) -> Result<api::TimeSyncResult, ClientError> {
        self.call(method::TIME_SYNC, &json!({})).await
    }

    /// `settings.get`.
    pub async fn settings_get(&self, key: &str) -> Result<api::SettingValue, ClientError> {
        self.call(
            method::SETTINGS_GET,
            &api::SettingsGetParams { key: key.into() },
        )
        .await
    }

    /// `settings.set`.
    pub async fn settings_set(&self, key: &str, value: Value) -> Result<api::Empty, ClientError> {
        self.call(
            method::SETTINGS_SET,
            &api::SettingsSetParams {
                key: key.into(),
                value,
            },
        )
        .await
    }

    /// `files.push` (queues the upload; `xfer_id` identifies its `transfers` notifications).
    pub async fn files_push(
        &self,
        local: &str,
        remote: &str,
    ) -> Result<api::FilesPushResult, ClientError> {
        self.call(
            method::FILES_PUSH,
            &api::FilesPushParams {
                local: local.into(),
                remote: remote.into(),
            },
        )
        .await
    }

    /// `plugins.list`.
    pub async fn plugins_list(&self) -> Result<api::PluginsList, ClientError> {
        self.call(method::PLUGINS_LIST, &json!({})).await
    }

    /// `plugins.install`.
    pub async fn plugins_install(
        &self,
        path: &str,
        enable: bool,
    ) -> Result<api::PluginsInstallResult, ClientError> {
        self.call(
            method::PLUGINS_INSTALL,
            &api::PluginsInstallParams {
                path: path.into(),
                enable,
            },
        )
        .await
    }

    /// `plugins.enable`.
    pub async fn plugins_enable(&self, id: &str) -> Result<api::Empty, ClientError> {
        self.call(
            method::PLUGINS_ENABLE,
            &api::PluginIdParams { id: id.into() },
        )
        .await
    }

    /// `plugins.disable`.
    pub async fn plugins_disable(&self, id: &str) -> Result<api::Empty, ClientError> {
        self.call(
            method::PLUGINS_DISABLE,
            &api::PluginIdParams { id: id.into() },
        )
        .await
    }

    /// `plugins.uninstall`.
    pub async fn plugins_uninstall(&self, id: &str) -> Result<api::Empty, ClientError> {
        self.call(
            method::PLUGINS_UNINSTALL,
            &api::PluginIdParams { id: id.into() },
        )
        .await
    }

    /// `subscribe`.
    pub async fn subscribe(&self, topics: &[Topic]) -> Result<api::TopicsResult, ClientError> {
        self.call(
            method::SUBSCRIBE,
            &api::TopicsParams {
                topics: topics.to_vec(),
            },
        )
        .await
    }

    /// `unsubscribe`.
    pub async fn unsubscribe(&self, topics: &[Topic]) -> Result<api::TopicsResult, ClientError> {
        self.call(
            method::UNSUBSCRIBE,
            &api::TopicsParams {
                topics: topics.to_vec(),
            },
        )
        .await
    }
}
