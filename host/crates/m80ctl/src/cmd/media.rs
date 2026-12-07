//! `m80ctl media get | command previous|play_pause|next | artwork cover|background OUT.png
//! [--size N]` (`host/docs/ipc/media.md`), one-to-one onto the `media.*` methods. The media on/off is
//! `m80ctl home set --media on|off`.

use std::path::{Path, PathBuf};

use m80_ipc::api::media::{method, ArtworkResult, Media};
use serde_json::{json, Map, Value};

use super::{err, print_json, Ctx};

/// The `media` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Now playing on the keyboard's Home: state, transport test, artwork.
    Media {
        #[command(subcommand)]
        cmd: MediaCmd,
    },
}

/// `m80ctl media` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum MediaCmd {
    /// What plays, the capability, the form the keyboard gets and why.
    Get,
    /// Send one transport command, as the keyboard's buttons do.
    Command {
        /// previous | play_pause | next.
        cmd: String,
    },
    /// Write the current track's processed cover or background as a PNG.
    Artwork {
        /// cover | background.
        kind: String,
        /// The PNG to write.
        out: PathBuf,
        /// Its side in pixels (16..480, default the image's own: 84 or 480).
        #[arg(long)]
        size: Option<u32>,
    },
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let t = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    for c in t.chunks(4) {
        let v: Vec<u8> = c.iter().map(|&b| val(b)).collect::<Option<_>>()?;
        let n = v
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &x)| n | (u32::from(x) << (18 - 6 * i)));
        out.extend_from_slice(&n.to_be_bytes()[1..v.len()]);
    }
    Some(out)
}

/// An absolute path for a file that may not exist yet.
fn absolute_new(p: &Path) -> Result<PathBuf, String> {
    if p.is_absolute() {
        return Ok(p.to_path_buf());
    }
    std::env::current_dir()
        .map(|d| d.join(p))
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// One line for people.
fn describe(m: &Media) -> String {
    let mut s = format!("media: {}", if m.enabled { "on" } else { "off" });
    let c = &m.capability;
    s.push_str(&format!("\ncapability: {} ({})", c.level, c.source));
    if let Some(msg) = &c.message {
        s.push_str(&format!(" — {msg}"));
    }
    s.push_str(&format!("\nform: {}", m.form));
    if let Some(w) = &m.why {
        s.push_str(&format!(" ({w})"));
    }
    match &m.now {
        Some(n) => {
            let app = n.app.as_deref().or(n.app_id.as_deref()).unwrap_or("?");
            let state = match n.playing {
                Some(true) => "playing",
                Some(false) => "paused",
                None => "?",
            };
            s.push_str(&format!("\nnow: {app}, {state}"));
            if let Some(t) = &n.title {
                s.push_str(&format!(": {t}"));
                if let Some(a) = &n.artist {
                    s.push_str(&format!(" — {a}"));
                }
            }
            if let Some(can) = &n.can {
                s.push_str(&format!("\nbuttons: {}", can.join(", ")));
            }
        }
        None => s.push_str("\nnow: nothing"),
    }
    match &m.device {
        Some(d) => s.push_str(&format!("\nkeyboard: {} (track {})", d.form, d.track)),
        None => s.push_str("\nkeyboard: —"),
    }
    s
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Media { cmd } = self;
        let c = &ctx.client;
        match cmd {
            MediaCmd::Get => {
                let m: Media = c.call(method::MEDIA_GET, &json!({})).await.map_err(err)?;
                if ctx.json {
                    print_json(&m);
                } else {
                    println!("{}", describe(&m));
                }
            }
            MediaCmd::Command { cmd } => {
                let r: Value = c
                    .call(method::MEDIA_COMMAND, &json!({ "cmd": cmd }))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("{cmd}: sent");
                }
            }
            MediaCmd::Artwork { kind, out, size } => {
                let mut p = Map::new();
                p.insert("kind".into(), Value::String(kind));
                if let Some(n) = size {
                    p.insert("size".into(), json!(n));
                }
                let r: ArtworkResult = c.call(method::MEDIA_ARTWORK, &p).await.map_err(err)?;
                let png = b64_decode(&r.png_base64).ok_or("the service sent an unreadable image")?;
                let out = absolute_new(&out)?;
                std::fs::write(&out, &png).map_err(|e| format!("{}: {e}", out.display()))?;
                if ctx.json {
                    print_json(&json!({ "w": r.w, "h": r.h, "path": out.display().to_string() }));
                } else {
                    println!("{} x {} written to {}", r.w, r.h, out.display());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_the_fixture() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/media/fixtures/ipc_media_get.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let m: Media = serde_json::from_value(v["result"].clone()).unwrap();
        let text = describe(&m);
        assert!(text.contains("form: full"), "{text}");
        assert!(text.contains("now: Music, playing: Weightless — Marconi Union"), "{text}");
        assert!(text.contains("keyboard: full (track 7)"), "{text}");
        assert_eq!(b64_decode("Zm9vYmE=").unwrap(), b"fooba");
    }
}
