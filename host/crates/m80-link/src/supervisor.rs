//! The reconnecting link supervisor.
//!
//! [`Link::spawn`] starts a task that loops forever (until shutdown):
//!
//! 1. open a transport through the [`Connector`] (with exponential backoff on failure),
//! 2. start a [`Session`] and perform the HELLO handshake,
//! 3. fetch INFO once (best effort),
//! 4. publish [`LinkState::Linked`] with a new *generation* number,
//! 5. monitor: transport loss → back to 1; a keepalive INFO carrying a different `boot_id` than
//!    the handshake (the device restarted while the transport survived, as with the emulator's TCP
//!    bridge) or a host-initiated REBOOT → back to 2 on the same transport; an unanswered
//!    keepalive (after retries) → back to 1.
//!
//! Restart detection follows the v1 clarifications: only `boot_id` (HELLO response and INFO) is
//! used, never uptime. A device that sends no `boot_id` is only re-handshaken after transport loss
//! or a host-initiated REBOOT.
//!
//! Every successful handshake bumps the generation, so consumers (the service) can react to "a new
//! device session started" — e.g. send TIME_SET — by watching the state.
//!
//! While waiting, the supervisor also keeps *why* ([`WaitCause`], [`LinkHandle::wait_cause`]): no
//! device, a port another program holds or that may not be opened, an incompatible device, or
//! anything else. The service reports the first three as problems
//! (`docs/contracts/lifecycle/README.md` "The link reporter").
//!
//! **Holding the link** ([`LinkHandle::hold`], `docs/contracts/fw-update/README.md` "Seams" FU-S2): while
//! a [`LinkHold`] exists the supervisor opens no port at all (a connect in flight is abandoned, a transport
//! that opened as the hold arrived is closed unused, the backoff ends). A session that is up stays usable
//! until it ends (the device drops USB) or [`LinkHold::close_session`] ends it; then the state is
//! `Waiting` with [`WaitCause::Held`] and the error "held for a firmware update", and the supervisor waits
//! there until every hold is dropped, then connects at once. The firmware update holds the link from
//! before it reboots the keyboard until it has closed the keyboard's flashing port (README P1–P5).

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};

use m80_proto::chan::control::{HelloRsp, Info, InfoReq, Ping};
use m80_proto::msg::Request;
use m80_proto::Frame;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::handshake::{handshake, HelloConfig};
use crate::session::{IncomingRequest, Session, SessionConfig, SessionHandle};
use crate::transport::Connector;
use crate::LinkError;

/// Supervisor tuning.
#[derive(Debug, Clone)]
pub struct LinkConfig {
    /// What to announce in HELLO.
    pub hello: HelloConfig,
    /// Per-session settings (timeouts, retries, fault injection).
    pub session: SessionConfig,
    /// Limit for a single connection attempt.
    pub connect_timeout: Duration,
    /// First reconnect delay.
    pub backoff_initial: Duration,
    /// Reconnect delay cap (also used after an incompatible handshake).
    pub backoff_max: Duration,
    /// Liveness / restart probe period while linked; `None` disables it.
    pub keepalive: Option<Duration>,
    /// Queue depth for device-initiated requests.
    pub incoming_capacity: usize,
    /// Buffer for device events per subscriber.
    pub event_capacity: usize,
}

impl Default for LinkConfig {
    fn default() -> Self {
        LinkConfig {
            hello: HelloConfig::default(),
            session: SessionConfig {
                label: "host",
                ..SessionConfig::default()
            },
            connect_timeout: Duration::from_secs(5),
            backoff_initial: Duration::from_millis(250),
            backoff_max: Duration::from_secs(30),
            keepalive: Some(Duration::from_secs(10)),
            incoming_capacity: 32,
            event_capacity: 64,
        }
    }
}

/// Details of the current device session.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkInfo {
    /// Increments on every successful handshake (first link = 1).
    pub generation: u64,
    /// Endpoint description.
    pub endpoint: String,
    /// The device's HELLO response.
    pub device: HelloRsp,
    /// Negotiated maximum frame size.
    pub max_frame: usize,
    /// INFO fetched right after the handshake, if the device supports it.
    pub info: Option<Info>,
    /// The device's boot id for this session (HELLO response, else the first INFO).
    pub boot_id: Option<u64>,
    /// Wall-clock time the link came up.
    pub linked_at: SystemTime,
}

/// Link state as seen by consumers.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkState {
    /// Opening the transport.
    Connecting {
        /// Consecutive attempt number (1-based).
        attempt: u32,
    },
    /// Transport open, HELLO in flight.
    Handshaking,
    /// Device session established.
    Linked(Arc<LinkInfo>),
    /// Waiting before the next attempt.
    Waiting {
        /// Consecutive failed attempts so far.
        attempt: u32,
        /// Delay before the next attempt.
        retry_in: Duration,
        /// Why the previous attempt or session ended.
        error: String,
    },
    /// Supervisor stopped (shutdown).
    Stopped,
}

impl LinkState {
    /// Returns the link info when linked.
    pub fn linked(&self) -> Option<&Arc<LinkInfo>> {
        match self {
            LinkState::Linked(i) => Some(i),
            _ => None,
        }
    }

    /// Short lowercase name (`connecting`, `handshaking`, `linked`, `waiting`, `stopped`).
    pub fn name(&self) -> &'static str {
        match self {
            LinkState::Connecting { .. } => "connecting",
            LinkState::Handshaking => "handshaking",
            LinkState::Linked(_) => "linked",
            LinkState::Waiting { .. } => "waiting",
            LinkState::Stopped => "stopped",
        }
    }
}

/// Why the link waits, as far as the supervisor can tell (for the service's problems).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WaitCause {
    /// The connector found no matching device (`ErrorKind::NotFound` from the auto connector).
    NoDevice,
    /// Opening the port failed because another program holds it: Unix `ErrorKind::ResourceBusy` (EBUSY); Windows raw
    /// OS error 5 (ERROR_ACCESS_DENIED) or 32 (ERROR_SHARING_VIOLATION).
    PortBusy,
    /// Opening the port was refused: Unix `ErrorKind::PermissionDenied` (EACCES, EPERM).
    PortDenied,
    /// The handshake refused the device; `device_proto` from "device speaks protocol N (host supports M)".
    Incompatible {
        /// The protocol major the device announced (None: another reason, e.g. its frame limit).
        device_proto: Option<u32>,
        /// The handshake's message (`LinkError::Incompatible`).
        message: String,
    },
    /// Anything else (timeouts, a lost session, other I/O errors).
    Other,
    /// A [`LinkHold`] exists (`docs/contracts/fw-update/README.md` FU-S2): the supervisor opens no port until
    /// every hold is dropped. Not a problem: the service's link reporter treats it as "another cause".
    Held,
}

/// The `Waiting` error while the link is held ([`WaitCause::Held`]).
pub const HELD_ERROR: &str = "held for a firmware update";

impl WaitCause {
    /// The cause of a failed `Connector::connect`.
    fn of_connect_error(e: &io::Error) -> WaitCause {
        classify_connect_error(e, cfg!(windows))
    }

    /// The cause of a handshake that refused the device (`LinkError::Incompatible`'s message).
    fn incompatible(message: String) -> WaitCause {
        let device_proto = message
            .strip_prefix("device speaks protocol ")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse().ok());
        WaitCause::Incompatible {
            device_proto,
            message,
        }
    }
}

/// [`WaitCause`] of a connect error, by the rules of [`WaitCause`]'s variants. `windows` selects the Windows reading
/// of raw OS errors (a parameter, so both readings are unit-tested on every host).
///
/// The serial connector reports the `tokio_serial` error wrapped in `io::Error::other`, and serialport reports a port
/// another program holds (EBUSY from `open`, or a held `flock`) as its `NoDevice` kind: on Unix that is read as
/// [`WaitCause::PortBusy`] and its `Io` kinds as above. On Windows serialport folds ERROR_ACCESS_DENIED into `NoDevice`
/// together with "not found", so a wrapped `NoDevice` stays [`WaitCause::Other`] there.
fn classify_connect_error(e: &io::Error, windows: bool) -> WaitCause {
    if windows && matches!(e.raw_os_error(), Some(5 | 32)) {
        return WaitCause::PortBusy;
    }
    match classify_kind(e.kind()) {
        WaitCause::Other => {}
        cause => return cause,
    }
    #[cfg(feature = "serial")]
    if let Some(se) = e
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<tokio_serial::Error>())
    {
        return match se.kind() {
            tokio_serial::ErrorKind::Io(kind) => classify_kind(kind),
            tokio_serial::ErrorKind::NoDevice if !windows => WaitCause::PortBusy,
            _ => WaitCause::Other,
        };
    }
    WaitCause::Other
}

fn classify_kind(kind: io::ErrorKind) -> WaitCause {
    match kind {
        io::ErrorKind::NotFound => WaitCause::NoDevice,
        io::ErrorKind::ResourceBusy => WaitCause::PortBusy,
        io::ErrorKind::PermissionDenied => WaitCause::PortDenied,
        _ => WaitCause::Other,
    }
}

/// Owner of the supervisor task.
#[derive(Debug)]
pub struct Link {
    handle: LinkHandle,
    task: JoinHandle<()>,
}

/// Cloneable handle for issuing requests and observing state.
#[derive(Debug, Clone)]
pub struct LinkHandle {
    state: watch::Receiver<LinkState>,
    session: watch::Receiver<Option<SessionHandle>>,
    info: watch::Receiver<Option<Info>>,
    events: broadcast::Sender<Frame>,
    shutdown: CancellationToken,
    endpoint: String,
    restart_hint: Arc<watch::Sender<u64>>,
    wait_cause: watch::Receiver<Option<WaitCause>>,
    hold: Arc<HoldShared>,
}

/// What the holds ask of the supervisor (FU-S2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct HoldState {
    /// Holds that exist now.
    holds: usize,
    /// A holder asked to end the current session ([`LinkHold::close_session`]); reset when the last hold goes.
    close: bool,
}

/// Shared between the supervisor, its handles and the holds.
#[derive(Debug)]
struct HoldShared {
    state: watch::Sender<HoldState>,
    /// Transports the supervisor has open (0 or 1): a transport counts until its session's tasks dropped it.
    open: watch::Sender<usize>,
}

impl HoldShared {
    fn new() -> HoldShared {
        HoldShared {
            state: watch::channel(HoldState::default()).0,
            open: watch::channel(0).0,
        }
    }

    fn held(&self) -> bool {
        self.state.borrow().holds > 0
    }

    /// Waits until at least one hold exists.
    async fn until_held(&self) {
        let mut rx = self.state.subscribe();
        let _ = rx.wait_for(|s| s.holds > 0).await;
    }

    /// Waits until a holder asks to end the session.
    async fn until_close(&self) {
        let mut rx = self.state.subscribe();
        let _ = rx.wait_for(|s| s.holds > 0 && s.close).await;
    }

    /// Waits until no hold exists.
    async fn until_released(&self) {
        let mut rx = self.state.subscribe();
        let _ = rx.wait_for(|s| s.holds == 0).await;
    }
}

/// Keeps the supervisor from opening any port while it exists ([`LinkHandle::hold`]). Dropping it resumes the
/// supervisor's normal connect loop at once (when it was the last hold).
#[derive(Debug)]
pub struct LinkHold {
    shared: Arc<HoldShared>,
    why: &'static str,
}

impl LinkHold {
    /// Why it was taken.
    pub fn why(&self) -> &'static str {
        self.why
    }

    /// Ends the current session (if any) and returns once its port is closed (the transport dropped by the
    /// session's tasks). The supervisor then waits with [`WaitCause::Held`] until every hold is dropped.
    pub async fn close_session(&self) {
        self.shared.state.send_modify(|s| s.close = true);
        let mut rx = self.shared.open.subscribe();
        let _ = rx.wait_for(|n| *n == 0).await;
    }
}

impl Drop for LinkHold {
    fn drop(&mut self) {
        self.shared.state.send_modify(|s| {
            s.holds = s.holds.saturating_sub(1);
            if s.holds == 0 {
                s.close = false;
            }
        });
        tracing::info!(why = self.why, "link: hold dropped");
    }
}

/// A transport the supervisor opened, counted in [`HoldShared::open`] until it is dropped.
struct Counted {
    inner: crate::transport::BoxTransport,
    shared: Arc<HoldShared>,
}

impl Counted {
    fn new(inner: crate::transport::BoxTransport, shared: &Arc<HoldShared>) -> Counted {
        shared.open.send_modify(|n| *n += 1);
        Counted {
            inner,
            shared: shared.clone(),
        }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.shared.open.send_modify(|n| *n = n.saturating_sub(1));
    }
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl Link {
    /// Starts the supervisor. Returns the owner and the receiver for device-initiated requests
    /// (every request must be answered; see [`IncomingRequest`]).
    pub fn spawn(
        connector: Arc<dyn Connector>,
        cfg: LinkConfig,
    ) -> (Link, mpsc::Receiver<IncomingRequest>) {
        let (state_tx, state_rx) = watch::channel(LinkState::Connecting { attempt: 0 });
        let (session_tx, session_rx) = watch::channel(None);
        let (info_tx, info_rx) = watch::channel(None);
        let (incoming_tx, incoming_rx) = mpsc::channel(cfg.incoming_capacity.max(1));
        let (events_tx, _) = broadcast::channel(cfg.event_capacity.max(1));
        let shutdown = CancellationToken::new();
        let endpoint = connector.describe();
        let restart_hint = Arc::new(watch::channel(0u64).0);
        let (wait_cause_tx, wait_cause_rx) = watch::channel(None);
        let hold = Arc::new(HoldShared::new());
        let sup = Supervisor {
            restart_hint: restart_hint.clone(),
            wait_cause_tx,
            hold: hold.clone(),
            connector,
            cfg,
            state_tx,
            session_tx,
            info_tx,
            incoming_tx,
            events_tx: events_tx.clone(),
            shutdown: shutdown.clone(),
            endpoint: endpoint.clone(),
        };
        let task = tokio::spawn(sup.run());
        let handle = LinkHandle {
            state: state_rx,
            session: session_rx,
            info: info_rx,
            events: events_tx,
            shutdown,
            endpoint,
            restart_hint,
            wait_cause: wait_cause_rx,
            hold,
        };
        (Link { handle, task }, incoming_rx)
    }

    /// A cloneable handle.
    pub fn handle(&self) -> LinkHandle {
        self.handle.clone()
    }

    /// Stops the supervisor, closes the session and waits for the task to finish.
    pub async fn shutdown(self) {
        self.handle.shutdown.cancel();
        let _ = self.task.await;
    }
}

impl LinkHandle {
    /// Current state.
    pub fn state(&self) -> LinkState {
        self.state.borrow().clone()
    }

    /// A receiver that observes every state change.
    pub fn watch_state(&self) -> watch::Receiver<LinkState> {
        self.state.clone()
    }

    /// Endpoint description.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The cause of the current `Waiting` state; None while not waiting.
    pub fn wait_cause(&self) -> Option<WaitCause> {
        if matches!(*self.state.borrow(), LinkState::Waiting { .. }) {
            self.wait_cause.borrow().clone()
        } else {
            None
        }
    }

    /// A receiver that observes the cause: set (Some) just before the state becomes `Waiting`, reset (None) just
    /// after it leaves `Waiting`.
    pub fn watch_wait_cause(&self) -> watch::Receiver<Option<WaitCause>> {
        self.wait_cause.clone()
    }

    /// The linked session, if any.
    pub fn session(&self) -> Option<SessionHandle> {
        self.session.borrow().clone()
    }

    /// Latest INFO snapshot (refreshed by the keepalive).
    pub fn device_info(&self) -> Option<Info> {
        self.info.borrow().clone()
    }

    /// Subscribes to device events (EVT frames on any channel).
    pub fn subscribe_events(&self) -> broadcast::Receiver<Frame> {
        self.events.subscribe()
    }

    /// Typed request on the linked session; [`LinkError::NotLinked`] otherwise.
    ///
    /// A successful `control.REBOOT` tells the supervisor to expect the device to restart: it
    /// repeats the handshake (or reconnects, if the transport drops) without waiting for the
    /// keepalive to notice.
    pub async fn call<R: Request>(&self, req: &R) -> Result<R::Response, LinkError> {
        let r = self.session().ok_or(LinkError::NotLinked)?.call(req).await;
        if r.is_ok() {
            self.after_request(R::CHAN, R::METHOD);
        }
        r
    }

    /// Raw request on the linked session (same REBOOT handling as [`call`](Self::call)).
    pub async fn request_raw(
        &self,
        chan: u8,
        method: u16,
        payload: Vec<u8>,
    ) -> Result<Frame, LinkError> {
        let r = self
            .session()
            .ok_or(LinkError::NotLinked)?
            .request_raw(chan, method, payload)
            .await;
        if r.is_ok() {
            self.after_request(chan, method);
        }
        r
    }

    fn after_request(&self, chan: u8, method: u16) {
        if (chan, method)
            == (
                m80_proto::chan::CONTROL,
                m80_proto::chan::control::method::REBOOT,
            )
        {
            self.restart_hint.send_modify(|n| *n += 1);
        }
    }

    /// Sends an EVT on the linked session.
    pub async fn notify(&self, chan: u8, method: u16, payload: Vec<u8>) -> Result<(), LinkError> {
        self.session()
            .ok_or(LinkError::NotLinked)?
            .notify(chan, method, payload)
            .await
    }

    /// Waits until linked (or the supervisor stops) and returns the link info.
    pub async fn wait_linked(&self) -> Option<Arc<LinkInfo>> {
        let mut rx = self.state.clone();
        let r = rx
            .wait_for(|s| matches!(s, LinkState::Linked(_) | LinkState::Stopped))
            .await
            .ok()?
            .linked()
            .cloned();
        r
    }

    /// Requests shutdown without waiting.
    pub fn shutdown(&self) {
        self.shutdown.cancel();
    }

    /// From now on the supervisor opens no port until the hold is dropped. A session that is up stays usable until it
    /// ends (the keyboard drops USB) or `close_session` ends it; then the state is `Waiting` with `WaitCause::Held`
    /// (FU-S2). A second hold while one exists is allowed: the supervisor stays held until both are dropped.
    pub fn hold(&self, why: &'static str) -> LinkHold {
        self.hold.state.send_modify(|s| s.holds += 1);
        tracing::info!(why, "link: held");
        LinkHold {
            shared: self.hold.clone(),
            why,
        }
    }

    /// Whether a [`LinkHold`] exists now.
    pub fn is_held(&self) -> bool {
        self.hold.held()
    }
}

/// After a host-initiated REBOOT is acknowledged, how long to wait for the transport to drop
/// before repeating the handshake on the same transport.
const REBOOT_GRACE: Duration = Duration::from_millis(500);

struct Supervisor {
    restart_hint: Arc<watch::Sender<u64>>,
    wait_cause_tx: watch::Sender<Option<WaitCause>>,
    hold: Arc<HoldShared>,
    connector: Arc<dyn Connector>,
    cfg: LinkConfig,
    state_tx: watch::Sender<LinkState>,
    session_tx: watch::Sender<Option<SessionHandle>>,
    info_tx: watch::Sender<Option<Info>>,
    incoming_tx: mpsc::Sender<IncomingRequest>,
    events_tx: broadcast::Sender<Frame>,
    shutdown: CancellationToken,
    endpoint: String,
}

enum Outcome {
    Shutdown,
    Lost(LinkError),
    Incompatible(String),
    /// A holder ended the session ([`LinkHold::close_session`]).
    Closed,
}

enum End {
    Shutdown,
    Lost(LinkError),
    Restarted,
    Closed,
}

/// Tracks the device's `boot_id` within one device session (v1 clarifications, "Restart
/// detection"): the host re-handshakes whenever it observes a different `boot_id`. Uptime is
/// deliberately not used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BootIdTracker {
    known: Option<u64>,
}

impl BootIdTracker {
    /// Starts from the boot id reported by the handshake (if any).
    pub fn new(boot_id: Option<u64>) -> Self {
        BootIdTracker { known: boot_id }
    }

    /// The boot id of the current session, once known.
    pub fn boot_id(&self) -> Option<u64> {
        self.known
    }

    /// Feeds a boot id observed later (e.g. in INFO). Returns true if it differs from the known
    /// one, i.e. the device restarted. A device that did not report one in HELLO but does in INFO
    /// establishes it here; a missing value never signals a restart.
    pub fn observe(&mut self, boot_id: Option<u64>) -> bool {
        match (self.known, boot_id) {
            (Some(k), Some(b)) => k != b,
            (None, Some(b)) => {
                self.known = Some(b);
                false
            }
            (_, None) => false,
        }
    }
}

impl Supervisor {
    async fn run(self) {
        let mut attempt: u32 = 0;
        let mut generation: u64 = 0;
        loop {
            if self.shutdown.is_cancelled() {
                break;
            }
            if self.hold.held() {
                // FU-S2: no port while held; connect at once when the last hold goes.
                if !self.wait_held(attempt).await {
                    break;
                }
                attempt = 0;
                continue;
            }
            attempt = attempt.saturating_add(1);
            self.state_tx
                .send_replace(LinkState::Connecting { attempt });
            self.wait_cause_tx.send_replace(None);
            let res = tokio::select! {
                _ = self.shutdown.cancelled() => break,
                // a hold abandons the connect in flight (dropping it closes whatever it opened)
                _ = self.hold.until_held() => continue,
                r = tokio::time::timeout(self.cfg.connect_timeout, self.connector.connect()) => r,
            };
            if self.hold.held() {
                // held as the connect returned: the transport (if any) is closed unused
                continue;
            }
            let transport = match res {
                Ok(Ok(t)) => t,
                Ok(Err(e)) => {
                    let cause = WaitCause::of_connect_error(&e);
                    if !self.backoff(attempt, e.to_string(), cause).await {
                        break;
                    }
                    continue;
                }
                Err(_) => {
                    let error = "connect timed out".to_string();
                    if !self.backoff(attempt, error, WaitCause::Other).await {
                        break;
                    }
                    continue;
                }
            };
            tracing::debug!(endpoint = %self.endpoint, "transport open");
            let session = Session::spawn(
                Counted::new(transport, &self.hold),
                self.cfg.session.clone(),
                self.incoming_tx.clone(),
                self.events_tx.clone(),
            );
            let outcome = loop {
                self.state_tx.send_replace(LinkState::Handshaking);
                session.set_generation(generation + 1);
                let hs = tokio::select! {
                    _ = self.shutdown.cancelled() => break Outcome::Shutdown,
                    _ = self.hold.until_close() => break Outcome::Closed,
                    e = session.closed() => Err(e),
                    r = handshake(&session, &self.cfg.hello) => r,
                };
                let neg = match hs {
                    Ok(n) => n,
                    Err(LinkError::Incompatible(m)) => break Outcome::Incompatible(m),
                    Err(e) => break Outcome::Lost(e),
                };
                let info = tokio::select! {
                    _ = self.shutdown.cancelled() => break Outcome::Shutdown,
                    _ = self.hold.until_close() => break Outcome::Closed,
                    r = session.call(&InfoReq) => r,
                };
                let info = match info {
                    Ok(i) => Some(i),
                    Err(LinkError::Remote { code, .. }) => {
                        tracing::info!(%code, "device does not answer INFO; keepalive uses PING");
                        None
                    }
                    Err(e) => break Outcome::Lost(e),
                };
                let mut boot = BootIdTracker::new(neg.device.boot_id);
                if boot.observe(info.as_ref().and_then(|i| i.boot_id)) {
                    // Restarted between HELLO and INFO: the handshake belongs to the old boot.
                    tracing::info!("device restarted during the handshake; repeating it");
                    session.clear_dedupe();
                    continue;
                }
                if boot.boot_id().is_none() {
                    tracing::info!(
                        "device reports no boot_id; restarts are only noticed on transport loss or REBOOT"
                    );
                }
                attempt = 0;
                generation += 1;
                let li = Arc::new(LinkInfo {
                    generation,
                    endpoint: self.endpoint.clone(),
                    device: neg.device,
                    max_frame: neg.max_frame,
                    info: info.clone(),
                    boot_id: boot.boot_id(),
                    linked_at: SystemTime::now(),
                });
                tracing::info!(
                    generation,
                    fw = %li.device.fw,
                    fw_ver = %li.device.fw_ver,
                    device_id = %m80_proto::to_hex(&li.device.device_id),
                    max_frame = li.max_frame,
                    caps = ?li.device.caps,
                    boot_id = ?li.boot_id,
                    "linked"
                );
                let use_info = info.is_some();
                self.info_tx.send_replace(info);
                self.session_tx.send_replace(Some(session.clone()));
                self.state_tx.send_replace(LinkState::Linked(li));
                let end = self.monitor(&session, boot, use_info).await;
                self.session_tx.send_replace(None);
                match end {
                    End::Restarted => {
                        tracing::info!("device restart detected; repeating handshake");
                        session.clear_dedupe();
                        continue;
                    }
                    End::Lost(e) => break Outcome::Lost(e),
                    End::Shutdown => break Outcome::Shutdown,
                    End::Closed => break Outcome::Closed,
                }
            };
            session.close();
            if !matches!(outcome, Outcome::Shutdown) && self.hold.held() {
                // FU-S2: the session ended while held (the device dropped USB, or a holder closed it): wait held,
                // without a backoff (the top of the loop).
                match &outcome {
                    Outcome::Lost(e) => tracing::info!(error = %e, "link lost while held"),
                    Outcome::Incompatible(m) => {
                        tracing::info!(error = %m, "incompatible device while held")
                    }
                    _ => tracing::info!("link: the session was closed for the hold"),
                }
                continue;
            }
            match outcome {
                Outcome::Shutdown => break,
                Outcome::Closed => {}
                Outcome::Lost(e) => {
                    tracing::info!(error = %e, "link lost");
                    let cause = WaitCause::Other;
                    if !self.backoff(attempt.max(1), e.to_string(), cause).await {
                        break;
                    }
                }
                Outcome::Incompatible(m) => {
                    tracing::error!(error = %m, "incompatible device");
                    let cause = WaitCause::incompatible(m.clone());
                    if !self
                        .wait(self.cfg.backoff_max, attempt.max(1), m, cause)
                        .await
                    {
                        break;
                    }
                }
            }
        }
        self.session_tx.send_replace(None);
        self.state_tx.send_replace(LinkState::Stopped);
        self.wait_cause_tx.send_replace(None);
    }

    fn delay_for(&self, attempt: u32) -> Duration {
        let exp = attempt.saturating_sub(1).min(16);
        self.cfg
            .backoff_initial
            .saturating_mul(1u32 << exp)
            .min(self.cfg.backoff_max)
    }

    /// Waits the backoff delay for `attempt`; returns false if shut down meanwhile.
    async fn backoff(&self, attempt: u32, error: String, cause: WaitCause) -> bool {
        let d = self.delay_for(attempt);
        self.wait(d, attempt, error, cause).await
    }

    async fn wait(&self, d: Duration, attempt: u32, error: String, cause: WaitCause) -> bool {
        tracing::debug!(attempt, retry_in_ms = d.as_millis() as u64, %error, ?cause, "waiting to reconnect");
        // The cause first, so whoever sees `Waiting` can read why.
        self.wait_cause_tx.send_replace(Some(cause));
        self.state_tx.send_replace(LinkState::Waiting {
            attempt,
            retry_in: d,
            error,
        });
        tokio::select! {
            _ = self.shutdown.cancelled() => false,
            _ = tokio::time::sleep(d) => true,
            // a hold ends the backoff: the top of the loop then waits held (FU-S2)
            _ = self.hold.until_held() => true,
        }
    }

    /// FU-S2: `Waiting` with [`WaitCause::Held`] until every hold is dropped; false if shut down meanwhile.
    async fn wait_held(&self, attempt: u32) -> bool {
        tracing::info!("link: held; no port is opened until the hold is dropped");
        self.wait_cause_tx.send_replace(Some(WaitCause::Held));
        self.state_tx.send_replace(LinkState::Waiting {
            attempt,
            retry_in: Duration::ZERO,
            error: HELD_ERROR.into(),
        });
        tokio::select! {
            _ = self.shutdown.cancelled() => false,
            _ = self.hold.until_released() => {
                tracing::info!("link: released; connecting");
                true
            }
        }
    }

    async fn monitor(
        &self,
        session: &SessionHandle,
        mut boot: BootIdTracker,
        use_info: bool,
    ) -> End {
        let mut hint = self.restart_hint.subscribe();
        hint.borrow_and_update();
        let period = self.cfg.keepalive;
        let mut use_info = use_info;
        let mut ticker = period.map(|p| {
            let mut t = tokio::time::interval_at(Instant::now() + p, p);
            t.set_missed_tick_behavior(MissedTickBehavior::Delay);
            t
        });
        loop {
            tokio::select! {
                _ = self.shutdown.cancelled() => return End::Shutdown,
                _ = self.hold.until_close() => return End::Closed,
                e = session.closed() => return End::Lost(e),
                r = hint.changed() => {
                    if r.is_err() {
                        return End::Shutdown;
                    }
                    // The host asked the device to reboot. If the transport drops (USB
                    // re-enumeration) handle it as a lost link; otherwise repeat the handshake.
                    tokio::select! {
                        _ = self.shutdown.cancelled() => return End::Shutdown,
                        _ = self.hold.until_close() => return End::Closed,
                        e = session.closed() => return End::Lost(e),
                        _ = tokio::time::sleep(REBOOT_GRACE) => return End::Restarted,
                    }
                }
                _ = async {
                    match ticker.as_mut() {
                        Some(t) => { t.tick().await; }
                        None => std::future::pending::<()>().await,
                    }
                } => {}
            }
            // Keepalive: INFO (liveness + boot_id) or, for devices without INFO, PING. Sent every
            // `keepalive` period (≤ 10 s by default), which also keeps the device's 15 s "host
            // linked" window open when nothing else is being sent.
            let probe = async {
                if use_info {
                    session.call(&InfoReq).await.map(Some)
                } else {
                    session.call(&Ping(None)).await.map(|_| None)
                }
            };
            let r = tokio::select! {
                _ = self.shutdown.cancelled() => return End::Shutdown,
                _ = self.hold.until_close() => return End::Closed,
                e = session.closed() => return End::Lost(e),
                r = probe => r,
            };
            match r {
                Ok(Some(info)) => {
                    if boot.observe(info.boot_id) {
                        tracing::info!(
                            old = ?boot.boot_id(),
                            new = ?info.boot_id,
                            "device boot_id changed"
                        );
                        return End::Restarted;
                    }
                    self.info_tx.send_replace(Some(info));
                }
                Ok(None) => {}
                // An ERR still proves the device is alive.
                Err(LinkError::Remote { .. }) => use_info = false,
                Err(e) => return End::Lost(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(k: io::ErrorKind) -> io::Error {
        io::Error::new(k, "x")
    }

    #[test]
    fn connect_errors_by_kind() {
        for windows in [false, true] {
            let c = |e: io::Error| classify_connect_error(&e, windows);
            assert_eq!(c(kind(io::ErrorKind::NotFound)), WaitCause::NoDevice);
            assert_eq!(c(kind(io::ErrorKind::ResourceBusy)), WaitCause::PortBusy);
            assert_eq!(
                c(kind(io::ErrorKind::PermissionDenied)),
                WaitCause::PortDenied
            );
            for other in [
                io::ErrorKind::TimedOut,
                io::ErrorKind::ConnectionRefused,
                io::ErrorKind::Other,
                io::ErrorKind::InvalidInput,
            ] {
                assert_eq!(c(kind(other)), WaitCause::Other, "{other:?}");
            }
        }
    }

    #[test]
    fn raw_os_errors_5_and_32_are_a_busy_port_on_windows_only() {
        for code in [5, 32] {
            let e = io::Error::from_raw_os_error(code);
            assert_eq!(
                classify_connect_error(&e, true),
                WaitCause::PortBusy,
                "{code}"
            );
            // On Unix 5 is EIO and 32 EPIPE: not a busy port.
            assert_eq!(
                classify_connect_error(&e, false),
                WaitCause::Other,
                "{code}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_errnos() {
        let c = |code| classify_connect_error(&io::Error::from_raw_os_error(code), false);
        assert_eq!(c(16), WaitCause::PortBusy, "EBUSY");
        assert_eq!(c(13), WaitCause::PortDenied, "EACCES");
        assert_eq!(c(1), WaitCause::PortDenied, "EPERM");
        assert_eq!(c(2), WaitCause::NoDevice, "ENOENT");
        assert_eq!(c(6), WaitCause::Other, "ENXIO");
    }

    /// What the serial connector really returns: serialport's error wrapped in `io::Error::other`.
    #[cfg(feature = "serial")]
    #[test]
    fn wrapped_serialport_errors() {
        use tokio_serial::{Error, ErrorKind};
        let wrap = |k, msg: &str| io::Error::other(Error::new(k, msg));
        let busy = wrap(ErrorKind::NoDevice, "Device or resource busy");
        assert_eq!(classify_connect_error(&busy, false), WaitCause::PortBusy);
        let locked = wrap(
            ErrorKind::NoDevice,
            "Unable to acquire exclusive lock on serial port",
        );
        assert_eq!(classify_connect_error(&locked, false), WaitCause::PortBusy);
        // Windows folds "access denied" and "not found" into NoDevice: not distinguishable.
        assert_eq!(classify_connect_error(&busy, true), WaitCause::Other);
        let denied = wrap(
            ErrorKind::Io(io::ErrorKind::PermissionDenied),
            "Permission denied",
        );
        assert_eq!(
            classify_connect_error(&denied, false),
            WaitCause::PortDenied
        );
        let gone = wrap(
            ErrorKind::Io(io::ErrorKind::NotFound),
            "No such file or directory",
        );
        assert_eq!(classify_connect_error(&gone, false), WaitCause::NoDevice);
        let unknown = wrap(ErrorKind::Unknown, "Device not configured");
        assert_eq!(classify_connect_error(&unknown, false), WaitCause::Other);
        // Some other wrapped error is not looked into.
        let other = io::Error::other("no USB serial device here");
        assert_eq!(classify_connect_error(&other, false), WaitCause::Other);
    }

    #[test]
    fn incompatible_device_proto_from_the_message() {
        assert_eq!(
            WaitCause::incompatible("device speaks protocol 2 (host supports 1)".into()),
            WaitCause::Incompatible {
                device_proto: Some(2),
                message: "device speaks protocol 2 (host supports 1)".into()
            }
        );
        assert_eq!(
            WaitCause::incompatible("device max_frame 64 is below the minimum of 256".into()),
            WaitCause::Incompatible {
                device_proto: None,
                message: "device max_frame 64 is below the minimum of 256".into()
            }
        );
        assert!(matches!(
            WaitCause::incompatible("device speaks protocol x".into()),
            WaitCause::Incompatible {
                device_proto: None,
                ..
            }
        ));
    }
}
