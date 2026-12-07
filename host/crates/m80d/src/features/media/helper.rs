//! The macOS read helper's line protocol v1 (`docs/contracts/media/README.md` "The helper"; both
//! halves are media-host's; conformance `fixtures/helper_lines.json`): one JSON object per line,
//! unknown members and unknown `type`s ignored. [`Translator`] turns lines into [`Line`]s, keeping
//! the artwork bytes across lines (`artwork_b64` comes only when the bytes change).

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::b64;
use super::source::{Artwork, NowPlaying, Timeline};

/// What one line says.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// `{"type": "hello", "pid"}`: the helper runs.
    Hello {
        /// The helper's process id.
        pid: Option<u64>,
    },
    /// `{"type": "state", ...}`: the session.
    State(NowPlaying),
    /// `{"type": "none"}`: no now-playing app.
    None,
    /// `{"type": "error", "error"}`.
    Error(String),
    /// Not JSON, not protocol v1, or a type this side does not know.
    Ignored,
}

impl Line {
    /// The fixture's `kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            Line::Hello { .. } => "hello",
            Line::State(_) => "state",
            Line::None => "none",
            Line::Error(_) => "error",
            Line::Ignored => "ignored",
        }
    }
}

/// The artwork whose bytes were last delivered.
#[derive(Debug, Clone)]
struct Kept {
    /// The helper's id for it (None: it gave none).
    sys_id: Option<String>,
    len: u64,
    art: Artwork,
}

/// Lines → sessions.
#[derive(Debug, Default)]
pub struct Translator {
    kept: Option<Kept>,
}

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn uint(v: &Value, k: &str) -> Option<u64> {
    let x = v.get(k)?;
    x.as_u64().or_else(|| {
        x.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f.round() as u64)
    })
}

impl Translator {
    /// Translates one line; `now_ms` (service wall clock) stands in for a missing `at_unix_ms`.
    pub fn line(&mut self, line: &str, now_ms: u64) -> Line {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Line::Ignored;
        };
        if v.get("v").and_then(Value::as_u64) != Some(1) {
            return Line::Ignored;
        }
        match v.get("type").and_then(Value::as_str) {
            Some("hello") => Line::Hello {
                pid: v.get("pid").and_then(Value::as_u64),
            },
            Some("none") => Line::None,
            Some("error") => Line::Error(text(&v, "error").unwrap_or_default()),
            Some("state") => Line::State(self.state(&v, now_ms)),
            _ => Line::Ignored,
        }
    }

    fn state(&mut self, v: &Value, now_ms: u64) -> NowPlaying {
        let app = v.get("app").cloned().unwrap_or(Value::Null);
        // WebKit reports its GPU process; the parent app (Safari) is the one people know.
        let app_id = text(&app, "parent_bundle_id").or_else(|| text(&app, "bundle_id"));
        let playing = v.get("playing").and_then(Value::as_bool);
        let meta = v.get("artwork").filter(|a| a.is_object());
        if let (Some(meta), Some(bytes)) = (
            meta,
            v.get("artwork_b64")
                .and_then(Value::as_str)
                .and_then(b64::decode),
        ) {
            let sys_id = text(meta, "id");
            let id = sys_id.clone().unwrap_or_else(|| {
                Sha256::digest(&bytes)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect()
            });
            self.kept = Some(Kept {
                sys_id,
                len: bytes.len() as u64,
                art: Artwork {
                    id,
                    mime: text(meta, "mime"),
                    bytes: bytes.into(),
                },
            });
        }
        // The same id and length without bytes keeps the last bytes; an id without a length is
        // artwork announced but not delivered: none.
        let artwork = meta.and_then(|m| {
            let len = uint(m, "len")?;
            let k = self.kept.as_ref()?;
            (k.sys_id == text(m, "id") && k.len == len).then(|| k.art.clone())
        });
        let timeline = uint(v, "duration_ms").filter(|d| *d > 0).map(|d| Timeline {
            duration_ms: d,
            position_ms: uint(v, "elapsed_ms").unwrap_or(0).min(d),
            at_unix_ms: uint(v, "at_unix_ms").unwrap_or(now_ms),
            rate: v
                .get("rate")
                .and_then(Value::as_f64)
                .filter(|r| r.is_finite())
                .unwrap_or(if playing == Some(true) { 1.0 } else { 0.0 }),
        });
        NowPlaying {
            app_id,
            playing,
            title: text(v, "title"),
            artist: text(v, "artist"),
            album: text(v, "album"),
            timeline,
            artwork,
            metadata: true,
            // macOS cannot tell which commands the player supports (v1, open point 7)
            can: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn as_fixture(np: &NowPlaying) -> Value {
        let t = np.timeline;
        serde_json::json!({
            "app_id": np.app_id,
            "playing": np.playing,
            "title": np.title,
            "artist": np.artist,
            "album": np.album,
            "duration_ms": t.map(|t| t.duration_ms),
            "position_ms": t.map(|t| t.position_ms),
            "at_ms": t.map(|t| t.at_unix_ms),
            "rate": t.map(|t| t.rate),
            "artwork": np.artwork.as_ref().map(|a| serde_json::json!({
                "id": a.id, "mime": a.mime, "bytes": a.bytes.len(),
            })),
        })
    }

    #[test]
    fn helper_lines_fixture() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/media/fixtures/helper_lines.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let mut tr = Translator::default();
        let lines = v["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 8);
        for c in lines {
            let got = tr.line(c["line"].as_str().unwrap(), 1);
            assert_eq!(got.kind(), c["kind"].as_str().unwrap(), "{}", c["line"]);
            match &got {
                Line::State(np) => {
                    assert_eq!(as_fixture(np), c["now"], "{}", c["line"]);
                    assert!(np.metadata);
                    assert_eq!(np.can, None, "macOS never tells `can` in v1");
                }
                _ => assert_eq!(c["now"], Value::Null),
            }
        }
    }

    #[test]
    fn bytes_of_another_id_or_length_are_not_kept() {
        let mut tr = Translator::default();
        let first = r#"{"v":1,"type":"state","app":{"bundle_id":"x"},"playing":true,"title":"A","artwork":{"id":"a","len":3},"artwork_b64":"AAEC"}"#;
        let Line::State(np) = tr.line(first, 0) else {
            panic!()
        };
        assert_eq!(np.artwork.unwrap().bytes.as_ref(), [0, 1, 2]);
        let other = r#"{"v":1,"type":"state","app":{"bundle_id":"x"},"playing":true,"title":"A","artwork":{"id":"b","len":3}}"#;
        let Line::State(np) = tr.line(other, 0) else {
            panic!()
        };
        assert!(np.artwork.is_none());
        let longer = r#"{"v":1,"type":"state","app":{"bundle_id":"x"},"playing":true,"title":"A","artwork":{"id":"a","len":4}}"#;
        let Line::State(np) = tr.line(longer, 0) else {
            panic!()
        };
        assert!(np.artwork.is_none());
        // no id from the helper: the bytes' hash stands in
        let anon = r#"{"v":1,"type":"state","app":{"bundle_id":"x"},"playing":false,"title":"A","duration_ms":1000,"artwork":{"len":1},"artwork_b64":"AA=="}"#;
        let Line::State(np) = tr.line(anon, 77) else {
            panic!()
        };
        assert_eq!(np.artwork.unwrap().id.len(), 64);
        let t = np.timeline.unwrap();
        assert_eq!((t.position_ms, t.at_unix_ms, t.rate), (0, 77, 0.0));
        assert_eq!(tr.line(r#"{"v":2,"type":"none"}"#, 0), Line::Ignored);
    }
}
