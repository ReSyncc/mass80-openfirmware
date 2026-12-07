//! A source a test drives ([`FakeSound`]), injected as `InjectedSource(Arc<FakeSound>)` through
//! `ServiceOptions::extensions` (`docs/contracts/sound/README.md` "Which source runs"). The test keeps
//! a clone of the `Arc` and changes what the computer reports through it; while started, every change
//! is reported at once (a change once, never repeated unchanged). Requests follow the macOS rules
//! ([`apply_rules`]) on its in-memory state, are recorded, wait the configured (real-time) delay and
//! may be refused with a configured error; the new snapshot is reported like a change.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;

use super::source::{
    apply_rules, Capability, Input, Level, Output, Request, Snapshot, SoundSource, SourceError,
    SourceEvent, Transport,
};

#[derive(Debug)]
struct State {
    events: Option<UnboundedSender<SourceEvent>>,
    capability: Capability,
    snapshot: Snapshot,
    /// Started but holding back its first snapshot (a source that reports late).
    holding: bool,
    hold_next_start: bool,
    reported: Option<Snapshot>,
    starts: u32,
    stops: u32,
    reads: u32,
    applied: Vec<Request>,
    delay: Duration,
    error: Option<SourceError>,
    /// Requests' levels land on this grid (a computer that quantises, e.g. 37 → 38).
    quantum: Option<f32>,
}

impl State {
    fn report(&mut self) {
        let Some(tx) = &self.events else {
            return;
        };
        if self.holding || self.capability.level != Level::Full {
            return;
        }
        if self.reported.as_ref() != Some(&self.snapshot) {
            self.reported = Some(self.snapshot.clone());
            let _ = tx.send(SourceEvent::Changed(self.snapshot.clone()));
        }
    }
}

/// The test's source.
#[derive(Debug)]
pub struct FakeSound(Mutex<State>);

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The fixtures' computer: built-in speakers at 50 %, the microphone idle (`fixtures/fake_source.json`,
/// `ipc_sound_get.json`).
pub fn speakers() -> Snapshot {
    Snapshot {
        output: Some(Output {
            name: "MacBook Pro Speakers".into(),
            transport: Transport::BuiltIn,
            volume: Some(0.5),
            volume_settable: true,
            muted: Some(false),
            mute_settable: true,
        }),
        input: Some(Input {
            name: "MacBook Pro Microphone".into(),
            muted: Some(false),
            mute_settable: true,
        }),
        mic_in_use: Some(false),
    }
}

/// An HDMI display's output (no volume, no mute) with the built-in microphone
/// (`ipc_sound_get_hdmi.json`).
pub fn hdmi() -> Snapshot {
    Snapshot {
        output: Some(Output {
            name: "LG HDR 4K".into(),
            transport: Transport::Hdmi,
            volume: None,
            volume_settable: false,
            muted: None,
            mute_settable: false,
        }),
        ..speakers()
    }
}

impl FakeSound {
    /// A full source reporting `snapshot`.
    pub fn new(snapshot: Snapshot) -> Arc<FakeSound> {
        Arc::new(FakeSound(Mutex::new(State {
            events: None,
            capability: Capability::full(),
            snapshot,
            holding: false,
            hold_next_start: false,
            reported: None,
            starts: 0,
            stops: 0,
            reads: 0,
            applied: Vec::new(),
            delay: Duration::ZERO,
            error: None,
            quantum: None,
        })))
    }

    /// The computer's sound changes (reported at once while started).
    pub fn set(&self, snapshot: Snapshot) {
        let mut s = lock(&self.0);
        s.snapshot = snapshot;
        s.report();
    }

    /// Changes the current snapshot in place.
    pub fn update(&self, f: impl FnOnce(&mut Snapshot)) {
        let mut s = lock(&self.0);
        f(&mut s.snapshot);
        s.report();
    }

    /// What it reports now.
    pub fn snapshot(&self) -> Snapshot {
        lock(&self.0).snapshot.clone()
    }

    /// The capability changes (reported at once while started).
    pub fn set_capability(&self, c: Capability) {
        let mut s = lock(&self.0);
        s.capability = c.clone();
        if let Some(tx) = &s.events {
            let _ = tx.send(SourceEvent::Capability(c));
        }
        s.reported = None;
        s.report();
    }

    /// The next start holds its first snapshot back until [`FakeSound::release`].
    pub fn hold_next_start(&self) {
        lock(&self.0).hold_next_start = true;
    }

    /// Reports the held first snapshot.
    pub fn release(&self) {
        let mut s = lock(&self.0);
        s.holding = false;
        s.report();
    }

    /// Requests take this long (real time) before they are applied.
    pub fn set_delay(&self, d: Duration) {
        lock(&self.0).delay = d;
    }

    /// Requests fail with this error (None: they are applied).
    pub fn set_error(&self, e: Option<SourceError>) {
        lock(&self.0).error = e;
    }

    /// Requested levels land on multiples of `q` (e.g. 1/16: 37 → 0.375 → 38).
    pub fn set_quantum(&self, q: Option<f32>) {
        lock(&self.0).quantum = q;
    }

    /// Times started.
    pub fn starts(&self) -> u32 {
        lock(&self.0).starts
    }

    /// Times stopped (a running source).
    pub fn stops(&self) -> u32 {
        lock(&self.0).stops
    }

    /// Whether it runs.
    pub fn running(&self) -> bool {
        lock(&self.0).events.is_some()
    }

    /// Calls of `read`.
    pub fn reads(&self) -> u32 {
        lock(&self.0).reads
    }

    /// The requests that reached it, in order.
    pub fn applied(&self) -> Vec<Request> {
        lock(&self.0).applied.clone()
    }
}

impl SoundSource for FakeSound {
    fn start(&self, events: UnboundedSender<SourceEvent>) -> Result<(), SourceError> {
        let mut s = lock(&self.0);
        s.starts += 1;
        let _ = events.send(SourceEvent::Capability(s.capability.clone()));
        s.events = Some(events);
        s.reported = None;
        s.holding = std::mem::take(&mut s.hold_next_start);
        s.report();
        Ok(())
    }

    fn stop(&self) {
        let mut s = lock(&self.0);
        if s.events.take().is_some() {
            s.stops += 1;
        }
        s.holding = false;
    }

    fn read(&self) -> Result<Snapshot, SourceError> {
        let mut s = lock(&self.0);
        s.reads += 1;
        if s.capability.level != Level::Full {
            return Err(SourceError::Unsupported);
        }
        Ok(s.snapshot.clone())
    }

    fn apply(&self, req: Request) -> Result<Snapshot, SourceError> {
        let delay = {
            let mut s = lock(&self.0);
            s.applied.push(req);
            s.delay
        };
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        let mut s = lock(&self.0);
        if let Some(e) = s.error.clone() {
            return Err(e);
        }
        if s.capability.level != Level::Full {
            return Err(SourceError::Unsupported);
        }
        let mut next = apply_rules(&s.snapshot, req)?;
        if let (Request::Volume(_), Some(q), Some(o)) = (req, s.quantum, next.output.as_mut()) {
            o.volume = o.volume.map(|v| (v / q).round() * q);
        }
        s.snapshot = next.clone();
        s.report();
        Ok(next)
    }
}
