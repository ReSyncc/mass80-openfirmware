//! A source a test drives ([`ScriptedSource`]), injected as `Box<dyn MediaSource>` through
//! `ServiceOptions::extensions` (as power's `FakeIdle`). What it reports is set through its handle and
//! reported again at every start; while stopped, nothing reaches the service. Commands are recorded,
//! answered with the configured result after the configured (real-time) delay.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;

use super::source::{Capability, Command, MediaSource, NowPlaying, SourceError, SourceEvent};

#[derive(Debug)]
struct State {
    events: Option<UnboundedSender<SourceEvent>>,
    capability: Capability,
    now: Option<NowPlaying>,
    starts: u32,
    stops: u32,
    sent: Vec<Command>,
    delay: Duration,
    result: Result<(), SourceError>,
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The control handle of a [`ScriptedSource`].
#[derive(Debug, Clone)]
pub struct Scripted(Arc<Mutex<State>>);

/// The source half (moved into the service).
#[derive(Debug)]
pub struct ScriptedSource(Arc<Mutex<State>>);

impl Scripted {
    /// A source reporting `full` and nothing playing (to inject), and its handle.
    pub fn new() -> (Scripted, Box<dyn MediaSource>) {
        let s = Arc::new(Mutex::new(State {
            events: None,
            capability: Capability::full(),
            now: None,
            starts: 0,
            stops: 0,
            sent: Vec::new(),
            delay: Duration::ZERO,
            result: Ok(()),
        }));
        (Scripted(s.clone()), Box::new(ScriptedSource(s)))
    }
}

impl Scripted {
    /// The session changes (sent at once while running).
    pub fn set(&self, now: Option<NowPlaying>) {
        let mut s = lock(&self.0);
        s.now = now.clone();
        if let Some(tx) = &s.events {
            let _ = tx.send(SourceEvent::Changed(now));
        }
    }

    /// The capability changes.
    pub fn set_capability(&self, c: Capability) {
        let mut s = lock(&self.0);
        s.capability = c.clone();
        if let Some(tx) = &s.events {
            let _ = tx.send(SourceEvent::Capability(c));
        }
    }

    /// Commands take this long (real time) before they are answered.
    pub fn set_delay(&self, d: Duration) {
        lock(&self.0).delay = d;
    }

    /// What commands are answered with.
    pub fn set_result(&self, r: Result<(), SourceError>) {
        lock(&self.0).result = r;
    }

    /// Times started.
    pub fn starts(&self) -> u32 {
        lock(&self.0).starts
    }

    /// Times stopped.
    pub fn stops(&self) -> u32 {
        lock(&self.0).stops
    }

    /// Whether it runs (started and not stopped since).
    pub fn running(&self) -> bool {
        lock(&self.0).events.is_some()
    }

    /// The commands received.
    pub fn sent(&self) -> Vec<Command> {
        lock(&self.0).sent.clone()
    }
}

impl MediaSource for ScriptedSource {
    fn start(&self, events: UnboundedSender<SourceEvent>) -> Result<(), SourceError> {
        let mut s = lock(&self.0);
        s.starts += 1;
        let _ = events.send(SourceEvent::Capability(s.capability.clone()));
        let _ = events.send(SourceEvent::Changed(s.now.clone()));
        s.events = Some(events);
        Ok(())
    }

    fn stop(&self) {
        let mut s = lock(&self.0);
        if s.events.take().is_some() {
            s.stops += 1;
        }
    }

    fn send(&self, cmd: Command) -> Result<(), SourceError> {
        let (delay, result) = {
            let mut s = lock(&self.0);
            s.sent.push(cmd);
            (s.delay, s.result.clone())
        };
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        result
    }
}
