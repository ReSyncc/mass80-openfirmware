//! Where the user's activity comes from: [`IdleSource`] (per platform) and a scriptable
//! [`FakeIdle`] for tests.
//!
//! A source answers [`IdleSource::sample`] — seconds since the last keyboard/mouse input, whether
//! the computer's displays are asleep, whether the session is locked — cheaply and without
//! blocking (no subprocesses), and may push [`SystemEvent`]s: suspend/resume, and "display or lock
//! state changed, sample now". [`SourceCaps`] says which pushes it makes, so the feature knows when
//! it can poll less (see `super::tracker::poll_after`).
//!
//! | platform | idle time | display asleep | locked | suspend/resume |
//! |---|---|---|---|---|
//! | macOS ([`macos`]) | CoreGraphics HID event source | `CGDisplayIsAsleep` (polled) | `CGSessionCopyCurrentDictionary` (polled) | IOKit `IORegisterForSystemPower` (pushed) |
//! | Windows ([`windows`], **untested**) | `GetLastInputInfo` | `GUID_CONSOLE_DISPLAY_STATE` (pushed) | WTS session notifications (pushed) | `WM_POWERBROADCAST` (pushed) |
//! | other | — (no source: the device runs on its own timers) | | | |
//!
//! `unsafe` FFI is confined to the one module per platform, behind safe wrappers.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

/// One reading of the user's activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IdleSample {
    /// Time since the last keyboard/mouse input.
    pub idle: Duration,
    /// Every display of the computer is asleep.
    pub display_asleep: bool,
    /// The session is locked (or another user is on the console).
    pub locked: bool,
}

/// What a source pushes as [`SystemEvent`]s (anything not pushed is polled).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceCaps {
    /// [`SystemEvent::Suspending`] / [`SystemEvent::Resumed`].
    pub suspend_events: bool,
    /// [`SystemEvent::Changed`] when the displays sleep or wake.
    pub display_events: bool,
    /// [`SystemEvent::Changed`] on lock / unlock.
    pub lock_events: bool,
}

/// Acknowledges a [`SystemEvent::Suspending`]: the system is allowed to sleep once the feature
/// has told the device (or when this is dropped). Sources wait for it with a short timeout.
pub struct SuspendAck(Option<Box<dyn FnOnce() + Send>>);

impl SuspendAck {
    /// An ack that runs `f` when acknowledged or dropped.
    pub fn new(f: impl FnOnce() + Send + 'static) -> SuspendAck {
        SuspendAck(Some(Box::new(f)))
    }

    /// Acknowledges.
    pub fn ack(mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

impl Drop for SuspendAck {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

impl fmt::Debug for SuspendAck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SuspendAck")
    }
}

/// Something the system told the source.
#[derive(Debug)]
pub enum SystemEvent {
    /// The system is about to sleep; acknowledge once the device knows.
    Suspending(SuspendAck),
    /// The system woke up.
    Resumed,
    /// Display or lock state changed: sample now.
    Changed,
}

/// A source of user-activity readings. See the [module docs](self).
pub trait IdleSource: Send + 'static {
    /// Short name for logs (`macos`, `windows`, `fake`).
    fn name(&self) -> &'static str;
    /// What the source pushes.
    fn caps(&self) -> SourceCaps;
    /// Current reading. Must be cheap and must not block.
    fn sample(&mut self) -> IdleSample;
    /// The event stream (taken once; `None` if the source has none).
    fn events(&mut self) -> Option<mpsc::UnboundedReceiver<SystemEvent>>;
}

/// The real source for this platform, or `None` where there is none (the device then runs on
/// its own timers).
#[cfg(target_os = "macos")]
pub fn platform() -> Option<Box<dyn IdleSource>> {
    Some(Box::new(macos::MacIdle::new()))
}

/// The real source for this platform (Windows: compiled, untested).
#[cfg(windows)]
pub fn platform() -> Option<Box<dyn IdleSource>> {
    Some(Box::new(windows::WinIdle::new()))
}

/// No idle source on this platform: the device runs on its own timers.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn platform() -> Option<Box<dyn IdleSource>> {
    None
}

// ---------------------------------------------------------------------------------------------
// fake

#[derive(Debug)]
struct FakeState {
    last_input: Instant,
    display_asleep: bool,
    locked: bool,
    samples: Vec<Instant>,
}

/// Test control of a fake source made by [`FakeIdle::new`]. Idle time follows the Tokio clock
/// (paused-time tests advance it).
#[derive(Debug, Clone)]
pub struct FakeIdle {
    state: Arc<Mutex<FakeState>>,
    events: mpsc::UnboundedSender<SystemEvent>,
    caps: SourceCaps,
}

struct FakeSource {
    state: Arc<Mutex<FakeState>>,
    events: Option<mpsc::UnboundedReceiver<SystemEvent>>,
    caps: SourceCaps,
}

fn lock(m: &Mutex<FakeState>) -> MutexGuard<'_, FakeState> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakeIdle {
    /// A fake source (to inject as `Box<dyn IdleSource>` through `ServiceOptions::extensions`) and
    /// its control handle. The user starts active (input now).
    pub fn new(caps: SourceCaps) -> (FakeIdle, Box<dyn IdleSource>) {
        let state = Arc::new(Mutex::new(FakeState {
            last_input: Instant::now(),
            display_asleep: false,
            locked: false,
            samples: vec![],
        }));
        let (tx, rx) = mpsc::unbounded_channel();
        (
            FakeIdle {
                state: state.clone(),
                events: tx,
                caps,
            },
            Box::new(FakeSource {
                state,
                events: Some(rx),
                caps,
            }),
        )
    }

    /// Keyboard/mouse input now.
    pub fn input(&self) {
        lock(&self.state).last_input = Instant::now();
    }

    /// The last input was `d` ago.
    pub fn set_idle(&self, d: Duration) {
        let now = Instant::now();
        lock(&self.state).last_input = now.checked_sub(d).unwrap_or(now);
    }

    /// The displays sleep / wake (pushes [`SystemEvent::Changed`] if the caps say so).
    pub fn set_display_asleep(&self, asleep: bool) {
        lock(&self.state).display_asleep = asleep;
        if self.caps.display_events {
            let _ = self.events.send(SystemEvent::Changed);
        }
    }

    /// The session locks / unlocks (pushes [`SystemEvent::Changed`] if the caps say so).
    pub fn set_locked(&self, locked: bool) {
        lock(&self.state).locked = locked;
        if self.caps.lock_events {
            let _ = self.events.send(SystemEvent::Changed);
        }
    }

    /// The system announces sleep; resolves when the feature acknowledges (as a real source
    /// waits before allowing sleep).
    pub async fn suspend(&self) {
        let (tx, rx) = oneshot::channel::<()>();
        let ack = SuspendAck::new(move || {
            let _ = tx.send(());
        });
        if self.events.send(SystemEvent::Suspending(ack)).is_ok() {
            let _ = rx.await;
        }
    }

    /// The system woke up.
    pub fn resume(&self) {
        let _ = self.events.send(SystemEvent::Resumed);
    }

    /// When the feature took samples so far.
    pub fn samples(&self) -> Vec<Instant> {
        lock(&self.state).samples.clone()
    }
}

impl IdleSource for FakeSource {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn caps(&self) -> SourceCaps {
        self.caps
    }

    fn sample(&mut self) -> IdleSample {
        let now = Instant::now();
        let mut s = lock(&self.state);
        s.samples.push(now);
        IdleSample {
            idle: now.saturating_duration_since(s.last_input),
            display_asleep: s.display_asleep,
            locked: s.locked,
        }
    }

    fn events(&mut self) -> Option<mpsc::UnboundedReceiver<SystemEvent>> {
        self.events.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn fake_idle_follows_the_clock() {
        let (f, mut src) = FakeIdle::new(SourceCaps::default());
        assert_eq!(src.name(), "fake");
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(src.sample().idle, Duration::from_secs(5));
        f.input();
        assert_eq!(src.sample().idle, Duration::ZERO);
        f.set_locked(true);
        f.set_display_asleep(true);
        let s = src.sample();
        assert!(s.locked && s.display_asleep);
        assert_eq!(f.samples().len(), 3);
        // no pushes without caps
        let mut ev = src.events().unwrap();
        assert!(ev.try_recv().is_err());
    }

    #[tokio::test]
    async fn suspend_waits_for_the_ack() {
        let (f, mut src) = FakeIdle::new(SourceCaps::default());
        let mut ev = src.events().unwrap();
        let t = tokio::spawn(async move { f.suspend().await });
        match ev.recv().await.unwrap() {
            SystemEvent::Suspending(ack) => {
                assert!(!t.is_finished());
                ack.ack();
            }
            other => panic!("{other:?}"),
        }
        t.await.unwrap();
    }
}
