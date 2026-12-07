//! The file-driven fake source (`docs/contracts/media/README.md` "Fake source"): `[media] source =
//! "fake"` with `fake_file`, for the cross-stack tests (never a product setting).
//!
//! The file holds `{"capability": {"level", "reason"} | absent, "now": {…} | null}`. `now` is a
//! [`NowPlaying`] as JSON: `app_id`, `playing`, `title`, `artist`, `album`, `metadata` (default
//! true), `timeline` `{"duration_ms", "position_ms", "at_unix_ms", "rate"}` (or the IPC's flat
//! `duration_ms`, `position_ms`, `at_ms`, `rate`; a missing time is the moment the file was read, a
//! missing rate 1.0 while playing, else 0), `artwork_path` (text | null: the artwork's bytes, its id
//! their SHA-256) and `can` (`["previous" | "play_pause" | "next"]` | null; absent or null: the fake
//! cannot tell). The source re-reads the file when its modification time (or length) changes,
//! checked every 200 ms, and the artwork when that file's does. Every command it receives is appended
//! as one line `{"cmd": "next", "t_ms": <unix ms>}` to `<fake_file>.commands`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::source::{
    reason, wall_ms, Artwork, Can, Capability, Command, Level, MediaSource, NowPlaying,
    SourceError, SourceEvent, Timeline,
};

/// How often the file's modification time is checked.
pub const POLL: Duration = Duration::from_millis(200);

/// `(modification time, length)` of a file, None while it is missing.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn known_reason(r: &str) -> Option<&'static str> {
    [
        reason::HELPER_DENIED,
        reason::HELPER_FAILED,
        reason::HELPER_OFF,
        reason::NO_MEDIA_REMOTE,
        reason::GSMTC_FAILED,
        reason::NOT_SUPPORTED,
        reason::SOURCE_NONE,
    ]
    .into_iter()
    .find(|k| *k == r)
}

/// The capability of a fake file (absent: `full`).
pub fn parse_capability(v: &Value) -> Capability {
    let Some(c) = v.get("capability").filter(|c| c.is_object()) else {
        return Capability::full();
    };
    let level = match c.get("level").and_then(Value::as_str) {
        Some("transport") => Level::Transport,
        Some("unavailable") => Level::Unavailable,
        _ => Level::Full,
    };
    let reason = c.get("reason").and_then(Value::as_str).and_then(known_reason);
    Capability {
        level,
        reason,
        message: reason.map(|r| super::source::message_for(r).to_string()),
    }
}

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_owned)
}

/// The session of a fake file; `art` reads the artwork at a path, `read_ms` stands in for a
/// missing time.
pub fn parse_now(
    v: &Value,
    art: impl Fn(&Path) -> Option<Artwork>,
    read_ms: u64,
) -> Option<NowPlaying> {
    let n = v.get("now").filter(|n| n.is_object())?;
    let playing = n.get("playing").and_then(Value::as_bool);
    let tl = n.get("timeline").filter(|t| t.is_object()).unwrap_or(n);
    let timeline = tl
        .get("duration_ms")
        .and_then(Value::as_u64)
        .filter(|d| *d > 0)
        .map(|d| Timeline {
            duration_ms: d,
            position_ms: tl
                .get("position_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(d),
            at_unix_ms: tl
                .get("at_unix_ms")
                .or_else(|| tl.get("at_ms"))
                .and_then(Value::as_u64)
                .unwrap_or(read_ms),
            rate: tl
                .get("rate")
                .and_then(Value::as_f64)
                .unwrap_or(if playing == Some(true) { 1.0 } else { 0.0 }),
        });
    let can = n.get("can").and_then(Value::as_array).map(|a| {
        let names: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
        Can::from_names(&names)
    });
    Some(NowPlaying {
        app_id: text(n, "app_id"),
        playing,
        title: text(n, "title"),
        artist: text(n, "artist"),
        album: text(n, "album"),
        timeline,
        artwork: n
            .get("artwork_path")
            .and_then(Value::as_str)
            .and_then(|p| art(Path::new(p))),
        metadata: n.get("metadata").and_then(Value::as_bool).unwrap_or(true),
        can,
    })
}

/// The artwork at `p`: its bytes, their SHA-256 as the id, the MIME type from the extension.
pub fn read_artwork(p: &Path) -> Option<Artwork> {
    let bytes = std::fs::read(p).ok().filter(|b| !b.is_empty())?;
    let id = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mime = match p
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => Some("image/png".to_string()),
        Some("jpg" | "jpeg") => Some("image/jpeg".to_string()),
        _ => None,
    };
    Some(Artwork {
        id,
        mime,
        bytes: bytes.into(),
    })
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// The fake source.
pub struct FakeFileSource {
    file: PathBuf,
    running: Mutex<Option<Running>>,
}

impl std::fmt::Debug for FakeFileSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeFileSource")
            .field("file", &self.file)
            .finish()
    }
}

impl FakeFileSource {
    /// Reads `file` once started.
    pub fn new(file: impl Into<PathBuf>) -> FakeFileSource {
        FakeFileSource {
            file: file.into(),
            running: Mutex::new(None),
        }
    }

    /// `<fake_file>.commands`.
    pub fn commands_file(&self) -> PathBuf {
        let mut s = self.file.clone().into_os_string();
        s.push(".commands");
        PathBuf::from(s)
    }
}

fn watch(
    file: &Path,
    stop: &AtomicBool,
    events: &tokio::sync::mpsc::UnboundedSender<SourceEvent>,
) {
    let mut seen: Option<(Stamp, Stamp)> = None;
    let mut last_cap: Option<Capability> = None;
    let mut last_now: Option<Option<NowPlaying>> = None;
    let mut art_path: Option<PathBuf> = None;
    while !stop.load(Ordering::SeqCst) {
        let stamps = (stamp(file), art_path.as_deref().and_then(stamp));
        if seen.as_ref() != Some(&stamps) {
            seen = Some(stamps);
            let v = std::fs::read_to_string(file)
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok());
            match v {
                Some(v) => {
                    art_path = v
                        .get("now")
                        .and_then(|n| n.get("artwork_path"))
                        .and_then(Value::as_str)
                        .map(PathBuf::from);
                    // the artwork file's own stamp, so a change of the picture alone is seen
                    if let Some(s) = seen.as_mut() {
                        s.1 = art_path.as_deref().and_then(stamp);
                    }
                    let cap = parse_capability(&v);
                    if last_cap.as_ref() != Some(&cap) {
                        last_cap = Some(cap.clone());
                        let _ = events.send(SourceEvent::Capability(cap));
                    }
                    let now = parse_now(&v, read_artwork, wall_ms());
                    if last_now.as_ref() != Some(&now) {
                        last_now = Some(now.clone());
                        let _ = events.send(SourceEvent::Changed(now));
                    }
                }
                None if last_cap.is_none() => {
                    // nothing readable yet: a full source with nothing playing
                    last_cap = Some(Capability::full());
                    let _ = events.send(SourceEvent::Capability(Capability::full()));
                    last_now = Some(None);
                    let _ = events.send(SourceEvent::Changed(None));
                }
                None => tracing::warn!(file = %file.display(), "media: the fake file is not readable JSON"),
            }
        }
        std::thread::sleep(POLL);
    }
}

impl MediaSource for FakeFileSource {
    fn start(
        &self,
        events: tokio::sync::mpsc::UnboundedSender<SourceEvent>,
    ) -> Result<(), SourceError> {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let (file, s2) = (self.file.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("media-fake".into())
            .spawn(move || watch(&file, &s2, &events))
            .map_err(|e| SourceError::Refused(e.to_string()))?;
        *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { stop, thread });
        Ok(())
    }

    fn stop(&self) {
        let r = self.running.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = r {
            r.stop.store(true, Ordering::SeqCst);
            let _ = r.thread.join();
        }
    }

    fn send(&self, cmd: Command) -> Result<(), SourceError> {
        let line = serde_json::json!({"cmd": cmd.as_str(), "t_ms": wall_ms()}).to_string();
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.commands_file())
            .and_then(|mut f| writeln!(f, "{line}"))
            .map_err(|e| SourceError::Refused(e.to_string()))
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

    #[test]
    fn parses_the_documented_shape() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("a.png");
        std::fs::write(&png, b"\x89PNG fake").unwrap();
        let v = json!({
            "capability": {"level": "transport", "reason": "helper_denied"},
            "now": {
                "app_id": "com.apple.Music", "playing": true, "title": "Weightless",
                "timeline": {"duration_ms": 480000, "position_ms": 61000, "at_unix_ms": 5, "rate": 1.0},
                "artwork_path": png.to_str().unwrap(), "can": ["play_pause"]
            }
        });
        let c = parse_capability(&v);
        assert_eq!((c.level, c.reason), (Level::Transport, Some("helper_denied")));
        let n = parse_now(&v, read_artwork, 9).unwrap();
        assert_eq!(n.timeline.unwrap().position_ms, 61000);
        assert_eq!(n.timeline.unwrap().at_unix_ms, 5);
        assert_eq!(n.can.unwrap().names(), ["play_pause"]);
        let a = n.artwork.unwrap();
        assert_eq!((a.id.len(), a.mime.as_deref()), (64, Some("image/png")));
        assert!(n.metadata);
        // flat IPC-style keys, no capability, no can, paused
        let v = json!({"now": {"title": "x", "playing": false, "duration_ms": 1000, "position_ms": 5000}});
        assert_eq!(parse_capability(&v), Capability::full());
        let n = parse_now(&v, read_artwork, 42).unwrap();
        let t = n.timeline.unwrap();
        assert_eq!((t.position_ms, t.at_unix_ms, t.rate), (1000, 42, 0.0));
        assert_eq!(n.can, None);
        assert_eq!(parse_now(&json!({"now": null}), read_artwork, 0), None);
    }

    #[test]
    fn re_reads_on_change_and_records_commands() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("fake.json");
        std::fs::write(&file, r#"{"now": {"title": "A", "playing": true}}"#).unwrap();
        let src = FakeFileSource::new(&file);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        src.start(tx).unwrap();
        let next = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<SourceEvent>| {
            let t0 = std::time::Instant::now();
            loop {
                if let Ok(e) = rx.try_recv() {
                    return e;
                }
                assert!(t0.elapsed() < Duration::from_secs(30), "no event");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        assert_eq!(next(&mut rx), SourceEvent::Capability(Capability::full()));
        let SourceEvent::Changed(Some(n)) = next(&mut rx) else {
            panic!()
        };
        assert_eq!(n.title.as_deref(), Some("A"));
        std::fs::write(&file, r#"{"now": null, "padding": "make the length differ"}"#).unwrap();
        assert_eq!(next(&mut rx), SourceEvent::Changed(None));
        src.send(Command::Next).unwrap();
        src.send(Command::PlayPause).unwrap();
        let lines = std::fs::read_to_string(src.commands_file()).unwrap();
        let cmds: Vec<String> = lines
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap()["cmd"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(cmds, ["next", "play_pause"]);
        src.stop();
        src.stop();
    }
}
