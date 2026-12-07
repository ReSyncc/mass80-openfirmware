//! The sound controller (`docs/contracts/sound/README.md` "On the computer"): one Tokio task that
//! takes the source's events, the Home layout's two switches and the device sessions, decides what
//! STATE the keyboard gets and when ("When STATE is sent"), runs the requests of the keyboard and of
//! IPC one at a time in arrival order ("Requests"), and keeps what `sound.get` and the `sound`
//! notification report. It never blocks: the source's own thread observes, `apply` and `read` run
//! through `spawn_blocking`, link requests in tasks of their own whose outcome comes back as a
//! [`CtlMsg`].
//!
//! "No STATE sent after an answer reports older values than that answer": a request's read-back
//! becomes the controller's snapshot before the answer is sent, after every event the source sent
//! before it (those are drained first), and every STATE is built when it is sent.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use m80_ipc::api::sound as api;
use m80_link::{IncomingRequest, LinkError, LinkInfo, SessionHandle};
use m80_proto::chan::sound::{self as chan, reason as wire, Answer, State};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::source::{message_for, Capability, Level, Request, Snapshot, SourceError, SourceEvent};
use super::state::{answer_ok, flags, ipc_input, ipc_output, percent, state_for, wire_reason};
use super::Inner;
use crate::features::home::HomeLayout;
use crate::service::ServiceHandle;

/// Changes are coalesced this long from the first one (rule 2).
pub const COALESCE: Duration = Duration::from_millis(100);
/// After a handshake, the first STATE waits this long for the source's first snapshot (rule 1).
pub const FIRST_WAIT: Duration = Duration::from_secs(1);
/// A STATE that got no answer: the newest is sent this long later if nothing changed meanwhile.
pub const RESEND: Duration = Duration::from_secs(10);
/// The system is given this long to complete a change (then `no reply`).
pub const APPLY_LIMIT: Duration = Duration::from_millis(800);
/// Every request is answered at most this long after it arrived.
pub const ANSWER_WITHIN: Duration = Duration::from_millis(900);

/// One request to run, in arrival order.
pub(crate) enum Job {
    /// SET_VOLUME, SET_MUTE or SET_MIC_MUTE from the keyboard.
    Device {
        req: IncomingRequest,
        ask: Request,
        arrived: Instant,
    },
    /// `sound.set_*`: answered with the outcome and the view after it.
    Ipc {
        ask: Request,
        arrived: Instant,
        reply: oneshot::Sender<(Outcome, api::Sound)>,
    },
}

impl Job {
    fn ask(&self) -> Request {
        match self {
            Job::Device { ask, .. } | Job::Ipc { ask, .. } => *ask,
        }
    }

    fn arrived(&self) -> Instant {
        match self {
            Job::Device { arrived, .. } | Job::Ipc { arrived, .. } => *arrived,
        }
    }
}

/// How a request ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outcome {
    /// Applied; the snapshot read back.
    Ok(Snapshot),
    /// Sound is off for this computer (the source is not called).
    Off,
    /// The capability is unavailable (the source is not called), with its reason.
    Unavailable(Option<&'static str>),
    /// The source's error.
    Failed(SourceError),
    /// The system did not complete it within its time.
    NoReply,
}

impl Outcome {
    fn as_str(&self) -> &'static str {
        match self {
            Outcome::Ok(_) => "ok",
            Outcome::Off => "off",
            Outcome::Unavailable(_) => "unavailable",
            Outcome::Failed(_) => "failed",
            Outcome::NoReply => "no reply",
        }
    }
}

/// What the controller's helpers report back.
pub(crate) enum CtlMsg {
    /// A new device session.
    Linked(Arc<LinkInfo>),
    /// The session ended.
    Unlinked,
    /// A request arrived.
    Job(Job),
    /// A request's `apply` ended (None: not within its time).
    Applied {
        job: Job,
        result: Option<Result<Snapshot, SourceError>>,
    },
    /// A STATE was answered (or not).
    StateDone {
        gen: u64,
        state: Box<State>,
        result: Result<(), LinkError>,
    },
    /// The capability read while sound is off.
    OffCapability(api::Capability),
}

impl std::fmt::Debug for CtlMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            CtlMsg::Linked(_) => "Linked",
            CtlMsg::Unlinked => "Unlinked",
            CtlMsg::Job(_) => "Job",
            CtlMsg::Applied { .. } => "Applied",
            CtlMsg::StateDone { .. } => "StateDone",
            CtlMsg::OffCapability(_) => "OffCapability",
        })
    }
}

/// One device session.
struct Dev {
    gen: u64,
    session: SessionHandle,
    /// The device advertises `sound`.
    ok: bool,
    /// The last STATE sent (attempted) in this session.
    sent: Option<State>,
    /// The last STATE the device accepted.
    accepted: Option<State>,
    in_flight: bool,
    /// The next STATE built from what the computer reports goes out at once (a handshake, sound
    /// switched on).
    at_once: bool,
    /// Until then the first STATE waits for the source's first snapshot (rule 1).
    wait_until: Instant,
    /// Keyboard requests answered in this session.
    requests: u64,
}

/// The controller task's state.
pub(crate) struct Controller {
    h: ServiceHandle,
    inner: Arc<Inner>,
    rx: mpsc::UnboundedReceiver<CtlMsg>,
    source_rx: Option<mpsc::UnboundedReceiver<SourceEvent>>,
    layout: Option<watch::Receiver<HomeLayout>>,
    enabled: bool,
    level_bar: bool,
    /// What the running source reported (None: nothing yet, or not running).
    capability: Option<Capability>,
    snapshot: Option<Snapshot>,
    /// While off: the capability of the last read (None: not read yet).
    off_capability: Option<api::Capability>,
    dev: Option<Dev>,
    due: Option<Instant>,
    resend_at: Option<Instant>,
    force: bool,
    queue: VecDeque<Job>,
    busy: bool,
    last_note: Option<api::Sound>,
}

async fn recv_opt<T>(rx: &mut Option<mpsc::UnboundedReceiver<T>>) -> Option<T> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

async fn layout_changed(rx: &mut Option<watch::Receiver<HomeLayout>>) -> bool {
    match rx {
        Some(r) => r.changed().await.is_ok(),
        None => std::future::pending().await,
    }
}

async fn sleep_until(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t).await,
        None => std::future::pending().await,
    }
}

impl Controller {
    pub(crate) fn new(
        h: ServiceHandle,
        inner: Arc<Inner>,
        rx: mpsc::UnboundedReceiver<CtlMsg>,
        layout: Option<watch::Receiver<HomeLayout>>,
    ) -> Controller {
        let (enabled, level_bar) = layout.as_ref().map_or((true, true), |l| {
            let l = l.borrow();
            (l.sound, l.sound_level)
        });
        Controller {
            h,
            inner,
            rx,
            source_rx: None,
            layout,
            enabled,
            level_bar,
            capability: None,
            snapshot: None,
            off_capability: None,
            dev: None,
            due: None,
            resend_at: None,
            force: false,
            queue: VecDeque::new(),
            busy: false,
            last_note: None,
        }
    }

    /// Runs until `shutdown`; the source is stopped on the way out.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        tracing::info!(
            on = self.enabled,
            level_bar = self.level_bar,
            source = self.inner.kind,
            "sound: sound controls for this computer"
        );
        if let Ok((_, info)) = self.h.linked() {
            self.on_linked(info);
        }
        if self.enabled {
            self.start_source();
        } else {
            self.read_off_capability();
        }
        self.update();
        loop {
            let deadline = self.deadline();
            tokio::select! {
                _ = shutdown.cancelled() => break,
                m = self.rx.recv() => match m {
                    Some(m) => self.on_msg(m),
                    None => break,
                },
                ev = recv_opt(&mut self.source_rx) => match ev {
                    Some(ev) => self.on_source(ev),
                    None => self.source_rx = None,
                },
                ok = layout_changed(&mut self.layout) => {
                    if ok {
                        let (on, level) = self.layout.as_mut().map_or((true, true), |l| {
                            let l = l.borrow_and_update();
                            (l.sound, l.sound_level)
                        });
                        self.set_switches(on, level).await;
                    } else {
                        self.layout = None;
                    }
                }
                _ = sleep_until(deadline) => {}
            }
            self.update();
        }
        self.stop_source().await;
    }

    // ---- inputs ----------------------------------------------------------------------------

    fn start_source(&mut self) {
        let (tx, rx) = mpsc::unbounded_channel();
        self.source_rx = Some(rx);
        if let Err(e) = self.inner.source.start(tx) {
            tracing::warn!(error = %e, source = self.inner.kind, "sound: the source did not start");
        }
    }

    async fn stop_source(&mut self) {
        // Its channel is dropped first: nothing it still sends is read.
        self.source_rx = None;
        let src = self.inner.source.clone();
        let _ = tokio::task::spawn_blocking(move || src.stop()).await;
    }

    /// One read of the capability flags for the notifications while sound is off (S20).
    fn read_off_capability(&mut self) {
        self.off_capability = None;
        let (inner, tx) = (self.inner.clone(), self.inner.ctl_tx.clone());
        tokio::spawn(async move {
            let c = inner.read_capability().await;
            let _ = tx.send(CtlMsg::OffCapability(c));
        });
    }

    async fn set_switches(&mut self, on: bool, level_bar: bool) {
        if level_bar != self.level_bar {
            self.level_bar = level_bar;
            tracing::info!(level_bar, "sound: the level bar for this computer");
        }
        if on == self.enabled {
            return;
        }
        self.enabled = on;
        tracing::info!(on, "sound: sound controls for this computer");
        self.capability = None;
        self.snapshot = None;
        if on {
            self.off_capability = None;
            if let Some(d) = self.dev.as_mut() {
                d.at_once = true;
            }
            self.start_source();
        } else {
            self.stop_source().await;
            self.read_off_capability();
        }
    }

    fn on_source(&mut self, ev: SourceEvent) {
        if !self.enabled {
            return;
        }
        match ev {
            SourceEvent::Capability(c) => {
                tracing::info!(
                    level = c.level.as_str(),
                    reason = ?c.reason,
                    source = self.inner.kind,
                    "sound: capability"
                );
                if c.level == Level::Unavailable {
                    self.snapshot = None;
                }
                self.capability = Some(c);
            }
            SourceEvent::Changed(s) => {
                let o = s.output.as_ref();
                tracing::debug!(
                    output = ?o.map(|o| &o.name),
                    transport = ?o.map(|o| o.transport.as_str()),
                    volume = ?o.and_then(|o| o.volume).and_then(percent),
                    muted = ?o.and_then(|o| o.muted),
                    input = ?s.input.as_ref().map(|i| &i.name),
                    mic_muted = ?s.input.as_ref().and_then(|i| i.muted),
                    mic_in_use = ?s.mic_in_use,
                    "sound: the computer's sound"
                );
                if self.capability.is_none() {
                    self.capability = Some(Capability::full());
                }
                if self.capability.as_ref().is_some_and(|c| c.level == Level::Full) {
                    self.snapshot = Some(s);
                }
            }
        }
    }

    /// Takes every event the source sent so far.
    fn drain_source(&mut self) {
        let mut evs = Vec::new();
        if let Some(rx) = self.source_rx.as_mut() {
            while let Ok(ev) = rx.try_recv() {
                evs.push(ev);
            }
        }
        for ev in evs {
            self.on_source(ev);
        }
    }

    fn on_linked(&mut self, info: Arc<LinkInfo>) {
        let Ok((session, _)) = self.h.linked() else {
            return;
        };
        let ok = info.device.has_cap(chan::CAP);
        tracing::info!(generation = info.generation, sound = ok, "sound: device session");
        self.dev = Some(Dev {
            gen: info.generation,
            session,
            ok,
            sent: None,
            accepted: None,
            in_flight: false,
            at_once: true,
            wait_until: Instant::now() + FIRST_WAIT,
            requests: 0,
        });
        self.due = None;
        self.resend_at = None;
        self.force = false;
    }

    fn on_msg(&mut self, m: CtlMsg) {
        match m {
            CtlMsg::Linked(info) => {
                if self.dev.as_ref().map(|d| d.gen) != Some(info.generation) {
                    self.on_linked(info);
                }
            }
            CtlMsg::Unlinked => {
                self.dev = None;
                self.due = None;
                self.resend_at = None;
                self.force = false;
            }
            CtlMsg::Job(j) => {
                self.queue.push_back(j);
                self.pump();
            }
            CtlMsg::Applied { job, result } => {
                self.busy = false;
                let o = match result {
                    Some(Ok(s)) => {
                        // what the source sent before the read-back is older than it
                        self.drain_source();
                        let unavailable = self
                            .capability
                            .as_ref()
                            .is_some_and(|c| c.level == Level::Unavailable);
                        if self.enabled && !unavailable {
                            if self.capability.is_none() {
                                self.capability = Some(Capability::full());
                            }
                            self.snapshot = Some(s.clone());
                        }
                        Outcome::Ok(s)
                    }
                    Some(Err(e)) => Outcome::Failed(e),
                    None => Outcome::NoReply,
                };
                self.finish(job, o);
                self.pump();
            }
            CtlMsg::StateDone { gen, state, result } => {
                if let Some(d) = self.dev.as_mut().filter(|d| d.gen == gen) {
                    d.in_flight = false;
                    match result {
                        Ok(()) => d.accepted = Some(*state),
                        Err(LinkError::Timeout { .. }) => {
                            tracing::info!("sound: STATE got no answer");
                            self.resend_at = Some(Instant::now() + RESEND);
                        }
                        Err(e) => tracing::warn!(error = %e, on = state.on, "sound: STATE refused"),
                    }
                }
            }
            CtlMsg::OffCapability(c) => {
                if !self.enabled {
                    self.off_capability = Some(c);
                }
            }
        }
    }

    // ---- requests --------------------------------------------------------------------------

    /// Starts the next request unless one runs: sound off and an unavailable capability are
    /// answered at once (the source is not called); else `apply` within what is left of its time.
    fn pump(&mut self) {
        while !self.busy {
            let Some(job) = self.queue.pop_front() else {
                return;
            };
            if !self.enabled {
                self.finish(job, Outcome::Off);
                continue;
            }
            if let Some(c) = self
                .capability
                .as_ref()
                .filter(|c| c.level == Level::Unavailable)
            {
                let r = c.reason;
                self.finish(job, Outcome::Unavailable(r));
                continue;
            }
            let budget = APPLY_LIMIT.min(ANSWER_WITHIN.saturating_sub(job.arrived().elapsed()));
            if budget.is_zero() {
                self.finish(job, Outcome::NoReply);
                continue;
            }
            self.busy = true;
            let (src, serial, tx, ask) = (
                self.inner.source.clone(),
                self.inner.serial.clone(),
                self.inner.ctl_tx.clone(),
                job.ask(),
            );
            tokio::spawn(async move {
                // One apply at a time, also when an earlier one ran past its time.
                let work = tokio::task::spawn_blocking(move || {
                    let _one = serial.lock().unwrap_or_else(|e| e.into_inner());
                    src.apply(ask)
                });
                let result = match tokio::time::timeout(budget, work).await {
                    Err(_) => None,
                    Ok(Err(e)) => Some(Err(SourceError::Refused(e.to_string()))),
                    Ok(Ok(r)) => Some(r),
                };
                let _ = tx.send(CtlMsg::Applied { job, result });
            });
        }
    }

    /// Answers a request (the view and the counters updated first).
    fn finish(&mut self, job: Job, o: Outcome) {
        let ask = job.ask();
        tracing::debug!(req = ask.as_str(), ask = ?ask, outcome = o.as_str(), "sound: request");
        match job {
            Job::Device { req, .. } => {
                let a = match &o {
                    Outcome::Ok(s) => answer_ok(ask, s),
                    Outcome::Off => Answer::failed(wire::OFF),
                    Outcome::Unavailable(_) => Answer::failed(wire::NOT_SUPPORTED),
                    Outcome::Failed(e) => Answer::failed(wire_reason(e)),
                    Outcome::NoReply => Answer::failed(wire::NO_REPLY),
                };
                if let Some(d) = self.dev.as_mut().filter(|d| d.gen == req.generation) {
                    d.requests += 1;
                }
                self.update();
                tokio::spawn(async move { req.respond(&a).await });
            }
            Job::Ipc { reply, .. } => {
                self.update();
                let _ = reply.send((o, self.inner.view()));
            }
        }
    }

    // ---- the decision ----------------------------------------------------------------------

    /// The STATE for what is known now; None while the source has not reported.
    fn desired(&self) -> Option<State> {
        if !self.enabled {
            return Some(State::off());
        }
        if self
            .capability
            .as_ref()
            .is_some_and(|c| c.level == Level::Unavailable)
        {
            return Some(State::off());
        }
        self.snapshot
            .as_ref()
            .map(|s| state_for(true, self.level_bar, true, s))
    }

    fn deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        let d = self.dev.as_ref().filter(|d| d.ok);
        let due = self.due.filter(|_| !d.is_some_and(|d| d.in_flight));
        let wait = d
            .filter(|d| d.wait_until > now && self.desired().is_none())
            .map(|d| d.wait_until);
        [due, wait, self.resend_at].into_iter().flatten().min()
    }

    fn update(&mut self) {
        let now = Instant::now();
        if self.resend_at.is_some_and(|t| now >= t) {
            self.resend_at = None;
            self.force = true;
        }
        self.schedule(now);
        self.publish();
    }

    fn schedule(&mut self, now: Instant) {
        let desired = self.desired();
        let Some(d) = self.dev.as_mut().filter(|d| d.ok) else {
            self.due = None;
            return;
        };
        let known = desired.is_some();
        let target = match desired {
            Some(s) => s,
            // rule 1: the source has not reported within 1 s of the handshake
            None if now >= d.wait_until => State::off(),
            None => {
                self.due = None;
                return;
            }
        };
        if d.sent.as_ref() == Some(&target) && !self.force {
            self.due = None;
            return;
        }
        let at_once = self.force || d.sent.is_none() || d.at_once || !target.on;
        let due = if at_once {
            now
        } else {
            self.due.unwrap_or(now + COALESCE)
        };
        self.due = Some(due);
        if due > now || d.in_flight {
            return;
        }
        // send
        d.in_flight = true;
        d.sent = Some(target.clone());
        if known {
            d.at_once = false;
        }
        self.due = None;
        self.force = false;
        self.resend_at = None;
        tracing::debug!(on = target.on, "sound: STATE");
        let (tx, gen, session) = (self.inner.ctl_tx.clone(), d.gen, d.session.clone());
        tokio::spawn(async move {
            let result = session.call(&target).await.map(|_| ());
            let _ = tx.send(CtlMsg::StateDone {
                gen,
                state: Box::new(target),
                result,
            });
        });
    }

    fn ipc_capability(&self) -> api::Capability {
        if !self.enabled {
            return self
                .off_capability
                .clone()
                .unwrap_or_else(|| self.inner.unknown_capability());
        }
        match &self.capability {
            Some(c) if c.level == Level::Unavailable => {
                let reason = c.reason.unwrap_or(super::source::reason::NOT_SUPPORTED);
                api::Capability {
                    level: Level::Unavailable.as_str().into(),
                    reason: Some(reason.into()),
                    message: Some(
                        c.message
                            .clone()
                            .unwrap_or_else(|| message_for(reason).into()),
                    ),
                    source: self.inner.kind.into(),
                    volume: None,
                    mute: None,
                    microphone: None,
                }
            }
            Some(_) if self.snapshot.is_some() => {
                self.inner.full_capability(self.snapshot.as_ref().map(flags))
            }
            _ => self.inner.unknown_capability(),
        }
    }

    fn publish(&mut self) {
        let shown = self.snapshot.as_ref().filter(|_| {
            self.enabled
                && self
                    .capability
                    .as_ref()
                    .is_some_and(|c| c.level == Level::Full)
        });
        let device = self.dev.as_ref().filter(|d| d.ok).map(|d| api::Device {
            on: d.accepted.as_ref().is_some_and(|s| s.on),
            requests: d.requests,
        });
        let sound = api::Sound {
            enabled: self.enabled,
            level_bar: self.level_bar,
            capability: self.ipc_capability(),
            output: shown.and_then(ipc_output),
            input: shown.and_then(ipc_input),
            device,
        };
        self.inner.set_view(sound.clone());
        if self.last_note.as_ref() != Some(&sound) {
            self.last_note = Some(sound.clone());
            let _ = self.inner.notes.send(sound);
        }
    }
}
