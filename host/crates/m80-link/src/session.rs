//! One live connection: framing, request/response correlation, retries, duplicate suppression and
//! event fan-out. The session is symmetric — the host service and the device simulator both use it.
//!
//! Spawning a session starts two tasks on the current runtime:
//!
//! * **reader** — reads the transport, deframes, and dispatches: RSP/ERR complete the matching
//!   pending request (keyed by `(chan, seq)`), REQ go to the `incoming` channel (after duplicate
//!   suppression), EVT go to the `events` broadcast channel.
//! * **writer** — drains an outbound queue of encoded frames to the transport, applying the optional
//!   [`FaultInjector`].
//!
//! Requests time out after `request_timeout` and are retried with the *same* `seq` up to `retries`
//! times, as PROTOCOL.md allows. On the receiving side, a retried REQ that was already answered gets
//! the cached response replayed instead of being handled twice, so handlers need not be idempotent.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use m80_proto::msg::{ErrPayload, ErrorCode, Message, PayloadError, Request};
use m80_proto::{Deframer, Frame, Kind, MAX_FRAME};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::LinkError;

/// What the writer should do with an outgoing frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultAction {
    /// Send normally (the frame may have been modified in place).
    Send,
    /// Silently drop it.
    Drop,
    /// Wait, then send (delays everything queued behind it too, like a slow link).
    Delay(Duration),
    /// Send it twice.
    Duplicate,
}

/// Hook for fault injection (simulator and tests).
pub trait FaultInjector: Send + Sync + fmt::Debug + 'static {
    /// Called for every outgoing wire frame (COBS-encoded, including the trailing `0x00`).
    fn on_send(&self, wire: &mut Vec<u8>) -> FaultAction;
    /// Called for every successfully decoded incoming frame; return `false` to drop it.
    fn on_receive(&self, _frame: &Frame) -> bool {
        true
    }
}

/// Session tuning.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// Largest decoded frame accepted from the peer.
    pub max_frame_rx: usize,
    /// Largest decoded frame sent before negotiation (updated after HELLO).
    pub max_frame_tx: usize,
    /// Time to wait for an RSP/ERR before retrying.
    pub request_timeout: Duration,
    /// Number of retries after the first attempt.
    pub retries: u32,
    /// How long answered requests are remembered for duplicate suppression.
    pub dedupe_window: Duration,
    /// Maximum remembered requests.
    pub dedupe_capacity: usize,
    /// Outbound queue depth (frames).
    pub outbound_capacity: usize,
    /// Optional fault injection.
    pub fault: Option<Arc<dyn FaultInjector>>,
    /// Label used in log lines (e.g. "host", "sim").
    pub label: &'static str,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            max_frame_rx: MAX_FRAME,
            max_frame_tx: MAX_FRAME,
            request_timeout: Duration::from_secs(2),
            retries: 2,
            dedupe_window: Duration::from_secs(10),
            dedupe_capacity: 64,
            outbound_capacity: 64,
            fault: None,
            label: "link",
        }
    }
}

/// Counters for diagnostics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SessionStats {
    /// Frames received and decoded.
    pub frames_rx: u64,
    /// Frames written.
    pub frames_tx: u64,
    /// Incoming frames dropped as corrupt.
    pub dropped_rx: u64,
    /// Request attempts that timed out (each retry counts).
    pub timeouts: u64,
    /// Duplicate incoming requests answered from the cache.
    pub replayed: u64,
}

type PendingMap = HashMap<(u8, u16), oneshot::Sender<Frame>>;

#[derive(Debug)]
enum DedupeState {
    InProgress,
    Done(Vec<u8>),
}

#[derive(Debug)]
struct DedupeEntry {
    chan: u8,
    seq: u16,
    fingerprint: u64,
    at: Instant,
    state: DedupeState,
}

enum DedupeVerdict {
    New,
    InProgress,
    Replay(Vec<u8>),
}

#[derive(Debug, Default)]
struct Dedupe {
    entries: Vec<DedupeEntry>,
}

impl Dedupe {
    fn check(
        &mut self,
        chan: u8,
        seq: u16,
        fp: u64,
        now: Instant,
        cfg: &SessionConfig,
    ) -> DedupeVerdict {
        // A request still being worked on is remembered however long it takes (as m80fw does for
        // its slow files requests): its retries must not run it again. Answered ones expire.
        self.entries.retain(|e| {
            matches!(e.state, DedupeState::InProgress)
                || now.duration_since(e.at) < cfg.dedupe_window
        });
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.chan == chan && e.seq == seq)
        {
            if self.entries[i].fingerprint == fp {
                return match &self.entries[i].state {
                    DedupeState::InProgress => DedupeVerdict::InProgress,
                    DedupeState::Done(w) => DedupeVerdict::Replay(w.clone()),
                };
            }
            // Same (chan, seq) but different content: a new request (peer restarted or wrapped).
            self.entries.remove(i);
        }
        if self.entries.len() >= cfg.dedupe_capacity {
            self.entries.remove(0);
        }
        self.entries.push(DedupeEntry {
            chan,
            seq,
            fingerprint: fp,
            at: now,
            state: DedupeState::InProgress,
        });
        DedupeVerdict::New
    }

    fn complete(&mut self, chan: u8, seq: u16, fp: u64, wire: &[u8]) {
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.chan == chan && e.seq == seq && e.fingerprint == fp)
        {
            e.state = DedupeState::Done(wire.to_vec());
            e.at = Instant::now(); // the replay window starts with the answer
        }
    }
}

/// FNV-1a over method + payload: identifies a retried request.
fn fingerprint(method: u16, payload: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in method.to_le_bytes().iter().chain(payload) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

struct Shared {
    cfg: SessionConfig,
    out_tx: mpsc::Sender<Vec<u8>>,
    pending: Mutex<PendingMap>,
    dedupe: Mutex<Dedupe>,
    next_seq: AtomicU16,
    next_evt_seq: AtomicU16,
    max_frame_tx: AtomicUsize,
    closed: CancellationToken,
    close_reason: Mutex<Option<LinkError>>,
    frames_rx: AtomicU64,
    frames_tx: AtomicU64,
    dropped_rx: AtomicU64,
    timeouts: AtomicU64,
    replayed: AtomicU64,
    generation: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means another task panicked mid-update of plain data; keep going.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn close(&self, reason: LinkError) {
        {
            let mut r = lock(&self.close_reason);
            if r.is_none() {
                tracing::debug!(label = self.cfg.label, %reason, "session closed");
                *r = Some(reason);
            }
        }
        self.closed.cancel();
        // Dropping the senders wakes every waiting requester with "closed".
        lock(&self.pending).clear();
    }

    async fn send_wire(&self, wire: Vec<u8>) -> Result<(), LinkError> {
        if self.closed.is_cancelled() {
            return Err(self.reason());
        }
        self.out_tx.send(wire).await.map_err(|_| self.reason())
    }

    fn reason(&self) -> LinkError {
        lock(&self.close_reason)
            .clone()
            .unwrap_or(LinkError::Closed)
    }
}

/// Spawns sessions.
#[derive(Debug)]
pub struct Session;

impl Session {
    /// Starts a session over `transport`. Incoming requests are delivered to `incoming`; incoming
    /// events are published on `events`. Must be called within a Tokio runtime.
    pub fn spawn<T>(
        transport: T,
        cfg: SessionConfig,
        incoming: mpsc::Sender<IncomingRequest>,
        events: broadcast::Sender<Frame>,
    ) -> SessionHandle
    where
        T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let (out_tx, out_rx) = mpsc::channel(cfg.outbound_capacity.max(1));
        let shared = Arc::new(Shared {
            max_frame_tx: AtomicUsize::new(cfg.max_frame_tx),
            out_tx,
            pending: Mutex::new(HashMap::new()),
            dedupe: Mutex::new(Dedupe::default()),
            next_seq: AtomicU16::new(initial_seq()),
            next_evt_seq: AtomicU16::new(0),
            closed: CancellationToken::new(),
            close_reason: Mutex::new(None),
            frames_rx: AtomicU64::new(0),
            frames_tx: AtomicU64::new(0),
            dropped_rx: AtomicU64::new(0),
            timeouts: AtomicU64::new(0),
            replayed: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            cfg,
        });
        let (rd, wr) = tokio::io::split(transport);
        tokio::spawn(writer_task(shared.clone(), wr, out_rx));
        tokio::spawn(reader_task(shared.clone(), rd, incoming, events));
        SessionHandle { shared }
    }
}

/// Seeds request sequence numbers from the clock so a restarted host is unlikely to reuse a
/// `(chan, seq)` the device still remembers.
fn initial_seq() -> u16 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    ((nanos >> 10) as u16) | 1
}

async fn writer_task<W: AsyncWrite + Unpin>(
    shared: Arc<Shared>,
    mut wr: W,
    mut out_rx: mpsc::Receiver<Vec<u8>>,
) {
    loop {
        let mut wire = tokio::select! {
            _ = shared.closed.cancelled() => break,
            m = out_rx.recv() => match m {
                Some(w) => w,
                None => break,
            },
        };
        let action = shared
            .cfg
            .fault
            .as_ref()
            .map(|f| f.on_send(&mut wire))
            .unwrap_or(FaultAction::Send);
        let copies = match action {
            FaultAction::Drop => continue,
            FaultAction::Send => 1,
            FaultAction::Duplicate => 2,
            FaultAction::Delay(d) => {
                tokio::select! {
                    _ = shared.closed.cancelled() => break,
                    _ = tokio::time::sleep(d) => 1,
                }
            }
        };
        for _ in 0..copies {
            let res = tokio::select! {
                _ = shared.closed.cancelled() => return,
                r = async {
                    wr.write_all(&wire).await?;
                    wr.flush().await
                } => r,
            };
            if let Err(e) = res {
                shared.close(LinkError::Io(e.to_string()));
                return;
            }
            shared.frames_tx.fetch_add(1, Ordering::Relaxed);
        }
    }
    let _ = wr.shutdown().await;
}

async fn reader_task<R: AsyncRead + Unpin>(
    shared: Arc<Shared>,
    mut rd: R,
    incoming: mpsc::Sender<IncomingRequest>,
    events: broadcast::Sender<Frame>,
) {
    let mut deframer = Deframer::new(shared.cfg.max_frame_rx);
    let mut buf = vec![0u8; 4096];
    let mut frames = Vec::new();
    loop {
        let n = tokio::select! {
            _ = shared.closed.cancelled() => break,
            r = rd.read(&mut buf) => r,
        };
        match n {
            Ok(0) => {
                shared.close(LinkError::Io("connection closed by peer".into()));
                break;
            }
            Ok(n) => deframer.feed_with(&buf[..n], |f| frames.push(f)),
            Err(e) => {
                shared.close(LinkError::Io(e.to_string()));
                break;
            }
        }
        shared
            .dropped_rx
            .store(deframer.stats().dropped, Ordering::Relaxed);
        for f in frames.drain(..) {
            shared.frames_rx.fetch_add(1, Ordering::Relaxed);
            if let Some(fault) = &shared.cfg.fault {
                if !fault.on_receive(&f) {
                    continue;
                }
            }
            dispatch(&shared, f, &incoming, &events).await;
        }
    }
}

async fn dispatch(
    shared: &Arc<Shared>,
    f: Frame,
    incoming: &mpsc::Sender<IncomingRequest>,
    events: &broadcast::Sender<Frame>,
) {
    match f.kind {
        Kind::Rsp | Kind::Err => {
            let waiter = lock(&shared.pending).remove(&(f.chan, f.seq));
            match waiter {
                Some(tx) => {
                    let _ = tx.send(f);
                }
                None => tracing::trace!(
                    label = shared.cfg.label,
                    chan = f.chan,
                    seq = f.seq,
                    "late or unsolicited response dropped"
                ),
            }
        }
        Kind::Evt => {
            let _ = events.send(f);
        }
        Kind::Req => {
            let fp = fingerprint(f.method, &f.payload);
            let verdict =
                lock(&shared.dedupe).check(f.chan, f.seq, fp, Instant::now(), &shared.cfg);
            match verdict {
                DedupeVerdict::InProgress => {}
                DedupeVerdict::Replay(wire) => {
                    shared.replayed.fetch_add(1, Ordering::Relaxed);
                    let _ = shared.send_wire(wire).await;
                }
                DedupeVerdict::New => {
                    let req = IncomingRequest {
                        chan: f.chan,
                        seq: f.seq,
                        method: f.method,
                        payload: f.payload,
                        generation: shared.generation.load(Ordering::Relaxed),
                        responder: Some(Responder {
                            shared: shared.clone(),
                            fingerprint: fp,
                        }),
                    };
                    if let Err(e) = incoming.try_send(req) {
                        let (req, code, msg) = match e {
                            mpsc::error::TrySendError::Full(r) => (r, ErrorCode::Busy, "busy"),
                            mpsc::error::TrySendError::Closed(r) => {
                                (r, ErrorCode::UnknownMethod, "unknown method")
                            }
                        };
                        req.error(code, msg).await;
                    }
                }
            }
        }
    }
}

/// Cheap, cloneable handle to a session.
#[derive(Clone)]
pub struct SessionHandle {
    shared: Arc<Shared>,
}

impl fmt::Debug for SessionHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionHandle")
            .field("label", &self.shared.cfg.label)
            .field("closed", &self.is_closed())
            .finish()
    }
}

/// An RSP as is, an ERR as [`LinkError::Remote`].
fn rsp_or_remote(f: Frame) -> Result<Frame, LinkError> {
    if f.kind == Kind::Rsp {
        return Ok(f);
    }
    let e = ErrPayload::decode(&f.payload)
        .unwrap_or_else(|_| ErrPayload::new(ErrorCode::Internal, "malformed ERR"));
    Err(LinkError::Remote {
        code: e.code,
        msg: e.msg,
    })
}

struct PendingGuard<'a> {
    shared: &'a Shared,
    key: (u8, u16),
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        lock(&self.shared.pending).remove(&self.key);
    }
}

impl SessionHandle {
    /// Sends a REQ and waits for its RSP (returned) or ERR (as [`LinkError::Remote`]), retrying on
    /// timeout with the same `seq`.
    pub async fn request_raw(
        &self,
        chan: u8,
        method: u16,
        payload: Vec<u8>,
    ) -> Result<Frame, LinkError> {
        rsp_or_remote(self.request_reply(chan, method, payload).await?)
    }

    /// Like [`request_raw`](Self::request_raw), but an ERR reply is returned as `Ok` too (frame
    /// `kind` [`Kind::Err`]), for callers that need keys of the ERR payload beyond `code`/`msg`
    /// (e.g. `next` of a files WRITE_CHUNK at a wrong offset).
    pub async fn request_reply(
        &self,
        chan: u8,
        method: u16,
        payload: Vec<u8>,
    ) -> Result<Frame, LinkError> {
        let attempts = self.shared.cfg.retries + 1;
        self.request_reply_attempts(chan, method, payload, attempts)
            .await
    }

    /// Like [`request_reply`](Self::request_reply), for a request the device may take long to
    /// answer (e.g. a recursive DELETE on a slow card): the REQ is re-sent with the same `seq`
    /// every `request_timeout` until `budget` has passed (at least the configured attempts). A
    /// device answers a retry of a request it is still working on with nothing and the finished
    /// one from its duplicate cache, so the retries only cover a lost frame.
    pub async fn request_reply_within(
        &self,
        chan: u8,
        method: u16,
        payload: Vec<u8>,
        budget: Duration,
    ) -> Result<Frame, LinkError> {
        let cfg = &self.shared.cfg;
        let per = cfg.request_timeout.as_millis().max(1);
        let attempts = u32::try_from(budget.as_millis().div_ceil(per))
            .unwrap_or(u32::MAX)
            .max(cfg.retries + 1);
        self.request_reply_attempts(chan, method, payload, attempts)
            .await
    }

    /// [`call`](Self::call) with [`request_reply_within`](Self::request_reply_within)'s budget.
    pub async fn call_within<R: Request>(
        &self,
        req: &R,
        budget: Duration,
    ) -> Result<R::Response, LinkError> {
        let f = self
            .request_reply_within(R::CHAN, R::METHOD, req.encode(), budget)
            .await?;
        R::Response::decode(&rsp_or_remote(f)?.payload).map_err(LinkError::Payload)
    }

    async fn request_reply_attempts(
        &self,
        chan: u8,
        method: u16,
        payload: Vec<u8>,
        attempts: u32,
    ) -> Result<Frame, LinkError> {
        let s = &*self.shared;
        if s.closed.is_cancelled() {
            return Err(s.reason());
        }
        let (tx, mut rx) = oneshot::channel();
        let seq = {
            let mut pending = lock(&s.pending);
            let mut seq;
            loop {
                seq = s.next_seq.fetch_add(1, Ordering::Relaxed);
                if !pending.contains_key(&(chan, seq)) {
                    break;
                }
            }
            pending.insert((chan, seq), tx);
            seq
        };
        let _guard = PendingGuard {
            shared: s,
            key: (chan, seq),
        };
        let wire = Frame::new(chan, Kind::Req, seq, method, payload)
            .encode_with_limit(s.max_frame_tx.load(Ordering::Relaxed))?;
        for attempt in 1..=attempts {
            s.send_wire(wire.clone()).await?;
            match tokio::time::timeout(s.cfg.request_timeout, &mut rx).await {
                Ok(Ok(f)) => return Ok(f),
                Ok(Err(_)) => return Err(s.reason()),
                Err(_) => {
                    s.timeouts.fetch_add(1, Ordering::Relaxed);
                    tracing::debug!(
                        label = s.cfg.label,
                        chan,
                        seq,
                        method,
                        attempt,
                        "request timed out"
                    );
                }
            }
        }
        Err(LinkError::Timeout { attempts })
    }

    /// Typed request: encodes `req`, sends it on `R::CHAN`/`R::METHOD`, decodes the response.
    pub async fn call<R: Request>(&self, req: &R) -> Result<R::Response, LinkError> {
        let f = self.request_raw(R::CHAN, R::METHOD, req.encode()).await?;
        R::Response::decode(&f.payload).map_err(LinkError::Payload)
    }

    /// Sends an EVT (no reply) with the free-running event counter as `seq`.
    pub async fn notify(&self, chan: u8, method: u16, payload: Vec<u8>) -> Result<(), LinkError> {
        let s = &*self.shared;
        let seq = s.next_evt_seq.fetch_add(1, Ordering::Relaxed);
        let wire = Frame::new(chan, Kind::Evt, seq, method, payload)
            .encode_with_limit(s.max_frame_tx.load(Ordering::Relaxed))?;
        s.send_wire(wire).await
    }

    /// Sets the negotiated maximum frame size for outgoing frames.
    pub fn set_max_frame_tx(&self, n: usize) {
        self.shared.max_frame_tx.store(n, Ordering::Relaxed);
    }

    /// Current outgoing frame limit.
    pub fn max_frame_tx(&self) -> usize {
        self.shared.max_frame_tx.load(Ordering::Relaxed)
    }

    /// Stamps requests received from now on with `generation`. The supervisor sets this to the
    /// generation a handshake will produce *before* sending HELLO, so a device request that races
    /// ahead of the "linked" notification is still attributed to the right device session.
    pub fn set_generation(&self, generation: u64) {
        self.shared.generation.store(generation, Ordering::Relaxed);
    }

    /// Forgets remembered incoming requests (call after the peer restarted).
    pub fn clear_dedupe(&self) {
        lock(&self.shared.dedupe).entries.clear();
    }

    /// Closes the session; pending requests fail with [`LinkError::Closed`].
    pub fn close(&self) {
        self.shared.close(LinkError::Closed);
    }

    /// True once the session has closed.
    pub fn is_closed(&self) -> bool {
        self.shared.closed.is_cancelled()
    }

    /// Resolves when the session closes, with the reason.
    pub async fn closed(&self) -> LinkError {
        self.shared.closed.cancelled().await;
        self.shared.reason()
    }

    /// Diagnostic counters.
    pub fn stats(&self) -> SessionStats {
        let s = &self.shared;
        SessionStats {
            frames_rx: s.frames_rx.load(Ordering::Relaxed),
            frames_tx: s.frames_tx.load(Ordering::Relaxed),
            dropped_rx: s.dropped_rx.load(Ordering::Relaxed),
            timeouts: s.timeouts.load(Ordering::Relaxed),
            replayed: s.replayed.load(Ordering::Relaxed),
        }
    }
}

struct Responder {
    shared: Arc<Shared>,
    fingerprint: u64,
}

/// A REQ received from the peer. Answer it exactly once with [`respond`](Self::respond),
/// [`respond_raw`](Self::respond_raw) or [`error`](Self::error); dropping it unanswered sends
/// ERR 7 (internal).
pub struct IncomingRequest {
    /// Channel.
    pub chan: u8,
    /// Sequence number chosen by the peer.
    pub seq: u16,
    /// Method id.
    pub method: u16,
    /// Raw CBOR payload.
    pub payload: Vec<u8>,
    /// Link generation the request belongs to (see [`SessionHandle::set_generation`]); 0 for
    /// sessions not managed by the supervisor.
    pub generation: u64,
    responder: Option<Responder>,
}

impl fmt::Debug for IncomingRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IncomingRequest")
            .field("chan", &self.chan)
            .field("seq", &self.seq)
            .field("method", &self.method)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

impl IncomingRequest {
    /// Decodes the payload as `M`.
    pub fn decode<M: Message>(&self) -> Result<M, PayloadError> {
        M::decode(&self.payload)
    }

    /// Replies with a typed RSP.
    pub async fn respond<M: Message>(self, rsp: &M) {
        self.respond_raw(rsp.encode()).await;
    }

    /// Replies with a raw RSP payload.
    pub async fn respond_raw(mut self, payload: Vec<u8>) {
        if let Some(r) = self.responder.take() {
            send_reply(r, self.chan, self.seq, self.method, Kind::Rsp, payload).await;
        }
    }

    /// Replies with ERR `{code, msg}`.
    pub async fn error(mut self, code: ErrorCode, msg: &str) {
        if let Some(r) = self.responder.take() {
            let payload = ErrPayload::new(code, msg).encode();
            send_reply(r, self.chan, self.seq, self.method, Kind::Err, payload).await;
        }
    }

    /// Replies with ERR and a raw payload: `{code, msg}` plus any extra keys the method defines
    /// (e.g. `next` of a files WRITE_CHUNK at a wrong offset).
    pub async fn error_raw(mut self, payload: Vec<u8>) {
        if let Some(r) = self.responder.take() {
            send_reply(r, self.chan, self.seq, self.method, Kind::Err, payload).await;
        }
    }

    /// Replies with ERR 2 (bad payload) describing `e`.
    pub async fn bad_payload(self, e: &PayloadError) {
        let msg = e.to_string();
        self.error(ErrorCode::BadPayload, &msg).await;
    }
}

fn build_reply(
    r: &Responder,
    chan: u8,
    seq: u16,
    method: u16,
    kind: Kind,
    payload: Vec<u8>,
) -> Vec<u8> {
    let limit = r.shared.max_frame_tx.load(Ordering::Relaxed);
    let wire = Frame::new(chan, kind, seq, method, payload)
        .encode_with_limit(limit)
        .unwrap_or_else(|_| {
            let p = ErrPayload::new(ErrorCode::Internal, "response too large").encode();
            Frame::new(chan, Kind::Err, seq, method, p)
                .encode_with_limit(limit)
                .unwrap_or_default()
        });
    lock(&r.shared.dedupe).complete(chan, seq, r.fingerprint, &wire);
    wire
}

async fn send_reply(r: Responder, chan: u8, seq: u16, method: u16, kind: Kind, payload: Vec<u8>) {
    let wire = build_reply(&r, chan, seq, method, kind, payload);
    let _ = r.shared.send_wire(wire).await;
}

impl Drop for IncomingRequest {
    fn drop(&mut self) {
        if let Some(r) = self.responder.take() {
            let payload = ErrPayload::new(ErrorCode::Internal, "request dropped").encode();
            let wire = build_reply(&r, self.chan, self.seq, self.method, Kind::Err, payload);
            let _ = r.shared.out_tx.try_send(wire);
        }
    }
}
