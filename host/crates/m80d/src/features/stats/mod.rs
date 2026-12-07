//! System stats pushed to the device (channel 1 STATS, `docs/protocol/chan-1-system.md`) at the
//! cadence the device requests with SUBSCRIBE (default `[stats] default_interval_ms`), only while
//! linked; IPC topic `stats` and the `stats_stream` / `last_stats` parts of `status`
//! (`host/docs/ipc/stats.md`). Sources (sysinfo, synthetic, GPU) are in [`source`].
//!
//! Which stats the keyboard shows, their order and cadence (`docs/contracts/gaps1/README.md` "Rows
//! 10 and 11"): `stats.layout.get` / `.set`, persisted in `[stats_layout]`, delivered as the profile
//! section `stats` ([`layout`]). The device applies it and asks for its cadence with SUBSCRIBE, which
//! stays what the service pushes at. With `[stats] enabled = false` the service reports the problem
//! `stats.disabled` for the whole run (`docs/contracts/lifecycle/README.md` "Problem ids").

pub mod layout;
pub mod source;

use std::future::pending;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ipc::api::service::Severity;
use m80_ipc::api::stats::method;
use m80_ipc::api::{self, notify};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::{IncomingRequest, LinkError, LinkInfo};
use m80_proto::chan::system::{self, Subscribe};
use m80_proto::chan::SYSTEM;
use m80_proto::msg::{Ack, Message};
use serde_json::Value;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Interval, MissedTickBehavior};

use crate::config::Config;
use crate::convert;
use crate::feature::{
    forward, method_not_found, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, NotifySink,
    RpcResult,
};
use crate::features::lifecycle::{problems, NewProblem};
use crate::features::profile;
use crate::service::ServiceHandle;
use layout::{Layouts, SetError, StatsSectionProvider};
use source::{KeyFilter, StatsSource};

/// `[stats]` is a core-typed section of [`Config`] (kept for API stability); the feature's own
/// section is `[stats_layout]`, the layout ([`layout`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: layout::SECTION,
    validate: layout::validate_section,
});

/// The problem this feature reports.
pub const DISABLED: &str = "stats.disabled";

/// Owner-facing texts (English; the design's "Problem wording").
pub mod texts {
    /// `stats.disabled`'s title.
    pub const DISABLED_TITLE: &str = "Stats are turned off";
}

/// `stats.disabled` for the config file at `config_path` (info, no action).
pub fn disabled_problem(config_path: &str) -> NewProblem {
    NewProblem {
        id: DISABLED,
        severity: Severity::Info,
        title: texts::DISABLED_TITLE.into(),
        detail: format!(
            "[stats] enabled = false in {config_path}, so the keyboard shows no live stats."
        ),
        action: None,
    }
}

/// Builds the feature (takes [`FeatureInit::stats`]; falls back to synthetic values).
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let src = init
        .stats
        .take()
        .unwrap_or_else(|| Box::new(source::SyntheticSource::default()));
    Arc::new(StatsFeature::new(init.config, src))
}

enum Cmd {
    Linked { generation: u64, caps_stats: bool },
    Unlinked,
    Subscribe(IncomingRequest),
}

/// What the feature's task takes over when it starts.
type RunParts = (mpsc::UnboundedReceiver<Cmd>, Box<dyn StatsSource>);

/// The stats feature.
pub struct StatsFeature {
    cmd_tx: mpsc::UnboundedSender<Cmd>,
    run: Mutex<Option<RunParts>>,
    stream: watch::Sender<api::StatsStream>,
    last: Mutex<Option<api::StatsSnapshot>>,
    tx: broadcast::Sender<api::StatsSnapshot>,
    /// Which stats the keyboard shows (`stats.layout.*`, the `stats` section).
    layouts: Arc<Layouts>,
}

impl std::fmt::Debug for StatsFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatsFeature")
            .field("stream", &*self.stream.borrow())
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl StatsFeature {
    fn new(cfg: &Config, src: Box<dyn StatsSource>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (stream, _) = watch::channel(api::StatsStream {
            active: false,
            interval_ms: cfg.stats.default_interval_ms,
            keys: None,
        });
        StatsFeature {
            cmd_tx,
            run: Mutex::new(Some((cmd_rx, src))),
            stream,
            last: Mutex::new(None),
            tx: broadcast::channel(16).0,
            layouts: Arc::new(Layouts::from_config(cfg)),
        }
    }

    /// The layout in force (`stats.layout.get`).
    pub fn layout(&self) -> api::stats::StatsLayout {
        self.layouts.get()
    }

    /// `stats.layout.set`: the layout after the change; `-32602` (`data.key`) for a bad value,
    /// `-32004` when the configuration could not be written (nothing changed).
    pub fn set_layout(&self, params: Option<&Value>) -> Result<api::stats::StatsLayout, ErrorObject> {
        let new = layout::apply_params(&self.layouts.get(), params)?;
        self.layouts.set(new).map_err(|SetError::Save(e)| {
            ErrorObject::new(
                code::IO_ERROR,
                format!("the configuration could not be written: {e}"),
            )
        })
    }

    /// The `stats` section provider ([`layout::StatsSectionProvider`]; unit tests).
    pub fn section_provider(&self) -> Arc<dyn profile::SectionProvider> {
        Arc::new(StatsSectionProvider(self.layouts.clone()))
    }

    /// Current STATS stream settings.
    pub fn stream(&self) -> api::StatsStream {
        self.stream.borrow().clone()
    }

    /// Observes STATS stream settings.
    pub fn watch_stream(&self) -> watch::Receiver<api::StatsStream> {
        self.stream.subscribe()
    }

    /// Last sample pushed to the device.
    pub fn last(&self) -> Option<api::StatsSnapshot> {
        lock(&self.last).clone()
    }

    /// Samples pushed to the device.
    pub fn subscribe_samples(&self) -> broadcast::Receiver<api::StatsSnapshot> {
        self.tx.subscribe()
    }
}

impl Feature for StatsFeature {
    fn name(&self) -> &'static str {
        "stats"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let config_path = h.status().service.config_path;
        self.layouts.set_config_path(config_path.clone().into());
        match profile::sections(&h) {
            Some(s) => {
                self.layouts.set_sections(s.clone());
                if let Err(e) = s.register(self.section_provider()) {
                    tracing::warn!(error = %e, "stats: section provider not registered");
                }
            }
            None => tracing::info!("stats: no profile feature; the layout reaches no device"),
        }
        match problems(&h).register("stats", &[DISABLED]) {
            Ok(sink) => {
                // set at start, never cleared in this run
                if !h.config().stats.enabled {
                    sink.set(disabled_problem(&config_path));
                }
            }
            Err(e) => tracing::warn!(error = %e, "stats: turned-off stats are not reported as a problem"),
        }
        let (rx, source) = lock(&self.run).take()?;
        let sub = StreamCfg::default_for(h.config());
        let run = Run {
            f: self.clone(),
            h,
            rx,
            source,
            linked: false,
            caps_stats: false,
            sub,
            ticker: None,
        };
        Some(tokio::spawn(run.run()))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        let _ = self.cmd_tx.send(Cmd::Linked {
            generation: info.generation,
            caps_stats: info.device.has_cap("stats"),
        });
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        let _ = self.cmd_tx.send(Cmd::Unlinked);
    }

    fn device_channels(&self) -> &'static [u8] {
        &[SYSTEM]
    }

    fn serves(&self, chan: u8, method: u16) -> bool {
        (chan, method) == (SYSTEM, system::method::SUBSCRIBE)
    }

    fn on_request<'a>(&'a self, _h: &'a ServiceHandle, req: IncomingRequest) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Err(mpsc::error::SendError(Cmd::Subscribe(req))) =
                self.cmd_tx.send(Cmd::Subscribe(req))
            {
                req.error(m80_proto::msg::ErrorCode::Busy, "service stopping")
                    .await;
            }
        })
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::STATS_LAYOUT_GET, method::STATS_LAYOUT_SET]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::STATS_LAYOUT_GET => to_json(self.layout()),
                method::STATS_LAYOUT_SET => to_json(self.set_layout(params.as_ref())?),
                _ => Err(method_not_found(m)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::stats::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        Some(forward(self.tx.subscribe(), notify::STATS, out))
    }
}

/// Current STATS stream request.
#[derive(Debug, Clone)]
struct StreamCfg {
    interval_ms: u32,
    keys: KeyFilter,
    /// The device sent SUBSCRIBE (overrides the "stats" capability check).
    explicit: bool,
    /// Link generation the SUBSCRIBE belongs to (0 = default settings).
    generation: u64,
}

impl StreamCfg {
    fn default_for(cfg: &Config) -> Self {
        StreamCfg {
            interval_ms: cfg.stats.default_interval_ms,
            keys: KeyFilter::all(),
            explicit: false,
            generation: 0,
        }
    }
}

/// The feature's task: link lifecycle and SUBSCRIBE commands from the controller, and the push
/// ticker, handled in order.
struct Run {
    f: Arc<StatsFeature>,
    h: ServiceHandle,
    rx: mpsc::UnboundedReceiver<Cmd>,
    source: Box<dyn StatsSource>,
    linked: bool,
    caps_stats: bool,
    sub: StreamCfg,
    ticker: Option<Interval>,
}

async fn tick(t: &mut Option<Interval>) {
    match t {
        Some(t) => {
            t.tick().await;
        }
        None => pending().await,
    }
}

impl Run {
    fn cfg(&self) -> &Config {
        self.h.config()
    }

    async fn run(mut self) {
        let shutdown = self.h.shutdown_token();
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                c = self.rx.recv() => match c {
                    Some(Cmd::Linked { generation, caps_stats }) => {
                        self.linked = true;
                        self.caps_stats = caps_stats;
                        // A SUBSCRIBE can race ahead of this notification (the device sends it
                        // right after answering HELLO); keep it if it belongs to this session.
                        if self.sub.generation != generation {
                            self.sub = StreamCfg::default_for(self.cfg());
                        }
                        self.restart_stream();
                    }
                    Some(Cmd::Unlinked) => {
                        if self.linked {
                            self.linked = false;
                            self.ticker = None;
                            self.publish_stream();
                        }
                    }
                    Some(Cmd::Subscribe(req)) => self.on_subscribe(req).await,
                    None => break,
                },
                _ = tick(&mut self.ticker) => self.push_stats().await,
            }
        }
        self.f.stream.send_modify(|s| s.active = false);
    }

    fn stream_active(&self) -> bool {
        self.linked
            && self.cfg().stats.enabled
            && self.sub.interval_ms > 0
            && (self.caps_stats || self.sub.explicit)
    }

    fn publish_stream(&self) {
        let active = self.stream_active();
        let s = api::StatsStream {
            active,
            interval_ms: self.sub.interval_ms,
            keys: self.sub.keys.keys().map(<[String]>::to_vec),
        };
        self.f.stream.send_replace(s);
    }

    fn restart_stream(&mut self) {
        if self.stream_active() {
            self.source.reset();
            let ms = self.sub.interval_ms.max(self.cfg().stats.min_interval_ms);
            let period = Duration::from_millis(ms as u64);
            let mut iv = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            iv.set_missed_tick_behavior(MissedTickBehavior::Delay);
            self.ticker = Some(iv);
        } else {
            self.ticker = None;
        }
        self.publish_stream();
    }

    async fn on_subscribe(&mut self, req: IncomingRequest) {
        match req.decode::<Subscribe>() {
            Ok(s) => {
                let min = self.cfg().stats.min_interval_ms;
                let interval = if s.interval_ms == 0 {
                    0
                } else {
                    s.interval_ms.max(min)
                };
                tracing::info!(interval_ms = interval, keys = ?s.keys, "device subscribed to stats");
                self.sub = StreamCfg {
                    interval_ms: interval,
                    keys: KeyFilter::from_option(s.keys),
                    explicit: true,
                    generation: req.generation,
                };
                req.respond(&Ack {}).await;
                self.restart_stream();
            }
            Err(e) => req.bad_payload(&e).await,
        }
    }

    async fn push_stats(&mut self) {
        let Some(session) = self.h.link().session() else {
            return;
        };
        let mut s = self.source.sample(&self.sub.keys);
        let mut r = session
            .notify(SYSTEM, system::method::STATS, s.encode())
            .await;
        if let Err(LinkError::Frame(_)) = r {
            // Tiny negotiated frame: drop the per-core list and retry once.
            s.cpu_cores = None;
            r = session
                .notify(SYSTEM, system::method::STATS, s.encode())
                .await;
        }
        if let Err(e) = r {
            tracing::debug!(error = %e, "STATS not sent");
            return;
        }
        let snap = convert::stats_to_snapshot(&s);
        *lock(&self.f.last) = Some(snap.clone());
        let _ = self.f.tx.send(snap);
    }
}
