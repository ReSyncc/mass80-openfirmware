//! `m80ctl deck get | set FILE | actions | icons Q [--limit N] | preview SRC SIZE OUT.png |
//! test ACTION.json [--button ID] | log [--limit N] | log-clear` (`host/docs/ipc/deck.md`), one-to-one
//! onto the `deck.*` methods (Quick Actions).

use std::path::{Path, PathBuf};

use m80_ipc::api::deck::{
    method, DeckActions, DeckGet, DeckSetResult, IconsPreviewResult, IconsSearchResult, LogResult,
    TestResult,
};
use serde_json::{json, Map, Value};

use super::{err, print_json, Ctx};

/// The `deck` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Quick Actions: the buttons on the keyboard's screen and what they run on this computer.
    Deck {
        #[command(subcommand)]
        cmd: DeckCmd,
    },
}

/// `m80ctl deck` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum DeckCmd {
    /// This computer's configuration and whether the keyboard has it.
    Get,
    /// Replace the whole configuration with a file holding {"pages": [...]}.
    Set {
        /// The JSON file.
        file: PathBuf,
    },
    /// The action types (built-in, then plugin types).
    Actions,
    /// Search the icon library.
    Icons {
        /// Words to look for ("" for the suggested icons).
        q: String,
        /// At most this many (1-200, default 48).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Write a PNG preview of an icon source (lib:<id>, img:<sha256> or an image path).
    Preview {
        /// The source.
        src: String,
        /// The side in pixels (8-152).
        size: u32,
        /// The PNG file to write.
        out: PathBuf,
    },
    /// Run an action once, now, on this computer (a file holding {"type", "params"}).
    Test {
        /// The JSON file with the action.
        action: PathBuf,
        /// The stored button whose action this is (clears its imported mark).
        #[arg(long)]
        button: Option<String>,
    },
    /// The run log, newest first.
    Log {
        /// At most this many (1-500, default 200).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Clear the run log.
    LogClear,
}

fn read_json(p: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
}

/// Standard base64 (the preview's PNG).
fn b64_decode(text: &str) -> Option<Vec<u8>> {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let t = text.trim_end_matches('=');
    if t.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    for chunk in t.as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= (A.iter().position(|&x| x == c)? as u32) << (18 - 6 * i);
        }
        out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..chunk.len() - 1]);
    }
    Some(out)
}

fn print_pages(g: &DeckGet) {
    println!(
        "rev {}  delivery: {}{}",
        g.rev,
        g.delivery.state,
        g.delivery
            .message
            .as_deref()
            .map(|m| format!(" ({m})"))
            .unwrap_or_default()
    );
    for p in &g.pages {
        println!("page {} \"{}\" {} x {}", p.id, p.name, p.cols, p.rows);
        for b in &p.buttons {
            let what = match (&b.action, &b.target) {
                (Some(a), _) => a.kind.clone(),
                (None, Some(t)) => format!("-> {t}"),
                (None, None) => "-".into(),
            };
            println!(
                "  ({}, {}) {:<32} {:<7} {:<24} {}{}",
                b.x,
                b.y,
                b.id,
                b.kind,
                b.label,
                what,
                if b.imported { "  [imported]" } else { "" }
            );
        }
    }
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Deck { cmd } = self;
        let c = &ctx.client;
        match cmd {
            DeckCmd::Get => {
                let g: DeckGet = c.call(method::DECK_GET, &json!({})).await.map_err(err)?;
                if ctx.json {
                    print_json(&g);
                } else {
                    print_pages(&g);
                }
            }
            DeckCmd::Set { file } => {
                let v = read_json(&file)?;
                let r: DeckSetResult = c.call(method::DECK_SET, &v).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    let n: usize = r.pages.iter().map(|p| p.buttons.len()).sum();
                    println!("stored rev {} ({} pages, {n} buttons)", r.rev, r.pages.len());
                }
            }
            DeckCmd::Actions => {
                let r: DeckActions = c
                    .call(method::DECK_ACTIONS, &json!({}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    for t in r.types {
                        println!(
                            "{:<24} {:<28} {}",
                            t.id,
                            t.name,
                            t.plugin.unwrap_or_else(|| "built-in".into())
                        );
                    }
                }
            }
            DeckCmd::Icons { q, limit } => {
                let mut p = Map::new();
                p.insert("q".into(), Value::String(q));
                if let Some(l) = limit {
                    p.insert("limit".into(), json!(l));
                }
                let r: IconsSearchResult = c
                    .call(method::DECK_ICONS_SEARCH, &p)
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    for i in &r.icons {
                        println!("{:<40} {}", i.id, i.name);
                    }
                    println!("{} of {} icons match", r.matches, r.total);
                }
            }
            DeckCmd::Preview { src, size, out } => {
                let r: IconsPreviewResult = c
                    .call(method::DECK_ICONS_PREVIEW, &json!({"src": src, "size": size}))
                    .await
                    .map_err(err)?;
                let png = b64_decode(&r.png_base64)
                    .ok_or_else(|| "the service sent a preview that is not base64".to_string())?;
                std::fs::write(&out, png).map_err(|e| format!("{}: {e}", out.display()))?;
                if ctx.json {
                    print_json(&json!({"path": out.display().to_string(), "tint": r.tint}));
                } else {
                    println!(
                        "{} ({})",
                        out.display(),
                        if r.tint { "glyph, tint it" } else { "image" }
                    );
                }
            }
            DeckCmd::Test { action, button } => {
                let mut p = Map::new();
                p.insert("action".into(), read_json(&action)?);
                if let Some(b) = button {
                    p.insert("button".into(), Value::String(b));
                }
                let r: TestResult = c.call(method::DECK_TEST, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    let ms = r.ms.map(|m| format!(" in {m} ms")).unwrap_or_default();
                    match r.result.as_str() {
                        "ok" if r.detail.is_empty() => println!("Finished{ms}"),
                        "ok" => println!("Started: {}", r.detail),
                        "refused" => println!("Refused: {}", r.detail),
                        _ => println!("Failed: {}{ms}", r.detail),
                    }
                    if !r.log.is_empty() {
                        print!("{}", r.log);
                    }
                }
            }
            DeckCmd::Log { limit } => {
                let p = match limit {
                    Some(l) => json!({ "limit": l }),
                    None => json!({}),
                };
                let r: LogResult = c.call(method::DECK_LOG, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    for e in r.entries {
                        let what = match e.result.as_str() {
                            "ok" => format!(
                                "Finished in {} ms",
                                e.ms.map_or("?".into(), |m| m.to_string())
                            ),
                            "refused" => format!("Refused: {}", e.detail),
                            _ => format!("Failed: {}", e.detail),
                        };
                        println!(
                            "{} {:<6} {:<24} {}",
                            e.t_ms,
                            e.source,
                            if e.label.is_empty() {
                                e.button.unwrap_or_else(|| "(test)".into())
                            } else {
                                e.label
                            },
                            what
                        );
                    }
                }
            }
            DeckCmd::LogClear => {
                let r: Value = c
                    .call(method::DECK_LOG_CLEAR, &json!({}))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("log cleared");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: Cmd,
    }

    #[test]
    fn the_subcommands_map_onto_the_methods() {
        let parse = |args: &[&str]| {
            let Cmd::Deck { cmd } = Cli::try_parse_from(args).unwrap().cmd;
            cmd
        };
        assert!(matches!(parse(&["m80ctl", "deck", "get"]), DeckCmd::Get));
        assert!(matches!(
            parse(&["m80ctl", "deck", "icons", "vol", "--limit", "15"]),
            DeckCmd::Icons { q, limit: Some(15) } if q == "vol"
        ));
        assert!(matches!(
            parse(&["m80ctl", "deck", "preview", "lib:lucide/play", "40", "/tmp/p.png"]),
            DeckCmd::Preview { size: 40, .. }
        ));
        assert!(matches!(
            parse(&["m80ctl", "deck", "test", "a.json", "--button", "term"]),
            DeckCmd::Test { button: Some(b), .. } if b == "term"
        ));
        assert!(matches!(parse(&["m80ctl", "deck", "log-clear"]), DeckCmd::LogClear));
        assert!(matches!(
            parse(&["m80ctl", "deck", "log", "--limit", "5"]),
            DeckCmd::Log { limit: Some(5) }
        ));
    }

    #[test]
    fn base64_of_a_png() {
        assert_eq!(b64_decode("iVBORw0KGgo=").unwrap(), b"\x89PNG\r\n\x1a\n");
        assert_eq!(b64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(b64_decode("Z"), None);
        assert_eq!(b64_decode("Zm9v!"), None);
    }
}
