//! `m80ctl imaging get | inspect PATH | add PATH [--crop x,y,size] | add --starter ID | remove ID |
//! set [--ids a,b,…] [--rotate S] | image ID OUT.png [--size N]`, each editing command with
//! `[--scope S | --slot S]` (`host/docs/ipc/imaging.md`), one-to-one onto the `imaging.*` methods.

use std::path::{Path, PathBuf};

use m80_ipc::api::imaging::{method, AddResult, ImageResult, InspectResult, Wallpaper, Wallpapers};
use serde_json::{json, Map, Value};

use super::{absolute, err, print_json, Ctx};

/// The `imaging` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Wallpapers: list, inspect, add, remove, reorder, rotate, preview.
    Imaging {
        #[command(subcommand)]
        cmd: ImagingCmd,
    },
}

/// Where an edit goes: `--scope` switches the scope (theme and wallpapers) first, `--slot` edits a slot
/// without switching.
#[derive(Debug, clap::Args)]
pub struct Where {
    /// global | this_computer: make it active, then edit its slot.
    #[arg(long, conflicts_with = "slot")]
    scope: Option<String>,
    /// global | this_computer: edit that slot without switching the scope.
    #[arg(long)]
    slot: Option<String>,
}

/// `m80ctl imaging` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum ImagingCmd {
    /// The wallpapers of the active scope (or --slot) and the starters.
    Get {
        /// global | this_computer.
        #[arg(long)]
        slot: Option<String>,
    },
    /// A picture's size and preview (nothing is stored).
    Inspect {
        /// A PNG or JPEG.
        path: PathBuf,
    },
    /// Add a picture (processed into a wallpaper) or a starter to the list.
    Add {
        /// A PNG or JPEG.
        #[arg(required_unless_present = "starter", conflicts_with = "starter")]
        path: Option<PathBuf>,
        /// The square to use, in displayed pixels: x,y,size (default: the centred one).
        #[arg(long, value_parser = parse_crop)]
        crop: Option<(u32, u32, u32)>,
        /// A starter's id (contour, phase, orbit, tide, fold, lanes).
        #[arg(long)]
        starter: Option<String>,
        #[command(flatten)]
        at: Where,
    },
    /// Take a wallpaper out of the list.
    Remove {
        /// The wallpaper's id.
        id: String,
        #[command(flatten)]
        at: Where,
    },
    /// Replace the list (--ids '' for none), set the rotation, or (with --scope alone) switch scope.
    Set {
        /// Comma-separated ids in rotation order.
        #[arg(long)]
        ids: Option<String>,
        /// Seconds between wallpapers: 0 (off) or 60..604800.
        #[arg(long)]
        rotate: Option<u32>,
        #[command(flatten)]
        at: Where,
    },
    /// Write a wallpaper's device image as a PNG.
    Image {
        /// The wallpaper's id.
        id: String,
        /// The PNG to write.
        out: PathBuf,
        /// Its side in pixels (16..480, default 128).
        #[arg(long)]
        size: Option<u32>,
    },
}

fn parse_crop(s: &str) -> Result<(u32, u32, u32), String> {
    let v: Vec<u32> = s
        .split(',')
        .map(|p| p.trim().parse::<u32>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("{s:?}: expected x,y,size"))?;
    match v[..] {
        [x, y, size] => Ok((x, y, size)),
        _ => Err(format!("{s:?}: expected x,y,size")),
    }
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

impl Where {
    fn into_params(self, p: &mut Map<String, Value>) {
        if let Some(s) = self.scope {
            p.insert("scope".into(), Value::String(s));
        }
        if let Some(s) = self.slot {
            p.insert("slot".into(), Value::String(s));
        }
    }
}

fn line(w: &Wallpaper, first: bool) -> String {
    format!(
        "{} {:<16} {:<24} {}{}",
        if first { "*" } else { " " },
        w.id,
        w.name,
        if w.starter { "starter" } else { "picture" },
        if w.missing { ", file missing" } else { "" }
    )
}

fn print_state(s: &Wallpapers) {
    println!(
        "scope {}, slot {}{}",
        scope_name(s.scope),
        scope_name(s.slot),
        if s.default { " (the theme's default)" } else { "" }
    );
    if s.wallpapers.is_empty() {
        println!("  no wallpaper");
    }
    for (i, w) in s.wallpapers.iter().enumerate() {
        println!("{}", line(w, i == 0));
    }
    match s.rotate_s {
        0 => println!("rotation: off"),
        n => println!("rotation: every {n} s"),
    }
}

fn scope_name(s: m80_ipc::api::imaging::Scope) -> &'static str {
    match s {
        m80_ipc::api::imaging::Scope::Global => "global",
        m80_ipc::api::imaging::Scope::ThisComputer => "this_computer",
    }
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Imaging { cmd } = self;
        let c = &ctx.client;
        match cmd {
            ImagingCmd::Get { slot } => {
                let mut p = Map::new();
                if let Some(s) = slot {
                    p.insert("slot".into(), Value::String(s));
                }
                let s: Wallpapers = c.call(method::IMAGING_GET, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&s);
                } else {
                    print_state(&s);
                    println!("starters: {}", s.starters.iter().map(|w| w.id.as_str()).collect::<Vec<_>>().join(", "));
                }
            }
            ImagingCmd::Inspect { path } => {
                let r: InspectResult = c
                    .call(method::IMAGING_INSPECT, &json!({ "path": absolute(&path)? }))
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!(
                        "{} x {} {} (preview {} x {})",
                        r.w, r.h, r.format, r.preview.w, r.preview.h
                    );
                }
            }
            ImagingCmd::Add {
                path,
                crop,
                starter,
                at,
            } => {
                let mut p = Map::new();
                if let Some(path) = path {
                    p.insert("path".into(), Value::String(absolute(&path)?));
                }
                if let Some((x, y, size)) = crop {
                    p.insert("crop".into(), json!({ "x": x, "y": y, "size": size }));
                }
                if let Some(s) = starter {
                    p.insert("starter".into(), Value::String(s));
                }
                at.into_params(&mut p);
                let r: AddResult = c.call(method::IMAGING_ADD, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("added {}", r.id);
                    print_state(&r.state);
                }
            }
            ImagingCmd::Remove { id, at } => {
                let mut p = Map::new();
                p.insert("id".into(), Value::String(id));
                at.into_params(&mut p);
                let s: Wallpapers = c.call(method::IMAGING_REMOVE, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&s);
                } else {
                    print_state(&s);
                }
            }
            ImagingCmd::Set { ids, rotate, at } => {
                let mut p = Map::new();
                if let Some(ids) = ids {
                    let list: Vec<Value> = ids
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| Value::String(s.to_owned()))
                        .collect();
                    p.insert("wallpapers".into(), Value::Array(list));
                }
                if let Some(r) = rotate {
                    p.insert("rotate_s".into(), json!(r));
                }
                at.into_params(&mut p);
                let s: Wallpapers = c.call(method::IMAGING_SET, &p).await.map_err(err)?;
                if ctx.json {
                    print_json(&s);
                } else {
                    print_state(&s);
                }
            }
            ImagingCmd::Image { id, out, size } => {
                let mut p = Map::new();
                p.insert("id".into(), Value::String(id));
                if let Some(n) = size {
                    p.insert("size".into(), json!(n));
                }
                let r: ImageResult = c.call(method::IMAGING_IMAGE, &p).await.map_err(err)?;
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
    fn crops_and_base64() {
        assert_eq!(parse_crop("504,0,3024"), Ok((504, 0, 3024)));
        assert_eq!(parse_crop(" 1, 2 ,3"), Ok((1, 2, 3)));
        assert!(parse_crop("1,2").is_err() && parse_crop("a,b,c").is_err() && parse_crop("1,2,3,4").is_err());
        for s in [&b""[..], b"f", b"fo", b"foo", b"\x89PNG\r\n\x1a\n\0\xff"] {
            let enc: String = {
                const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                s.chunks(3)
                    .flat_map(|c| {
                        let n = (u32::from(c[0]) << 16)
                            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                            | u32::from(*c.get(2).unwrap_or(&0));
                        let mut q = vec![A[(n >> 18) as usize & 63], A[(n >> 12) as usize & 63]];
                        q.push(if c.len() > 1 { A[(n >> 6) as usize & 63] } else { b'=' });
                        q.push(if c.len() > 2 { A[n as usize & 63] } else { b'=' });
                        q
                    })
                    .map(char::from)
                    .collect()
            };
            assert_eq!(b64_decode(&enc).as_deref(), Some(s), "{enc}");
        }
        assert!(b64_decode("a!b=").is_none());
    }
}
