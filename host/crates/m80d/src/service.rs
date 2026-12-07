//! The service core.
//!
//! [`Service::start`] builds the registered features (`crate::features`), spawns the link
//! supervisor (m80-link), each feature's own task ([`Feature::start`]) and a *controller* task
//! that:
//!
//! * tracks device sessions (link generations) and calls every feature's
//!   [`Feature::on_linked`] / [`Feature::on_unlinked`] in registry order;
//! * routes device-initiated requests to the feature that [`serves`](Feature::serves) them
//!   (answering control.PING itself, and ERR 1 "unknown method" / "unknown channel" otherwise);
//! * hands every device EVT to every feature ([`Feature::on_event`]).
//!
//! [`ServiceHandle`] is the API the IPC server, features and tests call. The behaviour of time
//! sync, stats, files, plugins, settings, device enumeration and device logs lives in their
//! features; the methods here for them are thin conveniences.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use m80_ipc::api;
use m80_link::{
    Connector, IncomingRequest, Link, LinkHandle, LinkInfo, LinkState, PortInfo, SessionHandle,
    UsbFilter,
};
use m80_plugin::PluginHost;
use m80_proto::chan::{self, control};
use m80_proto::msg::ErrorCode;
use m80_proto::Frame;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::convert;
use crate::error::ServiceError;
use crate::feature::{Extensions, Feature, FeatureInit};
use crate::features;
use crate::features::devices::DevicesFeature;
use crate::features::files::FilesFeature;
use crate::features::log::LogFeature;
use crate::features::plugins::PluginsFeature;
use crate::features::settings::SettingsFeature;
use crate::features::stats::StatsFeature;
use crate::features::time::TimeFeature;
use crate::stats::StatsSource;

/// Enumerates serial ports for `devices.list`.
pub trait DeviceLister: Send + Sync + 'static {
    /// Lists ports, marking the ones that match the configured USB filter.
    fn list(&self) -> io::Result<Vec<PortInfo>>;
}

/// Real serial enumeration (feature `serial`).
#[derive(Debug, Clone)]
pub struct SerialLister(pub UsbFilter);

impl DeviceLister for SerialLister {
    #[cfg(feature = "serial")]
    fn list(&self) -> io::Result<Vec<PortInfo>> {
        m80_link::list_ports(&self.0)
    }

    #[cfg(not(feature = "serial"))]
    fn list(&self) -> io::Result<Vec<PortInfo>> {
        Ok(Vec::new())
    }
}

/// Fixed list (tests).
#[derive(Debug, Clone, Default)]
pub struct StaticLister(pub Vec<PortInfo>);

impl DeviceLister for StaticLister {
    fn list(&self) -> io::Result<Vec<PortInfo>> {
        Ok(self.0.clone())
    }
}

/// Everything the service needs; tests substitute the connector, stats source, lister and host.
pub struct ServiceOptions {
    /// Configuration.
    pub config: Config,
    /// Where the config was loaded from (reported by `status`).
    pub config_path: PathBuf,
    /// Opens transports to the device.
    pub connector: Arc<dyn Connector>,
    /// Stats provider.
    pub stats: Box<dyn StatsSource>,
    /// Serial port enumeration.
    pub devices: Arc<dyn DeviceLister>,
    /// Runtime for plugins' host halves.
    pub plugin_host: Box<dyn PluginHost>,
    /// IPC endpoint path (reported by `status`).
    pub ipc_path: String,
    /// Dependencies for features, by type (e.g. a test's fake source); see [`FeatureInit`].
    pub extensions: Extensions,
}

impl std::fmt::Debug for ServiceOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceOptions")
            .field("endpoint", &self.connector.describe())
            .field("ipc_path", &self.ipc_path)
            .finish()
    }
}

struct Shared {
    cfg: Config,
    config_path: PathBuf,
    ipc_path: String,
    started: Instant,
    link: LinkHandle,
    generation: AtomicU64,
    features: Vec<Arc<dyn Feature>>,
    shutdown: CancellationToken,
}

/// Cloneable API to the running service.
#[derive(Clone)]
pub struct ServiceHandle {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for ServiceHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceHandle")
            .field("endpoint", &self.shared.link.endpoint())
            .finish()
    }
}

/// The running service.
#[derive(Debug)]
pub struct Service {
    handle: ServiceHandle,
    link: Link,
    tasks: Vec<JoinHandle<()>>,
}

impl Service {
    /// Builds the features and starts the link supervisor, the features' tasks and the
    /// controller. Must be called inside a Tokio runtime.
    pub fn start(opts: ServiceOptions) -> Service {
        let (link, incoming) = Link::spawn(opts.connector.clone(), opts.config.link_config());
        let mut init = FeatureInit {
            config: &opts.config,
            stats: Some(opts.stats),
            devices: Some(opts.devices),
            plugin_host: Some(opts.plugin_host),
            extensions: opts.extensions,
        };
        let features = features::build(&mut init);
        let shutdown = CancellationToken::new();
        let shared = Arc::new(Shared {
            cfg: opts.config,
            config_path: opts.config_path,
            ipc_path: opts.ipc_path,
            started: Instant::now(),
            link: link.handle(),
            generation: AtomicU64::new(0),
            features,
            shutdown: shutdown.clone(),
        });
        let handle = ServiceHandle { shared };
        let mut tasks: Vec<JoinHandle<()>> = handle
            .shared
            .features
            .iter()
            .filter_map(|f| f.clone().start(handle.clone()))
            .collect();
        let ctl = Controller {
            h: handle.clone(),
            state_rx: link.handle().watch_state(),
            events: link.handle().subscribe_events(),
            incoming,
            shutdown,
            generation: 0,
            linked: false,
        };
        tasks.insert(0, tokio::spawn(ctl.run()));
        Service {
            handle,
            link,
            tasks,
        }
    }

    /// Handle for IPC and tests.
    pub fn handle(&self) -> ServiceHandle {
        self.handle.clone()
    }

    /// Stops the controller, the features' tasks and the link (closing the transport) and
    /// waits for all of them.
    pub async fn shutdown(self) {
        self.handle.shared.shutdown.cancel();
        for t in self.tasks {
            let _ = t.await;
        }
        self.link.shutdown().await;
    }
}

impl ServiceHandle {
    /// The link handle.
    pub fn link(&self) -> &LinkHandle {
        &self.shared.link
    }

    /// Configuration in effect.
    pub fn config(&self) -> &Config {
        &self.shared.cfg
    }

    /// Cancelled when the service shuts down (features' tasks stop on it).
    pub fn shutdown_token(&self) -> CancellationToken {
        self.shared.shutdown.clone()
    }

    /// Every registered feature, in registry order.
    pub fn features(&self) -> &[Arc<dyn Feature>] {
        &self.shared.features
    }

    /// The registered feature of type `T`, if any.
    pub fn feature<T: Feature>(&self) -> Option<&T> {
        self.shared
            .features
            .iter()
            .find_map(|f| f.as_any().downcast_ref::<T>())
    }

    /// The registered feature of type `T` (for built-in features, which are always present).
    pub fn feature_ref<T: Feature>(&self) -> &T {
        self.feature::<T>()
            .unwrap_or_else(|| panic!("feature {} is not registered", std::any::type_name::<T>()))
    }

    /// Observes link state changes.
    pub fn watch_link(&self) -> watch::Receiver<LinkState> {
        self.shared.link.watch_state()
    }

    /// The current device session and its HELLO data, or [`ServiceError::NotLinked`].
    pub fn linked(&self) -> Result<(SessionHandle, Arc<LinkInfo>), ServiceError> {
        let st = self.shared.link.state();
        let info = st.linked().cloned().ok_or(ServiceError::NotLinked)?;
        let session = self.shared.link.session().ok_or(ServiceError::NotLinked)?;
        Ok((session, info))
    }

    /// Current link status (with the page the device shows, `docs/contracts/gaps1/README.md` "Row 3").
    pub fn link_status(&self) -> api::LinkStatus {
        let l = &self.shared.link;
        let state = l.state();
        let page = state
            .linked()
            .and_then(|li| self.feature_ref::<DevicesFeature>().page(li.generation));
        convert::link_status(
            &state,
            l.endpoint(),
            l.device_info().as_ref(),
            self.shared.generation.load(Ordering::Relaxed),
            page.as_deref(),
        )
    }

    /// Changes whenever something `link_status` reports changes: the link state, and the page the
    /// device shows (the `link.state` notifications).
    pub fn watch_link_status(&self) -> LinkStatusWatch {
        LinkStatusWatch {
            state: self.watch_link(),
            page: self.feature_ref::<DevicesFeature>().watch_page(),
        }
    }

    /// `status`.
    pub fn status(&self) -> api::Status {
        let stats = self.feature_ref::<StatsFeature>();
        api::Status {
            service: api::ServiceInfo {
                version: env!("CARGO_PKG_VERSION").into(),
                pid: std::process::id(),
                uptime_ms: self.shared.started.elapsed().as_millis() as u64,
                ipc_path: self.shared.ipc_path.clone(),
                config_path: self.shared.config_path.display().to_string(),
                process: crate::features::lifecycle::process_info(self),
                last_time_sync_ms: self.feature_ref::<TimeFeature>().last_sync_ms(),
            },
            link: self.link_status(),
            stats_stream: stats.stream(),
            last_stats: stats.last(),
            problems: crate::features::lifecycle::problems(self).list(),
        }
    }

    // ---- conveniences for the built-in features (the IPC server goes through Feature::call)

    /// Observes STATS stream settings.
    pub fn watch_stream(&self) -> watch::Receiver<api::StatsStream> {
        self.feature_ref::<StatsFeature>().watch_stream()
    }

    /// Stats pushed to the device.
    pub fn subscribe_stats(&self) -> broadcast::Receiver<api::StatsSnapshot> {
        self.feature_ref::<StatsFeature>().subscribe_samples()
    }

    /// Device log lines.
    pub fn subscribe_log(&self) -> broadcast::Receiver<api::DeviceLog> {
        self.feature_ref::<LogFeature>().subscribe_lines()
    }

    /// Transfer progress.
    pub fn subscribe_transfers(&self) -> broadcast::Receiver<api::TransferProgress> {
        self.feature_ref::<FilesFeature>().subscribe_transfers()
    }

    /// `devices.list`.
    pub fn devices(&self) -> Result<api::DevicesList, ServiceError> {
        self.feature_ref::<DevicesFeature>().list(self)
    }

    /// `time.sync`: sends TIME_SET now.
    pub async fn time_sync(&self) -> Result<api::TimeSyncResult, ServiceError> {
        self.feature_ref::<TimeFeature>().sync(self).await
    }

    /// `settings.get`.
    pub async fn settings_get(&self, key: &str) -> Result<api::SettingValue, ServiceError> {
        self.feature_ref::<SettingsFeature>().get(self, key).await
    }

    /// `settings.set`.
    pub async fn settings_set(
        &self,
        key: &str,
        value: &serde_json::Value,
    ) -> Result<(), ServiceError> {
        self.feature_ref::<SettingsFeature>()
            .set(self, key, value)
            .await
    }

    /// `files.push`, waiting for the queued upload to finish: the `done` transfer or the error
    /// it failed with.
    pub async fn files_push(
        &self,
        local: &str,
        remote: &str,
    ) -> Result<api::files::Transfer, ServiceError> {
        self.feature_ref::<FilesFeature>()
            .push_wait(self, local, remote)
            .await
    }

    /// `plugins.list`.
    pub async fn plugins_list(&self) -> Result<api::PluginsList, ServiceError> {
        self.feature_ref::<PluginsFeature>().list(self).await
    }

    /// `plugins.install`.
    pub async fn plugins_install(
        &self,
        path: &str,
        enable: bool,
    ) -> Result<api::PluginsInstallResult, ServiceError> {
        self.feature_ref::<PluginsFeature>()
            .install(self, path, enable)
            .await
    }

    /// `plugins.enable`.
    pub async fn plugins_enable(&self, id: &str) -> Result<(), ServiceError> {
        self.feature_ref::<PluginsFeature>().enable(self, id).await
    }

    /// `plugins.disable`.
    pub async fn plugins_disable(&self, id: &str) -> Result<(), ServiceError> {
        self.feature_ref::<PluginsFeature>().disable(self, id).await
    }

    /// `plugins.uninstall`.
    pub async fn plugins_uninstall(&self, id: &str) -> Result<(), ServiceError> {
        self.feature_ref::<PluginsFeature>()
            .uninstall(self, id)
            .await
    }
}

/// What [`ServiceHandle::watch_link_status`] returns: wakes on every change of the link state or the
/// page.
#[derive(Debug)]
pub struct LinkStatusWatch {
    state: watch::Receiver<LinkState>,
    page: watch::Receiver<u64>,
}

impl LinkStatusWatch {
    /// Marks what was seen as seen (call before reading `link_status`).
    pub fn mark_seen(&mut self) {
        self.state.borrow_and_update();
        self.page.borrow_and_update();
    }

    /// Waits for the next change; false once the service is gone.
    pub async fn changed(&mut self) -> bool {
        tokio::select! {
            r = self.state.changed() => r.is_ok(),
            r = self.page.changed() => r.is_ok(),
        }
    }
}

struct Controller {
    h: ServiceHandle,
    state_rx: watch::Receiver<LinkState>,
    events: broadcast::Receiver<Frame>,
    incoming: mpsc::Receiver<IncomingRequest>,
    shutdown: CancellationToken,
    generation: u64,
    linked: bool,
}

impl Controller {
    async fn run(mut self) {
        // Process the initial state too.
        self.on_state();
        loop {
            tokio::select! {
                _ = self.shutdown.cancelled() => break,
                r = self.state_rx.changed() => {
                    if r.is_err() {
                        break;
                    }
                    self.on_state();
                }
                r = self.incoming.recv() => match r {
                    Some(req) => self.on_request(req).await,
                    None => break,
                },
                e = self.events.recv() => match e {
                    Ok(f) => {
                        for feat in self.h.features() {
                            feat.on_event(&self.h, &f);
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!(n, "device events dropped (lagging)");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                },
            }
        }
    }

    fn on_state(&mut self) {
        let st = self.state_rx.borrow_and_update().clone();
        match &st {
            LinkState::Linked(li) if li.generation != self.generation => {
                self.generation = li.generation;
                self.h
                    .shared
                    .generation
                    .store(li.generation, Ordering::Relaxed);
                self.linked = true;
                for f in self.h.features() {
                    f.on_linked(&self.h, li);
                }
            }
            LinkState::Linked(_) => {}
            _ => {
                if self.linked {
                    self.linked = false;
                    for f in self.h.features() {
                        f.on_unlinked(&self.h);
                    }
                }
            }
        }
    }

    async fn on_request(&mut self, req: IncomingRequest) {
        let (c, m) = (req.chan, req.method);
        if let Some(f) = self.h.features().iter().find(|f| f.serves(c, m)).cloned() {
            return f.on_request(&self.h, req).await;
        }
        if (c, m) == (chan::CONTROL, control::method::PING) {
            let p = req.payload.clone();
            return req.respond_raw(p).await;
        }
        // Channels the host serves: control, plus those a feature owns (system: stats). Everything
        // else — files/plugins are host→device, reserved channels, dynamic channels (none is open:
        // the host does not implement plugin channels yet), log is EVT-only — is unknown.
        let owned = c == chan::CONTROL
            || self
                .h
                .features()
                .iter()
                .any(|f| f.device_channels().contains(&c));
        if owned {
            req.error(ErrorCode::UnknownMethod, "unknown method").await
        } else {
            req.error(ErrorCode::UnknownMethod, "unknown channel").await
        }
    }
}
