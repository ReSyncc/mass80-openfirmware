//! The state machine: the events, every allowed move (`fixtures/transitions.json`), the crash-loop count
//! and the actions offered per state (`fixtures/actions.json`).

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::types::{Action, Managed, ReasonKind, State};

/// What moves the state (the event names of `fixtures/transitions.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    /// The app started: `checking`.
    Boot,
    /// The handshake passed.
    ConnectedOk,
    /// A service answered with another `api_major`.
    ConnectedOtherApi,
    /// Not reachable at app start: the app starts the service itself.
    ConnectFailed,
    /// The app has no m80d.
    NoM80d,
    /// A start ended without a confirmed service.
    StartFailed,
    /// A start was not confirmed in time.
    ConfirmTimeout,
    /// The probe missed twice.
    ProbeMissedTwice,
    /// The probe answered again.
    ProbeOk,
    /// An unexpected end of the app's own service.
    LostOwn,
    /// The same, the end that reaches the crash-loop limit.
    LostOwnLimit,
    /// A service started outside the app ended unexpectedly.
    LostElsewhere,
    /// A normal stop the app did not ask for.
    LostStopped,
    /// The app's Stop finished.
    StopDone,
    /// Restart.
    RestartRequested,
    /// A `wrong_version` service went away.
    LostAny,
    /// Start.
    StartRequested,
    /// launchd retried a failing job and it failed again.
    EndedAgain,
    /// The same, the end that reaches the limit.
    EndedAgainLimit,
}

impl Event {
    /// The fixture's name.
    pub fn name(self) -> &'static str {
        match self {
            Event::Boot => "boot",
            Event::ConnectedOk => "connected_ok",
            Event::ConnectedOtherApi => "connected_other_api",
            Event::ConnectFailed => "connect_failed",
            Event::NoM80d => "no_m80d",
            Event::StartFailed => "start_failed",
            Event::ConfirmTimeout => "confirm_timeout",
            Event::ProbeMissedTwice => "probe_missed_twice",
            Event::ProbeOk => "probe_ok",
            Event::LostOwn => "lost_own",
            Event::LostOwnLimit => "lost_own_limit",
            Event::LostElsewhere => "lost_elsewhere",
            Event::LostStopped => "lost_stopped",
            Event::StopDone => "stop_done",
            Event::RestartRequested => "restart_requested",
            Event::LostAny => "lost_any",
            Event::StartRequested => "start_requested",
            Event::EndedAgain => "ended_again",
            Event::EndedAgainLimit => "ended_again_limit",
        }
    }

    /// Counted in the crash loop (README "Counted ends").
    pub fn counted(self) -> bool {
        matches!(
            self,
            Event::StartFailed
                | Event::ConfirmTimeout
                | Event::LostOwn
                | Event::LostOwnLimit
                | Event::EndedAgain
                | Event::EndedAgainLimit
        )
    }

    /// Resets the count: Start, and Restart (README "Counted ends": "Start and Restart reset the count";
    /// `ipc.md` `restarts.gave_up` "until Start or Restart").
    pub fn resets(self) -> bool {
        matches!(self, Event::StartRequested | Event::RestartRequested)
    }
}

/// Every allowed move: `(from, event, to)`, as `fixtures/transitions.json`.
pub const TRANSITIONS: &[(State, Event, State)] = {
    use Event as E;
    use State as S;
    &[
        (S::Checking, E::ConnectedOk, S::Running),
        (S::Checking, E::ConnectedOtherApi, S::WrongVersion),
        (S::Checking, E::ConnectFailed, S::Starting),
        (S::Checking, E::NoM80d, S::FailedToStart),
        (S::Starting, E::ConnectedOk, S::Running),
        (S::Starting, E::ConnectedOtherApi, S::WrongVersion),
        (S::Starting, E::StartFailed, S::FailedToStart),
        (S::Starting, E::ConfirmTimeout, S::FailedToStart),
        (S::Running, E::ProbeMissedTwice, S::NotResponding),
        (S::NotResponding, E::ProbeOk, S::Running),
        (S::Running, E::LostOwn, S::Restarting),
        (S::Running, E::LostOwnLimit, S::Crashed),
        (S::Running, E::LostElsewhere, S::Crashed),
        (S::Running, E::LostStopped, S::Stopped),
        (S::Running, E::StopDone, S::Stopped),
        (S::Running, E::RestartRequested, S::Restarting),
        (S::NotResponding, E::LostOwn, S::Restarting),
        (S::NotResponding, E::LostOwnLimit, S::Crashed),
        (S::NotResponding, E::LostElsewhere, S::Crashed),
        (S::NotResponding, E::LostStopped, S::Stopped),
        (S::NotResponding, E::StopDone, S::Stopped),
        (S::NotResponding, E::RestartRequested, S::Restarting),
        (S::Restarting, E::ConnectedOk, S::Running),
        (S::Restarting, E::ConnectedOtherApi, S::WrongVersion),
        (S::Restarting, E::StartFailed, S::FailedToStart),
        (S::Restarting, E::ConfirmTimeout, S::FailedToStart),
        (S::WrongVersion, E::RestartRequested, S::Restarting),
        (S::WrongVersion, E::LostAny, S::Checking),
        (S::Stopped, E::StartRequested, S::Starting),
        (S::FailedToStart, E::StartRequested, S::Starting),
        (S::Crashed, E::StartRequested, S::Starting),
        (S::Stopped, E::ConnectedOk, S::Running),
        (S::FailedToStart, E::ConnectedOk, S::Running),
        (S::Crashed, E::ConnectedOk, S::Running),
        (S::Stopped, E::ConnectedOtherApi, S::WrongVersion),
        (S::FailedToStart, E::ConnectedOtherApi, S::WrongVersion),
        (S::Crashed, E::ConnectedOtherApi, S::WrongVersion),
        (S::FailedToStart, E::EndedAgain, S::FailedToStart),
        (S::FailedToStart, E::EndedAgainLimit, S::FailedToStart),
    ]
};

/// Where `event` leads from `from`; None when the move is not allowed (`Boot` leads to `checking` from
/// anywhere).
pub fn next(from: State, event: Event) -> Option<State> {
    if event == Event::Boot {
        return Some(State::Checking);
    }
    TRANSITIONS
        .iter()
        .find(|(f, e, _)| *f == from && *e == event)
        .map(|(_, _, t)| *t)
}

/// The crash loop (README "Counted ends"): counted ends within `window`; `gave_up` once `limit` is
/// reached, until Start or Restart.
#[derive(Debug, Clone)]
pub struct CrashCounter {
    ends: VecDeque<Instant>,
    window: Duration,
    limit: u32,
    gave_up: bool,
}

impl CrashCounter {
    pub fn new(window: Duration, limit: u32) -> CrashCounter {
        CrashCounter {
            ends: VecDeque::new(),
            window,
            limit,
            gave_up: false,
        }
    }

    fn prune(&mut self, now: Instant) {
        while self
            .ends
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= self.window)
        {
            self.ends.pop_front();
        }
    }

    /// Counted ends in the window ending `now`.
    pub fn recent(&self, now: Instant) -> u32 {
        self.ends
            .iter()
            .filter(|t| now.saturating_duration_since(**t) < self.window)
            .count() as u32
    }

    /// Whether one more end at `now` reaches the limit (the `_limit` event).
    pub fn would_reach_limit(&self, now: Instant) -> bool {
        self.recent(now) + 1 >= self.limit
    }

    /// Counts an end at `now`; returns whether the limit is reached now.
    pub fn record(&mut self, now: Instant) -> bool {
        self.prune(now);
        self.ends.push_back(now);
        if self.ends.len() as u32 >= self.limit {
            self.gave_up = true;
        }
        self.gave_up
    }

    /// Start or Restart.
    pub fn reset(&mut self) {
        self.ends.clear();
        self.gave_up = false;
    }

    pub fn gave_up(&self) -> bool {
        self.gave_up
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn window(&self) -> Duration {
        self.window
    }
}

/// What the app offers (`fixtures/actions.json`): `log` when a log file exists, `config` when the
/// configuration file is known; nothing that changes the service while a stop runs.
pub fn actions(
    state: State,
    managed: Option<Managed>,
    reason: Option<ReasonKind>,
    log: bool,
    config: bool,
    stopping: bool,
) -> Vec<Action> {
    let own = managed.is_some_and(Managed::own);
    let mut a = Vec::new();
    if matches!(
        state,
        State::Stopped | State::FailedToStart | State::Crashed
    ) {
        a.push(Action::Start);
    }
    if matches!(state, State::Running | State::NotResponding) && own {
        a.push(Action::Restart);
        a.push(Action::Stop);
    }
    if state == State::WrongVersion && own {
        a.push(Action::Restart);
    }
    if state == State::FailedToStart && reason == Some(ReasonKind::ConfigInvalid) && config {
        a.push(Action::ShowConfig);
    }
    if !matches!(state, State::Checking | State::Starting | State::Restarting) {
        a.push(Action::CopyDetails);
        if log {
            a.push(Action::OpenLogs);
        }
    }
    if stopping {
        a.retain(|x| !matches!(x, Action::Start | Action::Restart | Action::Stop));
    }
    a.sort();
    a
}
