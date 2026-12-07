//! The catch at power-on (README "The route into the ROM downloader", route `catch`; `tools/hw/hw_catch.py`): the
//! person unplugs the keyboard and plugs it in, and the console (`303a:1001`) that the ROM brings up at every
//! power-on is opened and reset into the downloader the moment it appears, before m80fw takes USB away (≈1.1 s;
//! the reset reached it ≈216–218 ms after it appeared in `tools/hw`). Everything slow (the connection object, the
//! image checks, the journal) happens before; a lost race changes nothing and is retried on the person's word.
//!
//! [`Catch`] is the rule as a pure state machine over the port listing (no clock, no port: tests feed it listings
//! and instants); [`catch_once`] / [`catch_once_checked`] drive it with a [`super::ports::PortWorld`], a
//! [`super::Connector`] and a [`super::Clock`].
use super::ports::{check_console_serial, consoles, PortEntry};
use super::timeouts::{CATCH_POLL_MAX, PLUG_IN, UNPLUG, UNPLUG_POLL};
use super::{FlashError, Refusal, CONSOLE_VID_PID, KEYBOARD_VID, LINK_VID_PID};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What the catch reports while it runs (the job maps them to `waiting_for`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatchEvent {
    WaitingUnplug,
    Gone,
    WaitingPlug,
    Appeared { path: String },
    ResetSent { after_ms: u32 },
}
#[derive(Debug)]
pub enum CatchOutcome {
    Caught(Box<dyn super::Flasher>),
    LostRace,
    NeverAppeared,
    SyncFailed(String),
    TwoConsoles,
    Cancelled,
    StillPlugged,
}

impl CatchOutcome {
    /// The ipc.md reason kind: the `retry_reason` of a try that did not catch (`catch_lost_race`,
    /// `catch_never_appeared`, `catch_sync_failed`, `catch_still_plugged`), the refusal `two_consoles`, the result
    /// `cancelled`; None for `Caught`.
    pub fn reason_kind(&self) -> Option<&'static str> {
        match self {
            CatchOutcome::Caught(_) => None,
            CatchOutcome::LostRace => Some("catch_lost_race"),
            CatchOutcome::NeverAppeared => Some("catch_never_appeared"),
            CatchOutcome::SyncFailed(_) => Some("catch_sync_failed"),
            CatchOutcome::StillPlugged => Some("catch_still_plugged"),
            CatchOutcome::TwoConsoles => Some("two_consoles"),
            CatchOutcome::Cancelled => Some("cancelled"),
        }
    }
    /// Whether the job waits for "Try again" (`waiting_for` `retry`, no limit) after this try: a lost race, a console
    /// that never appeared, a failed sync, a keyboard still plugged in. Nothing was written in any of them.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            CatchOutcome::LostRace
                | CatchOutcome::NeverAppeared
                | CatchOutcome::SyncFailed(_)
                | CatchOutcome::StillPlugged
        )
    }
}

/// Where the catch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// "Unplug the keyboard": waiting for no `303a:*` port and no `4d57:*` device, polled every 100 ms, ≤ 120 s.
    Unplug,
    /// "Plug it in": polling at most every 20 ms for ≤ 60 s for the console.
    PlugIn,
}

/// What the driver does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// List the bus again at this instant (no later; at once if it has passed).
    PollAt(Instant),
    /// Open this console now (the path the listing just gave, once), reset it into the downloader and sync.
    Open(PortEntry),
    /// The try ended without opening anything.
    Ended(Ended),
}

/// A try that ended without opening a port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    StillPlugged,
    NeverAppeared,
    TwoConsoles,
    Cancelled,
    /// K5: the console that appeared has another MAC as its serial; it is not opened.
    ConsoleOther(Refusal),
}

/// The catch's rule as a state machine (README "The route", `catch`): feed it each listing with the instant it was
/// taken; it says when to look again, which console to open, or why the try ended.
/// * unplugged = no `303a:*` port and no `4d57:*` device; a listing that failed counts as "still plugged" (it cannot
///   tell); still plugged 120 s after the start → [`Ended::StillPlugged`];
/// * then the enumeration at most every 20 ms (the next poll is due 20 ms after the previous one began) for 60 s; a
///   listing that failed counts as "nothing yet"; the first listing with exactly one console → [`Step::Open`] of
///   that entry (unless K5 refuses its serial: [`Ended::ConsoleOther`]); two or more → [`Ended::TwoConsoles`];
///   nothing within 60 s → [`Ended::NeverAppeared`];
/// * a cancel at any step → [`Ended::Cancelled`].
#[derive(Debug, Clone)]
pub struct Catch {
    phase: Phase,
    since: Instant,
    started: bool,
    expected_mac: Option<String>,
}

/// Something of the keyboard is on the bus: a `303a:*` port or a `4d57:*` device.
pub fn plugged(listing: &[PortEntry]) -> bool {
    listing.iter().any(|e| {
        e.vid == Some(CONSOLE_VID_PID.0)
            || e.vid == Some(LINK_VID_PID.0)
            || e.vid == Some(KEYBOARD_VID)
    })
}

impl Catch {
    /// A try starting at `now`; with `expected_mac`, K5 is checked on the console before it is opened.
    pub fn new(now: Instant, expected_mac: Option<&str>) -> Catch {
        Catch {
            phase: Phase::Unplug,
            since: now,
            started: false,
            expected_mac: expected_mac.map(Into::into),
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// One look at the bus: `listing` taken at `now` (Err: the enumeration failed), `cancelled` whether the job was
    /// cancelled. The events of this step go to `events`.
    pub fn step(
        &mut self,
        now: Instant,
        listing: Result<&[PortEntry], &std::io::Error>,
        cancelled: bool,
        events: &mut dyn FnMut(CatchEvent),
    ) -> Step {
        if !self.started {
            self.started = true;
            events(CatchEvent::WaitingUnplug);
        }
        if cancelled {
            return Step::Ended(Ended::Cancelled);
        }
        match self.phase {
            Phase::Unplug => {
                let still = match listing {
                    Ok(l) => plugged(l),
                    Err(e) => {
                        tracing::warn!(error = %e, "m80-flash catch: the USB listing failed; counting it as still plugged");
                        true
                    }
                };
                if still {
                    if now.saturating_duration_since(self.since) >= UNPLUG {
                        return Step::Ended(Ended::StillPlugged);
                    }
                    return Step::PollAt(now + UNPLUG_POLL);
                }
                events(CatchEvent::Gone);
                events(CatchEvent::WaitingPlug);
                self.phase = Phase::PlugIn;
                self.since = now;
                Step::PollAt(now + CATCH_POLL_MAX)
            }
            Phase::PlugIn => {
                let empty: &[PortEntry] = &[];
                let l = listing.unwrap_or_else(|e| {
                    tracing::warn!(error = %e, "m80-flash catch: the USB listing failed; no console yet");
                    empty
                });
                match consoles(l).as_slice() {
                    [] => {
                        if now.saturating_duration_since(self.since) >= PLUG_IN {
                            Step::Ended(Ended::NeverAppeared)
                        } else {
                            Step::PollAt(now + CATCH_POLL_MAX)
                        }
                    }
                    [one] => {
                        if let Some(mac) = &self.expected_mac {
                            if let Err(r) = check_console_serial(one, mac) {
                                return Step::Ended(Ended::ConsoleOther(r));
                            }
                        }
                        events(CatchEvent::Appeared {
                            path: one.path.clone(),
                        });
                        Step::Open((*one).clone())
                    }
                    _ => Step::Ended(Ended::TwoConsoles),
                }
            }
        }
    }
}

/// One unplug / plug-in (hw_catch.Catcher.run without its refusals, which the job makes itself). K5 is not checked
/// (no expected MAC): the job uses [`catch_once_checked`].
pub fn catch_once(
    ports: &dyn super::ports::PortWorld,
    conn: &dyn super::Connector,
    clock: &dyn super::Clock,
    cancel: &AtomicBool,
    events: &mut dyn FnMut(CatchEvent),
) -> CatchOutcome {
    match catch_once_checked(ports, conn, clock, cancel, None, events) {
        Ok(o) => o,
        // K5 refuses only against an expected MAC, and none was given.
        Err(_) => CatchOutcome::Cancelled,
    }
}

/// [`catch_once`] with K5: when the console that appears has a MAC-shaped serial other than `expected_mac`, it is not
/// opened and the refusal (`console_other`) is returned (README K5: "a refusal opens nothing").
/// * the console is opened by the path the listing just gave, once; a failed open is a lost race (it was gone
///   before the reset), so is a connector's [`FlashError::Lost`] (the reset never reached it); any other connector
///   error came after the reset: `SyncFailed` (the chip may sit in the downloader or have started normally;
///   nothing was written);
/// * caught: [`CatchEvent::ResetSent`] with the milliseconds from the console's first sight to the reset.
pub fn catch_once_checked(
    ports: &dyn super::ports::PortWorld,
    conn: &dyn super::Connector,
    clock: &dyn super::Clock,
    cancel: &AtomicBool,
    expected_mac: Option<&str>,
    events: &mut dyn FnMut(CatchEvent),
) -> Result<CatchOutcome, Refusal> {
    let mut machine = Catch::new(clock.now(), expected_mac);
    loop {
        let t = clock.now();
        let cancelled = cancel.load(Ordering::SeqCst);
        let listing = if cancelled { Ok(vec![]) } else { ports.list() };
        match machine.step(t, listing.as_deref(), cancelled, events) {
            Step::PollAt(at) => {
                let now = clock.now();
                if at > now {
                    clock.sleep(at - now);
                }
            }
            Step::Open(entry) => return Ok(open_and_reset(ports, conn, clock, &entry, t, events)),
            Step::Ended(Ended::StillPlugged) => return Ok(CatchOutcome::StillPlugged),
            Step::Ended(Ended::NeverAppeared) => return Ok(CatchOutcome::NeverAppeared),
            Step::Ended(Ended::TwoConsoles) => return Ok(CatchOutcome::TwoConsoles),
            Step::Ended(Ended::Cancelled) => return Ok(CatchOutcome::Cancelled),
            Step::Ended(Ended::ConsoleOther(r)) => return Err(r),
        }
    }
}

fn open_and_reset(
    ports: &dyn super::ports::PortWorld,
    conn: &dyn super::Connector,
    clock: &dyn super::Clock,
    entry: &PortEntry,
    seen: Instant,
    events: &mut dyn FnMut(CatchEvent),
) -> CatchOutcome {
    let port = match ports.open_console(entry) {
        Ok(p) => p,
        Err(e) => {
            tracing::info!(path = %entry.path, error = %e, "m80-flash catch: lost the race (the console was gone before it opened)");
            return CatchOutcome::LostRace;
        }
    };
    match conn.connect_at(port) {
        Ok((flasher, reset_at)) => {
            let at = reset_at.unwrap_or_else(|| clock.now());
            let after = at.saturating_duration_since(seen);
            let after_ms = after.as_millis().min(u128::from(u32::MAX)) as u32;
            tracing::info!(path = %entry.path, after_ms, "m80-flash catch: caught; the reset reached the console");
            events(CatchEvent::ResetSent { after_ms });
            CatchOutcome::Caught(flasher)
        }
        Err(FlashError::Lost(d)) => {
            tracing::info!(path = %entry.path, detail = %d, "m80-flash catch: lost the race (the reset never reached the chip)");
            CatchOutcome::LostRace
        }
        Err(e) => {
            tracing::info!(path = %entry.path, error = %e, "m80-flash catch: the chip did not answer the sync");
            CatchOutcome::SyncFailed(e.to_string())
        }
    }
}

/// The longest wait between two polls of the plug-in phase (the rule's 20 ms), for tests and logs.
pub const POLL_MAX: Duration = CATCH_POLL_MAX;
