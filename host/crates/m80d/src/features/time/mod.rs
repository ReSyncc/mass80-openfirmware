//! Device clock: TIME_SET (channel 0) after every handshake (R1) and every `[time]
//! sync_interval_secs` while linked (R2), and the IPC method `time.sync` (`host/docs/ipc/time.md`).
//! The local time and POSIX TZ rule come from [`timesync`], read through [`clock::HostClock`].
//!
//! The clock contract (`docs/contracts/clock/README.md` "On the computer") adds:
//! * R3: every 60 s while linked the computer's clocks are observed, and TIME_SET is sent at once
//!   when the zone differs from the last one sent or the wall clock jumped against the monotonic
//!   clock ([`resync::decide`]); nothing while unlinked;
//! * R4: acknowledgers for the keyboard-wide keys `clock.h12` and `power.unlinked_off_s`
//!   (settings-device seam, [`ack`]): the keyboard owns them; their reports are answered ok.
//!
//! Every TIME_SET the device answers `{}` stamps [`TimeFeature::last_sync_ms`]
//! (`status.service.last_time_sync_ms`, kept across link loss; `docs/contracts/gaps1/README.md` "Rows 29
//! and 30") and clears the problem `time.sync_refused`; an ERR answer sets it with the device's message
//! (`docs/contracts/lifecycle/README.md` "Problem ids"), until the next answer `{}` or the end of the
//! session.

pub mod ack;
pub mod clock;
pub mod resync;
pub mod timesync;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::service::{ActionKind, ProblemAction, Severity};
use m80_ipc::api::{self, method};
use m80_link::{LinkError, LinkInfo};
use m80_proto::chan::control::TimeSet;
use m80_proto::msg::ErrorCode;
use serde_json::{json, Value};
use tokio::task::JoinHandle;

use crate::error::ServiceError;
use crate::feature::{rpc_err, to_json, BoxFuture, ConfigSection, Feature, FeatureInit, RpcResult};
use crate::features::lifecycle::{problems, NewProblem, ProblemSink};
use crate::features::settings_device;
use crate::service::ServiceHandle;
use clock::{HostClock, HostClockSource, SystemClock};
use resync::{Reading, Zone};

/// The problem this feature reports.
pub const SYNC_REFUSED: &str = "time.sync_refused";

/// Owner-facing texts (English; the design's "Problem wording", apostrophes U+2019).
pub mod texts {
    /// `time.sync_refused`'s title.
    pub const SYNC_REFUSED_TITLE: &str = "The keyboard did not accept the time";
    /// `time.sync_refused`'s action label (`call` `time.sync`).
    pub const TRY_AGAIN: &str = "Try again";
}

/// `time.sync_refused` for the device's ERR `code` `msg`: "The keyboard answered: <code>: <msg>."
/// (the message without a full stop of its own).
pub fn sync_refused_problem(code: ErrorCode, msg: &str) -> NewProblem {
    let msg = msg.trim().trim_end_matches('.');
    let answer = if msg.is_empty() {
        code.to_string()
    } else {
        format!("{code}: {msg}")
    };
    NewProblem {
        id: SYNC_REFUSED,
        severity: Severity::Warning,
        title: texts::SYNC_REFUSED_TITLE.into(),
        detail: format!("The keyboard answered: {answer}."),
        action: Some(ProblemAction {
            kind: ActionKind::Call,
            target: method::TIME_SYNC.into(),
            params: Some(json!({})),
            label: texts::TRY_AGAIN.into(),
        }),
    }
}

fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `[time]` is a core-typed section of [`crate::Config`] (kept for API stability).
pub const CONFIG: Option<ConfigSection> = None;

/// Builds the feature (the host clock from [`HostClockSource`] if a test inserted one).
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let clock = init
        .extensions
        .take::<HostClockSource>()
        .map_or_else(|| Arc::new(SystemClock::new()) as Arc<dyn HostClock>, |c| c.0);
    Arc::new(TimeFeature::new(clock))
}

/// R3's memory for the current session.
#[derive(Debug, Default)]
struct Resync {
    /// The zone of the last TIME_SET sent.
    last_sent: Option<Zone>,
    /// The previous observation (a check, or a TIME_SET sent).
    prev: Option<Reading>,
}

/// The time feature.
#[derive(Debug)]
pub struct TimeFeature {
    /// The computer's clocks.
    clock: Arc<dyn HostClock>,
    /// Periodic re-sync and R3's checks for the current device session.
    timer: Mutex<Option<JoinHandle<()>>>,
    /// R3's memory, reset at every link and unlink.
    resync: Mutex<Resync>,
    /// The wall clock when a TIME_SET was last answered `{}` (None: not in this service run).
    last_sync_ms: Mutex<Option<u64>>,
    /// The `time.sync_refused` sink (claimed at start).
    problems: OnceLock<Arc<dyn ProblemSink>>,
}

impl Default for TimeFeature {
    fn default() -> TimeFeature {
        TimeFeature::new(Arc::new(SystemClock::new()))
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl TimeFeature {
    /// A feature reading `clock`.
    pub fn new(clock: Arc<dyn HostClock>) -> TimeFeature {
        TimeFeature {
            clock,
            timer: Mutex::new(None),
            resync: Mutex::new(Resync::default()),
            last_sync_ms: Mutex::new(None),
            problems: OnceLock::new(),
        }
    }

    /// When the device last answered a TIME_SET `{}` in this service run (`status`).
    pub fn last_sync_ms(&self) -> Option<u64> {
        *lock(&self.last_sync_ms)
    }

    /// One reading of the computer's clocks: the TIME_SET payload now and the monotonic clock.
    fn read(&self) -> (TimeSet, Reading) {
        let t = self.clock.now();
        let r = Reading {
            wall_ms: t.unix_ms,
            mono_ms: self.clock.mono_ms(),
        };
        (t, r)
    }

    /// The payload of a TIME_SET about to be sent, noted as the last one sent (its zone) and as
    /// the latest observation (R3).
    fn payload(&self) -> TimeSet {
        let (t, r) = self.read();
        let mut s = lock(&self.resync);
        s.last_sent = Some(Zone {
            tz_min: t.tz_min,
            tz: t.tz.clone(),
        });
        s.prev = Some(r);
        t
    }

    /// R3: one observation; true when a TIME_SET is due now.
    fn check(&self) -> bool {
        let (t, now) = self.read();
        let zone = Zone {
            tz_min: t.tz_min,
            tz: t.tz,
        };
        let mut s = lock(&self.resync);
        let why = resync::decide(s.last_sent.as_ref(), s.prev, now, &zone);
        s.prev = Some(now);
        drop(s);
        match why {
            Some(why) => {
                tracing::info!(why = why.as_str(), "the computer's clock or zone changed: TIME_SET");
                true
            }
            None => false,
        }
    }

    /// `time.sync`: sends TIME_SET now.
    pub async fn sync(&self, h: &ServiceHandle) -> Result<api::TimeSyncResult, ServiceError> {
        h.linked()?;
        self.send(h, self.payload()).await
    }

    /// Sends the TIME_SET `t` and records the answer.
    async fn send(&self, h: &ServiceHandle, t: TimeSet) -> Result<api::TimeSyncResult, ServiceError> {
        let (session, info) = h.linked()?;
        match session.call(&t).await {
            Ok(_) => {
                *lock(&self.last_sync_ms) = Some(wall_ms());
                if let Some(p) = self.problems.get() {
                    p.clear(SYNC_REFUSED);
                }
            }
            Err(e) => {
                if let LinkError::Remote { code, msg } = &e {
                    // Only for the session in progress: the problem ends with the session.
                    let current = h.link().state().linked().map(|i| i.generation);
                    if let (Some(p), true) = (self.problems.get(), current == Some(info.generation)) {
                        p.set(sync_refused_problem(*code, msg));
                    }
                }
                return Err(e.into());
            }
        }
        tracing::debug!(unix_ms = t.unix_ms, tz_min = t.tz_min, tz = ?t.tz, "time synced");
        Ok(api::TimeSyncResult {
            unix_ms: t.unix_ms,
            tz_min: t.tz_min,
            tz: t.tz,
        })
    }

    /// Starts a TIME_SET now, without waiting for its answer; the payload is taken (and noted as
    /// sent) at once, so a check right after it compares with it.
    fn spawn_sync(&self, h: &ServiceHandle) {
        let t = self.payload();
        let h = h.clone();
        tokio::spawn(async move {
            if let Err(e) = h.feature_ref::<TimeFeature>().send(&h, t).await {
                tracing::warn!(error = %e, "TIME_SET failed");
            }
        });
    }
}

impl Feature for TimeFeature {
    fn name(&self) -> &'static str {
        "time"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        match problems(&h).register("time", &[SYNC_REFUSED]) {
            Ok(sink) => {
                let _ = self.problems.set(sink);
            }
            Err(e) => tracing::warn!(error = %e, "time: a refused TIME_SET is not reported as a problem"),
        }
        match settings_device::device_settings(&h) {
            Some(d) => {
                for a in ack::acknowledgers() {
                    if let Err(e) = d.register(a) {
                        tracing::warn!(error = %e, "time: keyboard-wide key not acknowledged");
                    }
                }
            }
            None => tracing::info!(
                "time: no settings_device feature; keyboard-wide keys are not acknowledged"
            ),
        }
        None
    }

    fn on_linked(&self, h: &ServiceHandle, _info: &Arc<LinkInfo>) {
        // TIME_SET now (R1), then every sync_interval_secs (R2) and whenever a check every 60 s
        // finds the zone changed or the wall clock jumped (R3), for as long as this session lasts.
        *lock(&self.resync) = Resync::default();
        self.spawn_sync(h);
        let every = Duration::from_secs(h.config().time.sync_interval_secs);
        let hh = h.clone();
        let shutdown = h.shutdown_token();
        let timer = tokio::spawn(async move {
            let now = tokio::time::Instant::now();
            let (mut next_sync, mut next_check) = (now + every, now + resync::CHECK_EVERY);
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep_until(next_sync) => {
                        next_sync = tokio::time::Instant::now() + every;
                        hh.feature_ref::<TimeFeature>().spawn_sync(&hh);
                    }
                    _ = tokio::time::sleep_until(next_check) => {
                        next_check = tokio::time::Instant::now() + resync::CHECK_EVERY;
                        let f = hh.feature_ref::<TimeFeature>();
                        if f.check() {
                            f.spawn_sync(&hh);
                        }
                    }
                }
            }
        });
        if let Some(old) = lock(&self.timer).replace(timer) {
            old.abort();
        }
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        if let Some(t) = lock(&self.timer).take() {
            t.abort();
        }
        *lock(&self.resync) = Resync::default();
        if let Some(p) = self.problems.get() {
            p.clear(SYNC_REFUSED);
        }
    }

    fn methods(&self) -> &'static [&'static str] {
        &[method::TIME_SYNC]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        _method: &'a str,
        _params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move { to_json(self.sync(h).await.map_err(rpc_err)?) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_problem_per_the_wording() {
        let p = sync_refused_problem(ErrorCode::BadPayload, "tz_min out of range");
        assert_eq!((p.id, p.severity), (SYNC_REFUSED, Severity::Warning));
        assert_eq!(p.title, "The keyboard did not accept the time");
        assert_eq!(p.detail, "The keyboard answered: bad payload (2): tz_min out of range.");
        let a = p.action.unwrap();
        assert_eq!(
            (a.kind, a.target.as_str(), a.params, a.label.as_str()),
            (ActionKind::Call, "time.sync", Some(json!({})), "Try again")
        );
        // no doubled full stop, no empty message
        assert_eq!(
            sync_refused_problem(ErrorCode::Busy, "try later.").detail,
            "The keyboard answered: busy (3): try later."
        );
        assert_eq!(
            sync_refused_problem(ErrorCode::Internal, "").detail,
            "The keyboard answered: internal (7)."
        );
    }
}
