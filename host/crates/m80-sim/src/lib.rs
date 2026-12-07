//! A simulated MASS80 screen module: the device side of the M80 Link protocol.
//!
//! It exists so the service (and later the UI) can be developed and regression-tested without the
//! hardware or the emulator. It implements every v1 method the device answers:
//!
//! * control — HELLO, PING, TIME_SET, INFO, REBOOT, SET/GET (`brightness`, `sleep_timeout_s`,
//!   `theme`, `wallpaper`; GET also `link.host_id` / `link.host_name`), OPEN/CLOSE of dynamic
//!   plugin channels (the device allocates odd ids 17..=253);
//! * system — STATS sink (recorded with timestamps) and SUBSCRIBE (device→host, optionally sent
//!   automatically after each HELLO);
//! * files — backed by a host directory, uploads staged and verified with SHA-256 before an atomic
//!   rename;
//! * plugins — LIST/ENABLE/DISABLE/UNINSTALL/RESCAN over `<root>/plugins/`;
//! * log — the simulator can emit log EVTs.
//!
//! Fault injection ([`Faults`]): drop / corrupt / duplicate / delay outgoing frames, drop incoming
//! frames, hang (mute), corrupt stored upload data, restart with or without dropping the
//! transport.
//!
//! v1 clarifications: every boot gets a new `boot_id` (HELLO response + INFO); HELLO clears the
//! duplicate-reply cache; a REBOOT while one is pending is acknowledged without scheduling another;
//! `max_frame` is negotiated as `max(256, min(host, device))`; requests on channels nobody serves
//! get ERR 1 `"unknown channel"`; files rules as documented in [`sd`].
//!
//! Observability for tests: [`Sim::with`] gives read access to [`SimState`]; [`Sim::wait_until`]
//! waits for a predicate over it.
//!
//! Layout: one module per channel under [`chan`] (registry in `chan/mod.rs`); a channel added by a
//! feature keeps its state in [`SimState::ext`].

pub mod chan;
pub mod fault;
pub mod plugins;
pub mod sd;

use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use m80_link::{BoxTransport, FnConnector, IncomingRequest, Session, SessionConfig, SessionHandle};
use m80_proto::chan::control::{Hello, RebootMode, TimeSet};
use m80_proto::chan::log::LogLine;
use m80_proto::chan::system::{Stats, Subscribe};
use m80_proto::msg::{ErrorCode, Message};
use m80_proto::{Frame, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::Instant;

use fault::SimFaults;
pub use fault::{Faults, Rng};
use plugins::Registry;
use sd::{DevErr, Reply, SdCard};

/// Simulator configuration.
#[derive(Debug, Clone)]
pub struct SimConfig {
    /// Firmware name reported in HELLO.
    pub fw: String,
    /// Firmware version reported in HELLO.
    pub fw_ver: String,
    /// Device id (6..=16 bytes).
    pub device_id: Vec<u8>,
    /// Largest frame the device accepts.
    pub max_frame: u32,
    /// Advertised capabilities (default: every registered channel's, [`chan::default_caps`]).
    pub caps: Vec<String>,
    /// Directory backing the SD card.
    pub root: PathBuf,
    /// Nominal SD capacity.
    pub sd_total: u64,
    /// SUBSCRIBE sent to the host after every HELLO (None: rely on the 1 s default).
    pub subscribe: Option<Subscribe>,
    /// After a reboot, incoming frames are ignored for this long.
    pub boot_time: Duration,
    /// REBOOT closes the transport (USB re-enumeration) instead of rebooting in place.
    pub reboot_drops_connection: bool,
    /// Seed for fault injection.
    pub seed: u64,
    /// Session settings (timeouts for the device's own requests).
    pub session: SessionConfig,
    /// INFO `panel` (hw-align's M-Panel trigger). Default: m80fw before its boot is confirmed, with
    /// the "dark" M-Panel attached (early sample 0xDF, nothing stored yet, not armed).
    pub info_panel: Option<m80_proto::chan::control::PanelInfo>,
    /// INFO `pogo` (m80fw's raw contacts byte). Default 0xDF.
    pub info_pogo: Option<u64>,
    /// Further INFO keys, sent as given after the others (a newer firmware's additions, e.g. a
    /// build id; tests). Default none.
    pub info_extra: Vec<(String, m80_proto::Value)>,
}

impl SimConfig {
    /// Defaults with the SD card backed by `root`.
    pub fn new(root: impl Into<PathBuf>) -> SimConfig {
        SimConfig {
            fw: "m80sim".into(),
            fw_ver: env!("CARGO_PKG_VERSION").into(),
            device_id: vec![0x5E, 0x11, 0x80, 0x00, 0x00, 0x01],
            max_frame: m80_proto::MAX_FRAME as u32,
            caps: chan::default_caps(),
            root: root.into(),
            sd_total: 8 << 30,
            subscribe: None,
            boot_time: Duration::from_millis(300),
            reboot_drops_connection: true,
            seed: 0x5EED,
            session: SessionConfig {
                label: "sim",
                ..SessionConfig::default()
            },
            info_panel: Some(m80_proto::chan::control::PanelInfo {
                early: Some(0xDF),
                late: None,
                seen: None,
                armed: false,
            }),
            info_pogo: Some(0xDF),
            info_extra: Vec::new(),
        }
    }
}

/// A STATS event as received.
#[derive(Debug, Clone, PartialEq)]
pub struct StatsRecord {
    /// Arrival time (Tokio clock, so paused-time tests can measure cadence).
    pub at: Instant,
    /// Frame `seq`.
    pub seq: u16,
    /// Decoded payload.
    pub stats: Stats,
}

/// A TIME_SET as received.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeRecord {
    /// Arrival time (Tokio clock).
    pub at: Instant,
    /// Boot count when received.
    pub boot: u32,
    /// Decoded payload.
    pub msg: TimeSet,
}

/// Observable simulator state.
#[derive(Debug)]
pub struct SimState {
    /// Number of boots (1 after creation).
    pub boot_count: u32,
    /// Boot id of the current boot (HELLO response, INFO); changes on every boot.
    pub boot_id: u64,
    /// A REBOOT was acknowledged and has not happened yet.
    pub reboot_pending: bool,
    /// Start of the current boot (Tokio clock).
    pub boot_at: Instant,
    /// Transports attached so far.
    pub connections: u32,
    /// HELLO requests received.
    pub hellos: Vec<Hello>,
    /// TIME_SET requests received.
    pub time_sets: Vec<TimeRecord>,
    /// STATS events received (last 10 000).
    pub stats: Vec<StatsRecord>,
    /// Total STATS events received.
    pub stats_total: u64,
    /// STATS events whose payload failed to decode.
    pub bad_stats: u64,
    /// RSP / ERR frames the host sent in answer to the device's own requests (SUBSCRIBE after a
    /// HELLO, [`Sim::subscribe`], [`Sim::request_raw`]): host frames like any other, so they count
    /// as contact (power: docs/contracts/power/README.md "Overrides and lost contact" D2).
    pub answers: u64,
    /// Device settings (persist across reboots).
    pub settings: BTreeMap<String, Value>,
    /// Request counts by `(chan, method)`.
    pub requests: BTreeMap<(u8, u16), u64>,
    /// Open dynamic channels → plugin id.
    pub channels: BTreeMap<u8, String>,
    /// REBOOT requests received.
    pub reboots_requested: Vec<RebootMode>,
    /// Frame limit negotiated in the last HELLO.
    pub negotiated_max_frame: usize,
    /// SD card.
    pub sd: SdCard,
    /// Plugin registry.
    pub plugins: Registry,
    /// State of channels added by features ([`SimState::ext`]).
    pub extensions: Extensions,
}

/// Per-feature simulator state, keyed by type (see [`SimState::ext`]).
#[derive(Default)]
pub struct Extensions(BTreeMap<TypeId, Box<dyn Any + Send>>);

impl std::fmt::Debug for Extensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Extensions({} entries)", self.0.len())
    }
}

impl SimState {
    /// Requests seen for `(chan, method)`.
    pub fn count(&self, chan: u8, method: u16) -> u64 {
        self.requests.get(&(chan, method)).copied().unwrap_or(0)
    }

    /// Milliseconds since the current boot.
    pub fn uptime_ms(&self) -> u64 {
        self.boot_at.elapsed().as_millis() as u64
    }

    /// State owned by a feature's channel module, created with `Default` on first use.
    pub fn ext<T: Any + Send + Default>(&mut self) -> &mut T {
        self.extensions
            .0
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            .expect("extension type")
    }

    /// Read access to a feature's state (`None` until first created).
    pub fn ext_ref<T: Any + Send>(&self) -> Option<&T> {
        self.extensions
            .0
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    fn reset_volatile(&mut self, seed: u64) {
        self.boot_count += 1;
        self.boot_id = boot_id_for(seed, self.boot_count);
        self.reboot_pending = false;
        self.boot_at = Instant::now();
        chan::on_boot(self);
    }
}

pub(crate) const MAX_STATS_RECORDS: usize = 10_000;

/// Deterministic, non-zero 32-bit boot id for boot number `boot` (splitmix64 of seed and count), so
/// simulator runs are reproducible while every boot differs.
pub fn boot_id_for(seed: u64, boot: u32) -> u64 {
    let mut z = seed ^ (u64::from(boot)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z & 0xFFFF_FFFF).max(1)
}

struct Inner {
    cfg: SimConfig,
    state: Mutex<SimState>,
    version: watch::Sender<u64>,
    faults: SimFaults,
    current: Mutex<Option<SessionHandle>>,
    online: AtomicBool,
}

/// Handle to a running simulator (cheap to clone).
#[derive(Clone)]
pub struct Sim {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Sim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sim")
            .field("root", &self.inner.cfg.root)
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sim {
    /// Creates a simulator (must be called inside a Tokio runtime for the clock).
    pub fn new(cfg: SimConfig) -> io::Result<Sim> {
        let sd = SdCard::new(cfg.root.clone(), cfg.sd_total)?;
        let plugins = Registry::new(&cfg.root);
        let mut state = SimState {
            boot_count: 1,
            boot_id: boot_id_for(cfg.seed, 1),
            reboot_pending: false,
            boot_at: Instant::now(),
            connections: 0,
            hellos: vec![],
            time_sets: vec![],
            stats: vec![],
            stats_total: 0,
            bad_stats: 0,
            answers: 0,
            settings: BTreeMap::new(),
            requests: BTreeMap::new(),
            channels: BTreeMap::new(),
            reboots_requested: vec![],
            negotiated_max_frame: m80_proto::MAX_FRAME,
            sd,
            plugins,
            extensions: Extensions::default(),
        };
        chan::init(&mut state);
        let (version, _) = watch::channel(0);
        let faults = SimFaults::new(cfg.seed);
        Ok(Sim {
            inner: Arc::new(Inner {
                cfg,
                state: Mutex::new(state),
                version,
                faults,
                current: Mutex::new(None),
                online: AtomicBool::new(true),
            }),
        })
    }

    /// Configuration.
    pub fn config(&self) -> &SimConfig {
        &self.inner.cfg
    }

    /// SD root directory.
    pub fn root(&self) -> &Path {
        &self.inner.cfg.root
    }

    /// Reads the state.
    pub fn with<R>(&self, f: impl FnOnce(&SimState) -> R) -> R {
        f(&lock(&self.inner.state))
    }

    /// Mutates the state (and wakes `wait_until` callers).
    pub fn update<R>(&self, f: impl FnOnce(&mut SimState) -> R) -> R {
        let r = f(&mut lock(&self.inner.state));
        self.inner.version.send_modify(|v| *v += 1);
        r
    }

    /// Waits until `pred` holds.
    pub async fn wait_until(&self, pred: impl Fn(&SimState) -> bool) {
        let mut rx = self.inner.version.subscribe();
        loop {
            if self.with(&pred) {
                return;
            }
            if rx.changed().await.is_err() {
                return;
            }
        }
    }

    /// Current fault settings.
    pub fn faults(&self) -> Faults {
        self.inner.faults.lock().faults.clone()
    }

    /// Replaces the fault settings.
    pub fn set_faults(&self, f: Faults) {
        self.inner.faults.lock().faults = f;
    }

    /// True if a transport is attached and alive.
    pub fn is_connected(&self) -> bool {
        lock(&self.inner.current)
            .as_ref()
            .is_some_and(|s| !s.is_closed())
    }

    /// Serves one transport. Like a serial port, only one host can be attached: the previous
    /// transport (if any) is closed.
    pub fn attach<T>(&self, transport: T)
    where
        T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let mut cfg = self.inner.cfg.session.clone();
        cfg.max_frame_rx = self.inner.cfg.max_frame as usize;
        cfg.fault = Some(Arc::new(self.inner.faults.clone()));
        let (in_tx, in_rx) = mpsc::channel(16);
        let (ev_tx, ev_rx) = broadcast::channel(256);
        let session = Session::spawn(transport, cfg, in_tx, ev_tx);
        if let Some(old) = lock(&self.inner.current).replace(session.clone()) {
            old.close();
        }
        self.update(|s| {
            s.connections += 1;
            s.negotiated_max_frame = m80_proto::MAX_FRAME;
        });
        tokio::spawn(serve(self.clone(), session, in_rx, ev_rx));
    }

    /// In-process connector: every connect creates a duplex pipe and attaches its device end.
    /// Fails with `ConnectionRefused` while the simulator is offline (see [`Sim::restart_for`]).
    pub fn connector(&self) -> Arc<FnConnector> {
        let sim = self.clone();
        Arc::new(FnConnector::new("sim://in-process", move || {
            let sim = sim.clone();
            Box::pin(async move {
                if !sim.inner.online.load(Ordering::SeqCst) {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionRefused,
                        "simulated device is offline",
                    ));
                }
                let (host, dev) = tokio::io::duplex(256 * 1024);
                sim.attach(dev);
                Ok(Box::new(host) as BoxTransport)
            })
        }))
    }

    /// Accepts TCP connections forever (newest connection wins).
    pub async fn serve_tcp(&self, listener: tokio::net::TcpListener) -> io::Result<()> {
        loop {
            let (stream, peer) = listener.accept().await?;
            if !self.inner.online.load(Ordering::SeqCst) {
                drop(stream);
                continue;
            }
            stream.set_nodelay(true)?;
            tracing::info!(%peer, "sim: host connected");
            self.attach(stream);
        }
    }

    /// Simulates a power cycle with USB re-enumeration: the transport drops and volatile state
    /// (uptime, transfers, open channels) resets. Settings and plugin enable flags persist.
    pub fn restart(&self) {
        self.drop_connection();
        let seed = self.inner.cfg.seed;
        self.update(|s| s.reset_volatile(seed));
    }

    /// Like [`restart`](Self::restart), but the device stays unreachable for `downtime`.
    pub fn restart_for(&self, downtime: Duration) {
        self.inner.online.store(false, Ordering::SeqCst);
        self.restart();
        let sim = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(downtime).await;
            sim.inner.online.store(true, Ordering::SeqCst);
        });
    }

    /// Simulates a reboot that keeps the transport open (the emulator's TCP bridge): volatile
    /// state resets and incoming frames are ignored for `boot_time`.
    pub fn reboot_in_place(&self) {
        self.inner.faults.lock().booting_until = Some(Instant::now() + self.inner.cfg.boot_time);
        if let Some(s) = lock(&self.inner.current).as_ref() {
            s.clear_dedupe();
        }
        let seed = self.inner.cfg.seed;
        self.update(|s| s.reset_volatile(seed));
    }

    /// Closes the current transport without resetting state (cable pulled and re-plugged).
    pub fn drop_connection(&self) {
        if let Some(s) = lock(&self.inner.current).take() {
            s.close();
        }
    }

    /// Takes the device offline (connector refuses) or back online.
    pub fn set_online(&self, online: bool) {
        self.inner.online.store(online, Ordering::SeqCst);
        if !online {
            self.drop_connection();
        }
    }

    fn session(&self) -> Option<SessionHandle> {
        lock(&self.inner.current).clone()
    }

    /// Sends system.SUBSCRIBE to the host.
    pub async fn subscribe(
        &self,
        interval_ms: u32,
        keys: Option<Vec<String>>,
    ) -> Result<(), m80_link::LinkError> {
        let s = self.session().ok_or(m80_link::LinkError::NotLinked)?;
        let r = s.call(&Subscribe { interval_ms, keys }).await.map(|_| ());
        self.note_answer(&r);
        r
    }

    /// The host answered one of the device's own requests (RSP, or ERR as
    /// [`m80_link::LinkError::Remote`]): count it ([`SimState::answers`]). Timeouts and a closed
    /// link are not answers.
    pub(crate) fn note_answer<T>(&self, r: &Result<T, m80_link::LinkError>) {
        if matches!(r, Ok(_) | Err(m80_link::LinkError::Remote { .. })) {
            self.update(|s| s.answers += 1);
        }
    }

    /// Sends a log line EVT to the host.
    pub async fn log(&self, lvl: u32, tag: &str, msg: &str) -> Result<(), m80_link::LinkError> {
        let s = self.session().ok_or(m80_link::LinkError::NotLinked)?;
        let line = LogLine {
            lvl,
            tag: tag.into(),
            msg: msg.into(),
        };
        s.notify(
            m80_proto::chan::LOG,
            m80_proto::chan::log::method::LINE,
            line.encode(),
        )
        .await
    }

    /// Sends a raw REQ to the host (for testing the host's handling of device requests).
    pub async fn request_raw(
        &self,
        chan: u8,
        method: u16,
        payload: Vec<u8>,
    ) -> Result<Frame, m80_link::LinkError> {
        let s = self.session().ok_or(m80_link::LinkError::NotLinked)?;
        let r = s.request_raw(chan, method, payload).await;
        self.note_answer(&r);
        r
    }
}

async fn serve(
    sim: Sim,
    session: SessionHandle,
    mut incoming: mpsc::Receiver<IncomingRequest>,
    mut events: broadcast::Receiver<Frame>,
) {
    loop {
        tokio::select! {
            _ = session.closed() => break,
            r = incoming.recv() => match r {
                Some(req) => handle(&sim, &session, req).await,
                None => break,
            },
            e = events.recv() => match e {
                Ok(f) => chan::event(&sim, &f),
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!(n, "sim: event backlog dropped");
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
    }
}

async fn handle(sim: &Sim, session: &SessionHandle, req: IncomingRequest) {
    let (c, m) = (req.chan, req.method);
    sim.update(|s| *s.requests.entry((c, m)).or_default() += 1);
    let mut ctx = chan::Ctx::new(sim, session);
    let reply: Reply = match chan::request(&mut ctx, &req) {
        Some(r) => r,
        // An open plugin channel: the payload protocol belongs to the plugin (not simulated).
        None if sim.with(|s| s.channels.contains_key(&c)) => {
            Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"))
        }
        None => Err(DevErr::new(ErrorCode::UnknownMethod, "unknown channel")),
    };
    let after = ctx.take_after();
    let slow = sim
        .faults()
        .slow_requests
        .iter()
        .find(|(sc, sm, _)| (*sc, *sm) == (c, m))
        .map(|(_, _, d)| *d);
    let answer = async move {
        match reply {
            Ok(p) => req.respond_raw(p).await,
            Err(e) => req.error_raw(e.encode()).await,
        }
    };
    match slow {
        // answered later; the link keeps serving (the session ignores retries meanwhile)
        Some(d) => {
            tokio::spawn(async move {
                tokio::time::sleep(d).await;
                answer.await;
            });
        }
        None => answer.await,
    }
    for f in after {
        tokio::spawn(f);
    }
}
