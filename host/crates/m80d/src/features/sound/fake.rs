//! The file-driven fake source (`docs/contracts/sound/README.md` "Fake source"): `[sound] source =
//! "fake"` with `fake_file`, for the cross-stack tests (never a product setting).
//!
//! The file (example `fixtures/fake_source.json`) holds `{"capability": {"level": "full" |
//! "unavailable", "reason": text | null} | absent (= full), "output": {…} | null, "input": {…} |
//! null, "mic_in_use": bool | null, "refuse": text | null, "delay_ms": uint}`; `output` is the
//! source's `Output` with the level as a scalar (`volume_settable` / `mute_settable` default to
//! whether the value is given), `input` its `Input`. The source re-reads the file when its
//! modification time (or length) changes, checked every 200 ms, and reports the snapshot. `apply`
//! follows the macOS rules ([`apply_rules`]) on the in-memory state, waits `delay_ms` first, fails
//! with `Refused(refuse)` when `refuse` is set, reports the new snapshot and appends one line
//! `{"req": "volume" | "mute" | "mic_mute", "value": uint | bool, "t_ms": <unix ms>}` to
//! `<fake_file>.requests` (every request that reaches it, refused ones too). It never rewrites the
//! file: a later change of the file wins, as a change on the computer would.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use super::source::{
    apply_rules, reason, Capability, Input, Level, Output, Request, Snapshot, SoundSource,
    SourceError, SourceEvent, Transport,
};

/// How often the file's modification time is checked.
pub const POLL: Duration = Duration::from_millis(200);

/// `(modification time, length)` of a file, None while it is missing.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What a fake file says.
#[derive(Debug, Clone, PartialEq)]
pub struct FakeFile {
    /// Its capability (absent: full).
    pub capability: Capability,
    /// The devices.
    pub snapshot: Snapshot,
    /// Requests fail with `Refused(refuse)`.
    pub refuse: Option<String>,
    /// Requests wait this long first.
    pub delay_ms: u64,
}

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_owned)
}

/// Parses a fake file's JSON.
pub fn parse(v: &Value) -> FakeFile {
    let capability = match v.get("capability").filter(|c| c.is_object()) {
        Some(c) if c.get("level").and_then(Value::as_str) == Some("unavailable") => {
            let r = c.get("reason").and_then(Value::as_str);
            Capability::unavailable(
                reason::ALL
                    .into_iter()
                    .find(|k| Some(*k) == r)
                    .unwrap_or(reason::NOT_SUPPORTED),
            )
        }
        _ => Capability::full(),
    };
    let output = v.get("output").filter(|o| o.is_object()).map(|o| {
        let volume = o.get("volume").and_then(Value::as_f64).map(|f| f as f32);
        let muted = o.get("muted").and_then(Value::as_bool);
        Output {
            name: text(o, "name").unwrap_or_default(),
            transport: Transport::parse(o.get("transport").and_then(Value::as_str).unwrap_or("")),
            volume,
            volume_settable: o
                .get("volume_settable")
                .and_then(Value::as_bool)
                .unwrap_or(volume.is_some()),
            muted,
            mute_settable: o
                .get("mute_settable")
                .and_then(Value::as_bool)
                .unwrap_or(muted.is_some()),
        }
    });
    let input = v.get("input").filter(|i| i.is_object()).map(|i| {
        let muted = i.get("muted").and_then(Value::as_bool);
        Input {
            name: text(i, "name").unwrap_or_default(),
            muted,
            mute_settable: i
                .get("mute_settable")
                .and_then(Value::as_bool)
                .unwrap_or(muted.is_some()),
        }
    });
    FakeFile {
        capability,
        snapshot: Snapshot {
            output,
            input,
            mic_in_use: v.get("mic_in_use").and_then(Value::as_bool),
        },
        refuse: text(v, "refuse"),
        delay_ms: v.get("delay_ms").and_then(Value::as_u64).unwrap_or(0),
    }
}

/// The in-memory state the file and the requests change.
#[derive(Debug)]
struct State {
    seen: Option<Stamp>,
    now: FakeFile,
    events: Option<UnboundedSender<SourceEvent>>,
    reported_cap: Option<Capability>,
    reported: Option<Snapshot>,
}

impl State {
    /// Re-reads the file if it changed since the last read (the first read of a missing or
    /// unreadable file gives a full source with no devices; a later one keeps what was there).
    fn refresh(&mut self, file: &Path) {
        let st = stamp(file);
        if self.seen.as_ref() == Some(&st) {
            return;
        }
        let first = self.seen.is_none();
        self.seen = Some(st);
        let v = std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok());
        match v {
            Some(v) => self.now = parse(&v),
            None if first => {}
            None => tracing::warn!(file = %file.display(), "sound: the fake file is not readable JSON"),
        }
    }

    /// Sends what changed since the last report (while started).
    fn report(&mut self) {
        let Some(tx) = &self.events else {
            return;
        };
        if self.reported_cap.as_ref() != Some(&self.now.capability) {
            self.reported_cap = Some(self.now.capability.clone());
            let _ = tx.send(SourceEvent::Capability(self.now.capability.clone()));
        }
        if self.now.capability.level == Level::Full
            && self.reported.as_ref() != Some(&self.now.snapshot)
        {
            self.reported = Some(self.now.snapshot.clone());
            let _ = tx.send(SourceEvent::Changed(self.now.snapshot.clone()));
        }
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// The fake source.
pub struct FakeFileSource {
    file: PathBuf,
    state: Arc<Mutex<State>>,
    running: Mutex<Option<Running>>,
}

impl std::fmt::Debug for FakeFileSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeFileSource")
            .field("file", &self.file)
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakeFileSource {
    /// Reads `file` once started (or at the first `read`).
    pub fn new(file: impl Into<PathBuf>) -> FakeFileSource {
        FakeFileSource {
            file: file.into(),
            state: Arc::new(Mutex::new(State {
                seen: None,
                now: FakeFile {
                    capability: Capability::full(),
                    snapshot: Snapshot::default(),
                    refuse: None,
                    delay_ms: 0,
                },
                events: None,
                reported_cap: None,
                reported: None,
            })),
            running: Mutex::new(None),
        }
    }

    /// `<fake_file>.requests`.
    pub fn requests_file(&self) -> PathBuf {
        let mut s = self.file.clone().into_os_string();
        s.push(".requests");
        PathBuf::from(s)
    }

    fn record(&self, req: Request) {
        let value = match req {
            Request::Volume(p) => Value::from(p),
            Request::Mute(m) | Request::MicMute(m) => Value::from(m),
        };
        let line = serde_json::json!({"req": req.as_str(), "value": value, "t_ms": wall_ms()});
        if let Err(e) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.requests_file())
            .and_then(|mut f| writeln!(f, "{line}"))
        {
            tracing::warn!(error = %e, "sound: the fake source could not record a request");
        }
    }
}

fn watch(file: &Path, state: &Mutex<State>, stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        {
            let mut st = lock(state);
            st.refresh(file);
            st.report();
        }
        std::thread::sleep(POLL);
    }
}

impl SoundSource for FakeFileSource {
    fn start(&self, events: UnboundedSender<SourceEvent>) -> Result<(), SourceError> {
        self.stop();
        {
            let mut st = lock(&self.state);
            st.events = Some(events);
            st.reported_cap = None;
            st.reported = None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (file, state, s2) = (self.file.clone(), self.state.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("sound-fake".into())
            .spawn(move || watch(&file, &state, &s2))
            .map_err(|e| SourceError::Refused(e.to_string()))?;
        *lock(&self.running) = Some(Running { stop, thread });
        Ok(())
    }

    fn stop(&self) {
        let r = lock(&self.running).take();
        if let Some(r) = r {
            r.stop.store(true, Ordering::SeqCst);
            let _ = r.thread.join();
        }
        lock(&self.state).events = None;
    }

    fn read(&self) -> Result<Snapshot, SourceError> {
        let mut st = lock(&self.state);
        st.refresh(&self.file);
        if st.now.capability.level != Level::Full {
            return Err(SourceError::Unsupported);
        }
        Ok(st.now.snapshot.clone())
    }

    fn apply(&self, req: Request) -> Result<Snapshot, SourceError> {
        let (delay, unavailable) = {
            let mut st = lock(&self.state);
            st.refresh(&self.file);
            (st.now.delay_ms, st.now.capability.level != Level::Full)
        };
        if unavailable {
            return Err(SourceError::Unsupported);
        }
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        self.record(req);
        let mut st = lock(&self.state);
        st.refresh(&self.file);
        if let Some(r) = st.now.refuse.clone() {
            return Err(SourceError::Refused(r));
        }
        let next = apply_rules(&st.now.snapshot, req)?;
        st.now.snapshot = next.clone();
        st.report();
        Ok(next)
    }
}

impl Drop for FakeFileSource {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/sound/fixtures/fake_source.json");
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn parses_the_documented_shape() {
        let f = parse(&fixture());
        assert_eq!(f.capability, Capability::full());
        let o = f.snapshot.output.as_ref().unwrap();
        assert_eq!(o.name, "MacBook Pro Speakers");
        assert_eq!(o.transport, Transport::BuiltIn);
        assert_eq!((o.volume, o.volume_settable), (Some(0.5), true));
        assert_eq!((o.muted, o.mute_settable), (Some(false), true));
        let i = f.snapshot.input.as_ref().unwrap();
        assert_eq!((i.muted, i.mute_settable), (Some(false), true));
        assert_eq!(f.snapshot.mic_in_use, Some(false));
        assert_eq!((f.refuse, f.delay_ms), (None, 0));
        let f = parse(&json!({
            "capability": {"level": "unavailable", "reason": "coreaudio_failed"},
            "output": {"name": "LG", "transport": "hdmi", "volume": null, "muted": null},
            "input": null, "refuse": "busy", "delay_ms": 300
        }));
        assert_eq!(f.capability, Capability::unavailable("coreaudio_failed"));
        let o = f.snapshot.output.unwrap();
        assert!(!o.volume_settable && !o.mute_settable);
        assert_eq!(f.snapshot.input, None);
        assert_eq!(f.snapshot.mic_in_use, None);
        assert_eq!((f.refuse.as_deref(), f.delay_ms), (Some("busy"), 300));
        let f = parse(&json!({"capability": {"level": "unavailable", "reason": "magic"}}));
        assert_eq!(f.capability.reason, Some("not_supported"));
    }

    fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<SourceEvent>) -> SourceEvent {
        let t0 = std::time::Instant::now();
        loop {
            if let Ok(e) = rx.try_recv() {
                return e;
            }
            assert!(t0.elapsed() < Duration::from_secs(30), "no event");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Real time: the source's thread polls its file every 200 ms.
    #[test]
    fn re_reads_on_change_applies_and_records_requests() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("fake.json");
        std::fs::write(&file, fixture().to_string()).unwrap();
        let src = FakeFileSource::new(&file);
        // a read while stopped
        let s = src.read().unwrap();
        assert_eq!(s.output.as_ref().unwrap().volume, Some(0.5));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        src.start(tx).unwrap();
        assert_eq!(next(&mut rx), SourceEvent::Capability(Capability::full()));
        assert_eq!(next(&mut rx), SourceEvent::Changed(s.clone()));
        // a request: the macOS rules, reported, recorded
        let after = src.apply(Request::Volume(80)).unwrap();
        assert_eq!(after.output.as_ref().unwrap().volume, Some(0.8));
        assert_eq!(next(&mut rx), SourceEvent::Changed(after.clone()));
        assert_eq!(
            src.apply(Request::MicMute(true)).unwrap().input.unwrap().muted,
            Some(true)
        );
        let _ = next(&mut rx);
        // the file changes: it wins
        let mut v = fixture();
        v["output"]["muted"] = json!(true);
        v["refuse"] = json!("busy");
        std::fs::write(&file, v.to_string()).unwrap();
        let SourceEvent::Changed(s2) = next(&mut rx) else {
            panic!()
        };
        assert_eq!(s2.output.as_ref().unwrap().muted, Some(true));
        assert_eq!(s2.output.as_ref().unwrap().volume, Some(0.5));
        assert_eq!(
            src.apply(Request::Mute(false)),
            Err(SourceError::Refused("busy".into()))
        );
        let lines: Vec<Value> = std::fs::read_to_string(src.requests_file())
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let got: Vec<(String, Value)> = lines
            .iter()
            .map(|l| (l["req"].as_str().unwrap().to_owned(), l["value"].clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("volume".to_string(), json!(80)),
                ("mic_mute".to_string(), json!(true)),
                ("mute".to_string(), json!(false)),
            ]
        );
        assert!(lines.iter().all(|l| l["t_ms"].as_u64().unwrap() > 1_600_000_000_000));
        src.stop();
        src.stop();
        // unavailable: nothing to read or set
        std::fs::write(
            &file,
            json!({"capability": {"level": "unavailable", "reason": "source_none"}, "pad": 1}).to_string(),
        )
        .unwrap();
        assert_eq!(src.read(), Err(SourceError::Unsupported));
        assert_eq!(src.apply(Request::Mute(true)), Err(SourceError::Unsupported));
    }
}
