//! What to tell the device about the user, and when to look again — pure logic, no I/O.
//!
//! Each sample is classified (first match): suspended → `suspending`; displays asleep →
//! `display_off`; locked → `locked`; idle ≥ the threshold (the policy's `dim_after_s`) → `idle`;
//! else `active`. The reported state changes by rank (`UserStateKind::rank`):
//!
//! * **wake fast** — a less-asleep state (e.g. the first input after idle → `active`) is
//!   reported at once;
//! * **sleep slow** — a more-asleep state is reported only once it has been seen in two samples
//!   at least [`DEBOUNCE`] apart, so a reading that flickers around the idle threshold (or a
//!   display that wakes for a moment) does not flap the device;
//! * suspend is reported immediately (the system is going down), and after a resume the fresh
//!   reading is reported whatever it is.
//!
//! Every report (change) is sent as USER_STATE; the current state is re-sent at least every
//! [`HEARTBEAT`]. [`poll_after`] keeps polling cheap: at most once per second while the user is
//! active or idle, less when the platform pushes display/lock changes, never while suspended.

use std::time::Duration;

use m80_proto::chan::power::{UserState, UserStateKind, HEARTBEAT_S};
use tokio::time::Instant;

use super::idle::{IdleSample, SourceCaps};

/// A more-asleep state must persist this long (two samples) before it is reported.
pub const DEBOUNCE: Duration = Duration::from_secs(1);
/// USER_STATE heartbeat.
pub const HEARTBEAT: Duration = Duration::from_secs(HEARTBEAT_S);
/// Poll period while the user's input must be noticed promptly.
pub const POLL: Duration = Duration::from_secs(1);

/// The USER_STATE decision state.
#[derive(Debug, Clone)]
pub struct Tracker {
    threshold: Duration,
    current: Option<UserStateKind>,
    pending: Option<(UserStateKind, Instant)>,
    suspended: bool,
    last: Option<(Instant, IdleSample)>,
    last_sent: Option<Instant>,
}

fn secs(d: Duration) -> u32 {
    d.as_secs().min(u64::from(u32::MAX)) as u32
}

impl Tracker {
    /// A tracker that calls the user idle after `threshold` without input.
    pub fn new(threshold: Duration) -> Tracker {
        Tracker {
            threshold,
            current: None,
            pending: None,
            suspended: false,
            last: None,
            last_sent: None,
        }
    }

    /// Changes the idle threshold (policy change); takes effect at the next sample.
    pub fn set_threshold(&mut self, threshold: Duration) {
        self.threshold = threshold;
    }

    /// The idle threshold.
    pub fn threshold(&self) -> Duration {
        self.threshold
    }

    /// Between a suspend and the following resume.
    pub fn suspended(&self) -> bool {
        self.suspended
    }

    /// The state a sample stands for.
    pub fn classify(&self, s: &IdleSample) -> UserStateKind {
        if self.suspended {
            UserStateKind::Suspending
        } else if s.display_asleep {
            UserStateKind::DisplayOff
        } else if s.locked {
            UserStateKind::Locked
        } else if s.idle >= self.threshold {
            UserStateKind::Idle
        } else {
            UserStateKind::Active
        }
    }

    fn commit(&mut self, state: UserStateKind) -> UserState {
        self.current = Some(state);
        self.pending = None;
        self.report().expect("committed")
    }

    /// Feeds a sample taken at `now`; returns the new state to report when it changed.
    pub fn observe(&mut self, now: Instant, s: IdleSample) -> Option<UserState> {
        self.last = Some((now, s));
        let raw = self.classify(&s);
        let Some(cur) = self.current else {
            return Some(self.commit(raw));
        };
        if raw == cur {
            self.pending = None;
            return None;
        }
        if raw.rank() < cur.rank() {
            return Some(self.commit(raw));
        }
        match self.pending {
            Some((p, since)) if p == raw => {
                if now.saturating_duration_since(since) >= DEBOUNCE {
                    Some(self.commit(raw))
                } else {
                    None
                }
            }
            _ => {
                self.pending = Some((raw, now));
                None
            }
        }
    }

    /// The system is about to sleep: report `suspending` now.
    pub fn suspend(&mut self, now: Instant) -> UserState {
        self.suspended = true;
        if let Some((at, s)) = self.last {
            // No sample while suspending: the idle time keeps running from the last one.
            let mut s = s;
            s.idle += now.saturating_duration_since(at);
            self.last = Some((now, s));
        }
        self.commit(UserStateKind::Suspending)
    }

    /// The system woke up: the fresh sample is reported whatever it is.
    pub fn resume(&mut self, now: Instant, s: IdleSample) -> UserState {
        self.suspended = false;
        self.last = Some((now, s));
        let raw = self.classify(&s);
        self.commit(raw)
    }

    /// The reported state with the idle time of the latest sample (None before the first).
    pub fn report(&self) -> Option<UserState> {
        let state = self.current?;
        let idle = self.last.map_or(Duration::ZERO, |(_, s)| s.idle);
        Some(UserState {
            state,
            idle_s: secs(idle),
        })
    }

    /// The latest sample and when it was taken.
    pub fn last_sample(&self) -> Option<(Instant, IdleSample)> {
        self.last
    }

    /// Records that USER_STATE went out at `now` (heartbeat base).
    pub fn sent(&mut self, now: Instant) {
        self.last_sent = Some(now);
    }

    /// Forgets the heartbeat base (no device: nothing to keep alive).
    pub fn unsent(&mut self) {
        self.last_sent = None;
    }

    /// When the next heartbeat is due (None before the first send).
    pub fn heartbeat_at(&self) -> Option<Instant> {
        self.last_sent.map(|t| t + HEARTBEAT)
    }

    /// When a debounced change is confirmed, if one is pending.
    pub fn confirm_at(&self) -> Option<Instant> {
        self.pending.map(|(_, since)| since + DEBOUNCE)
    }
}

/// How long after a sample at `now` the next one is needed (None: only on events/heartbeats).
///
/// * suspended → none;
/// * a change waiting for confirmation → at its confirmation time;
/// * `active` → when the idle threshold can be crossed at the earliest, if the source pushes
///   display and lock changes and no input is being watched for (`watch_input`, a sleep
///   override); otherwise every [`POLL`];
/// * `idle` → every [`POLL`] (the first input must be reported at once);
/// * `locked` / `display_off` → only on events and heartbeats when the source pushes display
///   and lock changes; otherwise every [`POLL`].
pub fn poll_after(t: &Tracker, caps: SourceCaps, watch_input: bool, now: Instant) -> Option<Instant> {
    if t.suspended {
        return None;
    }
    if let Some(c) = t.confirm_at() {
        return Some(c.max(now));
    }
    let pushes = caps.display_events && caps.lock_events;
    let (at, s) = t.last?;
    match t.current {
        Some(UserStateKind::Active) if pushes && !watch_input => {
            let left = t.threshold.saturating_sub(s.idle).max(POLL);
            Some(at + left)
        }
        Some(UserStateKind::Locked | UserStateKind::DisplayOff) if pushes && !watch_input => None,
        Some(UserStateKind::Suspending) => None,
        _ => Some(at + POLL),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle(s: u64) -> IdleSample {
        IdleSample {
            idle: Duration::from_secs(s),
            ..Default::default()
        }
    }

    fn st(t: Option<UserState>) -> Option<(UserStateKind, u32)> {
        t.map(|u| (u.state, u.idle_s))
    }

    #[tokio::test(start_paused = true)]
    async fn first_sample_reports_then_debounce_down_and_immediate_up() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut t = Tracker::new(s(120));
        assert_eq!(st(t.observe(t0, idle(3))), Some((UserStateKind::Active, 3)));
        assert_eq!(t.observe(t0 + s(1), idle(4)), None);
        // threshold crossed: pending, confirmed one second later
        assert_eq!(t.observe(t0 + s(117), idle(120)), None);
        assert_eq!(t.confirm_at(), Some(t0 + s(118)));
        assert_eq!(
            st(t.observe(t0 + s(118), idle(121))),
            Some((UserStateKind::Idle, 121))
        );
        // first input: at once
        assert_eq!(
            st(t.observe(t0 + s(119), idle(0))),
            Some((UserStateKind::Active, 0))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn flicker_at_the_threshold_is_not_reported() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut t = Tracker::new(s(60));
        t.observe(t0, idle(0));
        // idle for one sample, then input again: nothing sent
        assert_eq!(t.observe(t0 + s(60), idle(60)), None);
        assert_eq!(t.observe(t0 + s(60) + Duration::from_millis(500), idle(0)), None);
        assert_eq!(t.confirm_at(), None);
        // display asleep for a moment
        let asleep = IdleSample {
            display_asleep: true,
            ..idle(1)
        };
        assert_eq!(t.observe(t0 + s(62), asleep), None);
        assert_eq!(t.observe(t0 + s(63), idle(2)), None);
        assert_eq!(t.report().unwrap().state, UserStateKind::Active);
    }

    #[tokio::test(start_paused = true)]
    async fn ranks_suspend_and_resume() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut t = Tracker::new(s(60));
        let locked = IdleSample {
            locked: true,
            ..idle(5)
        };
        assert_eq!(st(t.observe(t0, locked)), Some((UserStateKind::Locked, 5)));
        let off = IdleSample {
            display_asleep: true,
            locked: true,
            ..idle(600)
        };
        assert_eq!(t.observe(t0 + s(1), off), None);
        assert_eq!(
            st(t.observe(t0 + s(2), off)),
            Some((UserStateKind::DisplayOff, 600))
        );
        // display wakes, still locked: less asleep → at once
        assert_eq!(
            st(t.observe(t0 + s(3), locked)),
            Some((UserStateKind::Locked, 5))
        );
        let u = t.suspend(t0 + s(10));
        assert_eq!((u.state, u.idle_s), (UserStateKind::Suspending, 12));
        assert!(t.suspended());
        // samples while suspended stay suspending
        assert_eq!(t.observe(t0 + s(11), idle(0)), None);
        let u = t.resume(t0 + s(100), idle(1));
        assert_eq!((u.state, u.idle_s), (UserStateKind::Active, 1));
        // a resume into the same state as before the suspend is still reported
        t.suspend(t0 + s(200));
        let u = t.resume(t0 + s(300), locked);
        assert_eq!(u.state, UserStateKind::Locked);
    }

    #[tokio::test(start_paused = true)]
    async fn polling_plan() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let none = SourceCaps::default();
        let push = SourceCaps {
            suspend_events: true,
            display_events: true,
            lock_events: true,
        };
        let mut t = Tracker::new(s(120));
        assert_eq!(poll_after(&t, none, false, t0), None, "no sample yet");
        t.observe(t0, idle(20));
        assert_eq!(poll_after(&t, none, false, t0), Some(t0 + s(1)));
        // with pushes, an active user is next looked at when the threshold can be crossed
        assert_eq!(poll_after(&t, push, false, t0), Some(t0 + s(100)));
        assert_eq!(poll_after(&t, push, true, t0), Some(t0 + s(1)));
        t.observe(t0 + s(100), idle(120));
        assert_eq!(poll_after(&t, push, false, t0 + s(100)), Some(t0 + s(101)));
        t.observe(t0 + s(101), idle(121));
        assert_eq!(poll_after(&t, push, false, t0 + s(101)), Some(t0 + s(102)));
        let locked = IdleSample {
            locked: true,
            ..idle(200)
        };
        t.observe(t0 + s(200), locked);
        t.observe(t0 + s(201), locked);
        assert_eq!(t.report().unwrap().state, UserStateKind::Locked);
        assert_eq!(poll_after(&t, push, false, t0 + s(201)), None);
        assert_eq!(poll_after(&t, none, false, t0 + s(201)), Some(t0 + s(202)));
        t.suspend(t0 + s(300));
        assert_eq!(poll_after(&t, none, false, t0 + s(300)), None);
    }

    #[tokio::test(start_paused = true)]
    async fn heartbeat_base() {
        let t0 = Instant::now();
        let mut t = Tracker::new(Duration::from_secs(60));
        assert_eq!(t.heartbeat_at(), None);
        t.sent(t0);
        assert_eq!(t.heartbeat_at(), Some(t0 + HEARTBEAT));
        t.unsent();
        assert_eq!(t.heartbeat_at(), None);
    }
}
