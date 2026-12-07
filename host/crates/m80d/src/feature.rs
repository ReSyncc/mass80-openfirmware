//! The feature seam: everything a feature of the service plugs into.
//!
//! A feature lives in `src/features/<name>/` and is one [`Feature`] implementation plus a
//! `build` function, registered with one line in `src/features/mod.rs`. Through the trait it gets:
//!
//! * **device side** — device-originated REQs it claims ([`Feature::serves`] →
//!   [`Feature::on_request`]), every device EVT ([`Feature::on_event`]) and the channels it owns
//!   ([`Feature::device_channels`]: other methods there get ERR 1 "unknown method" instead of
//!   "unknown channel");
//! * **link lifecycle** — [`Feature::on_linked`] for every new device session (link generation),
//!   [`Feature::on_unlinked`] when it ends, and [`Feature::start`] for its own long-running task
//!   (timers, periodic pushes) that stops when [`ServiceHandle::shutdown_token`] is cancelled;
//! * **IPC** — its JSON-RPC methods ([`Feature::methods`] → [`Feature::call`], named
//!   `<namespace>.<verb>`) and notification topics ([`Feature::topics`] →
//!   [`Feature::subscribe`]); types live in `m80_ipc::api::<namespace>`;
//! * **configuration** — an optional `[<section>]` in `config.toml` ([`ConfigSection`], read with
//!   [`crate::Config::section`]);
//! * **shared state** — the [`ServiceHandle`] passed to every hook: link, config, other features
//!   ([`ServiceHandle::feature`]); dependencies injected by the embedder or tests come in through
//!   [`FeatureInit`] / [`Extensions`].
//!
//! Hooks run on the service's controller task in registry order and must not block; spawn for
//! anything slow.

use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use m80_ipc::rpc::{code, ErrorObject, Notification};
use m80_link::{IncomingRequest, LinkInfo};
use m80_plugin::PluginHost;
use m80_proto::msg::ErrorCode;
use m80_proto::Frame;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::config::Config;
use crate::error::ServiceError;
use crate::service::{DeviceLister, ServiceHandle};
use crate::stats::StatsSource;

/// A boxed, sendable future (async trait methods without extra dependencies).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where a topic subscription sends its notification lines (one JSON-RPC notification each).
pub type NotifySink = mpsc::Sender<String>;

/// Result of an IPC method.
pub type RpcResult = Result<Value, ErrorObject>;

/// A service feature. See the [module docs](self).
pub trait Feature: Send + Sync + 'static {
    /// Feature id (also the IPC namespace and the `docs/contracts/<id>` directory by convention).
    fn name(&self) -> &'static str;

    /// For [`ServiceHandle::feature`]: return `self`.
    fn as_any(&self) -> &dyn Any;

    /// Starts the feature's own long-running work, once, when the service starts. Must end when
    /// `h.shutdown_token()` is cancelled.
    fn start(self: Arc<Self>, _h: ServiceHandle) -> Option<JoinHandle<()>> {
        None
    }

    /// A new device session was established (new link generation): HELLO done, `info` holds the
    /// device's HELLO response.
    fn on_linked(&self, _h: &ServiceHandle, _info: &Arc<LinkInfo>) {}

    /// The device session ended (the link left `linked`).
    fn on_unlinked(&self, _h: &ServiceHandle) {}

    /// Channels on which this feature answers device-originated REQs. A REQ there that no
    /// feature [`serves`](Feature::serves) gets ERR 1 "unknown method"; on channels nobody owns,
    /// "unknown channel". (Control is always owned.)
    fn device_channels(&self) -> &'static [u8] {
        &[]
    }

    /// True if this feature answers device REQ `(chan, method)`.
    fn serves(&self, _chan: u8, _method: u16) -> bool {
        false
    }

    /// Answers a REQ it [`serves`](Feature::serves). Must reply (`respond*`, `error`, ...).
    fn on_request<'a>(&'a self, _h: &'a ServiceHandle, req: IncomingRequest) -> BoxFuture<'a, ()> {
        Box::pin(async move { req.error(ErrorCode::UnknownMethod, "unknown method").await })
    }

    /// Every EVT from the device (filter by `f.chan` / `f.method`).
    fn on_event(&self, _h: &ServiceHandle, _f: &Frame) {}

    /// The IPC methods this feature implements (full names, e.g. `"files.push"`).
    fn methods(&self) -> &'static [&'static str] {
        &[]
    }

    /// Executes one of [`methods`](Feature::methods). `params` is the raw JSON-RPC `params`
    /// (decode with [`params`]).
    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        method: &'a str,
        _params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move { Err(method_not_found(method)) })
    }

    /// Notification topics this feature serves (declared in its `m80_ipc::api` namespace).
    fn topics(&self) -> &'static [&'static str] {
        &[]
    }

    /// Starts forwarding `topic` notifications to one IPC connection; the task is aborted on
    /// unsubscribe/disconnect. [`forward`] covers the common broadcast case.
    fn subscribe(
        &self,
        _h: &ServiceHandle,
        _topic: &str,
        _out: NotifySink,
    ) -> Option<JoinHandle<()>> {
        None
    }
}

/// A feature's `config.toml` section: its name and a validator run by
/// [`Config::validate`](crate::Config::validate) (unknown sections are rejected).
#[derive(Debug, Clone, Copy)]
pub struct ConfigSection {
    /// Section name, e.g. `"power"` for `[power]`.
    pub name: &'static str,
    /// Checks the section (deserialise it with `deny_unknown_fields` and check ranges).
    pub validate: fn(&toml::Value) -> Result<(), String>,
}

/// Type-keyed values injected by the embedder or tests for features to take at build time
/// (e.g. a fake idle source). Built-in dependencies have dedicated [`FeatureInit`] fields.
#[derive(Default)]
pub struct Extensions(BTreeMap<TypeId, Box<dyn Any + Send>>);

impl std::fmt::Debug for Extensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Extensions({} entries)", self.0.len())
    }
}

impl Extensions {
    /// Adds (or replaces) the value of type `T`.
    pub fn insert<T: Any + Send>(&mut self, v: T) -> &mut Self {
        self.0.insert(TypeId::of::<T>(), Box::new(v));
        self
    }

    /// Takes the value of type `T`, if one was inserted.
    pub fn take<T: Any + Send>(&mut self) -> Option<T> {
        self.0
            .remove(&TypeId::of::<T>())
            .and_then(|b| b.downcast::<T>().ok())
            .map(|b| *b)
    }

    /// True if a value of type `T` was inserted (and not taken yet).
    pub fn contains<T: Any + Send>(&self) -> bool {
        self.0.contains_key(&TypeId::of::<T>())
    }
}

/// Starts a service without some of its registered features (**tests only**; the service binary
/// never inserts it). Insert into [`ServiceOptions::extensions`](crate::ServiceOptions): the
/// named features (their registry names, e.g. `"theme"`) are not built, so the service is one in
/// which they were never registered: [`ServiceHandle::feature`] answers `None` for them, their
/// IPC methods are unknown, and nothing they would register at start is registered.
///
/// This is how a test puts its own fake in the place of a real feature that would otherwise
/// claim the same seam entry: a fake `theme` section provider (`profile::sections`) or a fake
/// handler for the keys `theme` / `power.override` (`settings_device::device_settings`), which
/// the seams rightly refuse to register twice. Only optional features can be left out: the core
/// features the service itself relies on ([`CORE_FEATURES`]) cannot, and an unknown name is a
/// test bug; both panic in [`Service::start`](crate::Service::start).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WithoutFeatures(pub Vec<&'static str>);

/// The features [`ServiceHandle`]'s own methods use (`status`, `devices`, `files_push`, ...);
/// [`WithoutFeatures`] cannot leave them out.
pub const CORE_FEATURES: [&str; 8] = [
    "stats",
    "time",
    "plugins",
    "devices",
    "settings",
    "files",
    "log",
    "lifecycle",
];

/// What features are built from: the configuration plus the dependencies of
/// [`ServiceOptions`](crate::ServiceOptions), each taken by the feature that needs it.
pub struct FeatureInit<'a> {
    /// Configuration.
    pub config: &'a Config,
    /// Stats provider (taken by the stats feature).
    pub stats: Option<Box<dyn StatsSource>>,
    /// Serial port enumeration (taken by the devices feature).
    pub devices: Option<Arc<dyn DeviceLister>>,
    /// Runtime for plugins' host halves (taken by the plugins feature).
    pub plugin_host: Option<Box<dyn PluginHost>>,
    /// Anything else, by type.
    pub extensions: Extensions,
}

impl std::fmt::Debug for FeatureInit<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FeatureInit")
            .field("stats", &self.stats.is_some())
            .field("devices", &self.devices.is_some())
            .field("plugin_host", &self.plugin_host.is_some())
            .field("extensions", &self.extensions)
            .finish()
    }
}

// ------------------------------------------------------------------------------------------
// helpers for feature implementations

/// Decodes JSON-RPC `params` (absent / `null` = `{}`); errors are `-32602`.
pub fn params<T: DeserializeOwned>(p: Option<Value>) -> Result<T, ErrorObject> {
    let p = match p {
        None | Some(Value::Null) => json!({}),
        Some(v @ Value::Object(_)) => v,
        Some(_) => {
            return Err(ErrorObject::new(
                code::INVALID_PARAMS,
                "params must be an object",
            ))
        }
    };
    serde_json::from_value(p).map_err(|e| ErrorObject::new(code::INVALID_PARAMS, e.to_string()))
}

/// Serialises a result.
pub fn to_json<T: serde::Serialize>(v: T) -> RpcResult {
    serde_json::to_value(v).map_err(|e| ErrorObject::new(code::INTERNAL_ERROR, e.to_string()))
}

/// Maps a service error to its JSON-RPC error.
pub fn rpc_err(e: ServiceError) -> ErrorObject {
    e.to_rpc()
}

/// The `-32601` error for an unknown method.
pub fn method_not_found(method: &str) -> ErrorObject {
    ErrorObject::new(code::METHOD_NOT_FOUND, format!("unknown method {method:?}"))
}

/// One notification line.
pub fn notification_line<T: serde::Serialize>(method: &str, params: T) -> String {
    serde_json::to_string(&Notification::new(method, params)).unwrap_or_else(|_| "null".into())
}

/// Forwards every value of a broadcast channel as notification `method` until the connection
/// closes. Lagging receivers skip ahead (notifications are "latest value" streams).
pub fn forward<T: serde::Serialize + Clone + Send + 'static>(
    mut rx: broadcast::Receiver<T>,
    method: &'static str,
    out: NotifySink,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(v) => {
                    if let Err(mpsc::error::TrySendError::Closed(_)) =
                        out.try_send(notification_line(method, v))
                    {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}
