//! `m80ctl files ls|stat|mkdir|rm|mv|push|pull|transfers|cancel|clear-finished` (and the older
//! `m80ctl push LOCAL REMOTE`, same as `files push`). `mv FROM TO` moves a device file or
//! directory, also across directories, and never replaces anything (`files.rename`,
//! `docs/contracts/gaps1/README.md` "Row 24").
//!
//! `push` / `pull` queue a transfer and, unless `--no-wait`, follow it to the end: a progress
//! bar on stderr when it is a terminal, then one result line (or the final `Transfer` with
//! `--json`); a failed or cancelled transfer exits non-zero; Ctrl-C cancels the transfer.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use m80_ipc::api::files::{
    FileStat, FilesCancelParams, FilesDeleteParams, FilesList, FilesListParams,
    FilesPathParams, FilesPullParams, FilesPushParams, FilesPushResult, FilesRenameParams,
    Transfer, TransfersList, XferDir, XferState,
};
use m80_ipc::api::{method, notify, Empty, Topic};
use m80_ipc::rpc::Notification;
use tokio::sync::mpsc;

use super::{absolute, err, print_json, Ctx};

/// File subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Files on the device SD card.
    #[command(subcommand)]
    Files(FilesCmd),
    /// Upload a file to the device SD card (same as `files push`).
    #[command(hide = true)]
    Push {
        /// Local file.
        local: PathBuf,
        /// Device path, e.g. /wallpapers/cat.png.
        remote: String,
        /// Return once queued (print the transfer id).
        #[arg(long)]
        no_wait: bool,
    },
}

/// `m80ctl files ...`.
#[derive(Debug, clap::Subcommand)]
pub enum FilesCmd {
    /// List a device directory.
    Ls {
        /// Device directory.
        #[arg(default_value = "/")]
        path: String,
        /// Maximum entries (default 1000).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Size, type and modification time of a device path.
    Stat {
        /// Device path.
        path: String,
    },
    /// Create a device directory (and missing parents).
    Mkdir {
        /// Device path.
        path: String,
    },
    /// Delete a device file or directory.
    Rm {
        /// Device path.
        path: String,
        /// Delete a directory and everything in it.
        #[arg(short, long)]
        recursive: bool,
    },
    /// Move or rename a device file or directory (never replaces anything).
    Mv {
        /// Device path moved.
        from: String,
        /// Its new device path, e.g. /wallpapers/desk.jpg.
        to: String,
    },
    /// Upload a local file to the device.
    Push {
        /// Local file.
        local: PathBuf,
        /// Device path, e.g. /wallpapers/cat.png (replaced if it exists).
        remote: String,
        /// Return once queued (print the transfer id).
        #[arg(long)]
        no_wait: bool,
    },
    /// Download a device file.
    Pull {
        /// Device path.
        remote: String,
        /// Local file, or an existing directory to download into.
        local: PathBuf,
        /// Return once queued (print the transfer id).
        #[arg(long)]
        no_wait: bool,
    },
    /// Queued, running and recently finished transfers.
    Transfers,
    /// Cancel a queued or running transfer.
    Cancel {
        /// Transfer id.
        xfer_id: u64,
    },
    /// Forget finished transfers.
    ClearFinished,
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        match self {
            Cmd::Files(c) => c.run(ctx).await,
            Cmd::Push {
                local,
                remote,
                no_wait,
            } => {
                FilesCmd::Push {
                    local,
                    remote,
                    no_wait,
                }
                .run(ctx)
                .await
            }
        }
    }
}

impl FilesCmd {
    async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        match self {
            FilesCmd::Ls { path, limit } => {
                let r: FilesList = call(ctx, method::FILES_LIST, &FilesListParams { path, limit })
                    .await?;
                if ctx.json {
                    print_json(&r);
                } else {
                    for e in &r.entries {
                        let (kind, slash) = if e.dir { ("d", "/") } else { ("-", "") };
                        println!("{kind} {:>12}  {}{slash}", e.size, e.name);
                    }
                    if r.truncated {
                        println!("(more entries not shown; use --limit)");
                    }
                }
            }
            FilesCmd::Stat { path } => {
                let r: FileStat = call(ctx, method::FILES_STAT, &FilesPathParams { path }).await?;
                if ctx.json {
                    print_json(&r);
                } else {
                    let kind = if r.dir { "directory" } else { "file" };
                    let mtime = r.mtime.map_or_else(|| "-".to_string(), |t| t.to_string());
                    println!("{kind}  size {}  mtime {mtime}", r.size);
                }
            }
            FilesCmd::Mkdir { path } => {
                let r: Empty = call(ctx, method::FILES_MKDIR, &FilesPathParams { path }).await?;
                done(ctx, &r);
            }
            FilesCmd::Rm { path, recursive } => {
                let p = FilesDeleteParams {
                    path,
                    recursive: recursive.then_some(true),
                };
                let r: Empty = call(ctx, method::FILES_DELETE, &p).await?;
                done(ctx, &r);
            }
            FilesCmd::Mv { from, to } => {
                let r: Empty = call(ctx, method::FILES_RENAME, &FilesRenameParams { from, to }).await?;
                done(ctx, &r);
            }
            FilesCmd::Push {
                local,
                remote,
                no_wait,
            } => {
                let p = FilesPushParams {
                    local: absolute(&local)?,
                    remote,
                };
                transfer(ctx, method::FILES_PUSH, &p, no_wait).await?;
            }
            FilesCmd::Pull {
                remote,
                local,
                no_wait,
            } => {
                let p = FilesPullParams {
                    local: pull_target(&local, &remote)?,
                    remote,
                };
                transfer(ctx, method::FILES_PULL, &p, no_wait).await?;
            }
            FilesCmd::Transfers => {
                let r: TransfersList = call(ctx, method::FILES_TRANSFERS, &Empty {}).await?;
                if ctx.json {
                    print_json(&r);
                } else if r.transfers.is_empty() {
                    println!("no transfers");
                } else {
                    for t in &r.transfers {
                        println!("{}", describe(t));
                    }
                }
            }
            FilesCmd::Cancel { xfer_id } => {
                let r: Empty =
                    call(ctx, method::FILES_CANCEL, &FilesCancelParams { xfer_id }).await?;
                done(ctx, &r);
            }
            FilesCmd::ClearFinished => {
                let r: Empty = call(ctx, method::FILES_CLEAR_FINISHED, &Empty {}).await?;
                done(ctx, &r);
            }
        }
        Ok(())
    }
}

async fn call<P: serde::Serialize, R: serde::de::DeserializeOwned>(
    ctx: &Ctx,
    m: &str,
    p: &P,
) -> Result<R, String> {
    ctx.client.call(m, p).await.map_err(err)
}

fn done(ctx: &Ctx, r: &Empty) {
    if ctx.json {
        print_json(r);
    }
}

/// Absolute local destination of a pull: `local` itself, or `local/<remote name>` when `local`
/// is an existing directory.
fn pull_target(local: &Path, remote: &str) -> Result<String, String> {
    let mut p = std::path::absolute(local).map_err(|e| format!("{}: {e}", local.display()))?;
    if p.is_dir() {
        let name = remote.rsplit('/').next().filter(|n| !n.is_empty());
        p.push(name.ok_or_else(|| format!("{remote}: not a file path"))?);
    }
    Ok(p.display().to_string())
}

fn human(n: u64) -> String {
    const U: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i + 1 < U.len() {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

fn state_name(s: XferState) -> &'static str {
    match s {
        XferState::Queued => "queued",
        XferState::Running => "running",
        XferState::Done => "done",
        XferState::Failed => "failed",
        XferState::Cancelled => "cancelled",
    }
}

fn describe(t: &Transfer) -> String {
    let (verb, from, to) = match t.dir {
        XferDir::Push => ("push", &t.local, &t.remote),
        XferDir::Pull => ("pull", &t.remote, &t.local),
    };
    let mut s = format!(
        "{:>4}  {verb}  {:<9}  {:>10} / {:<10}  {from} -> {to}",
        t.xfer_id,
        state_name(t.state),
        human(t.bytes),
        human(t.total)
    );
    if let Some(e) = &t.error {
        s.push_str(&format!("  ({}: {})", e.code, e.message));
    }
    s
}

fn bar(t: &Transfer) -> String {
    const W: usize = 30;
    let frac = if t.total == 0 {
        if t.state == XferState::Done {
            1.0
        } else {
            0.0
        }
    } else {
        (t.bytes as f64 / t.total as f64).min(1.0)
    };
    let filled = (frac * W as f64).round() as usize;
    let verb = match t.dir {
        XferDir::Push => "push",
        XferDir::Pull => "pull",
    };
    format!(
        "\r[{}{}] {:>3.0}%  {} / {}  {verb} {} ",
        "#".repeat(filled),
        ".".repeat(W - filled),
        frac * 100.0,
        human(t.bytes),
        human(t.total),
        t.remote
    )
}

/// Queues a push/pull and (unless `no_wait`) follows it to its end.
async fn transfer<P: serde::Serialize>(
    ctx: &mut Ctx,
    m: &str,
    p: &P,
    no_wait: bool,
) -> Result<(), String> {
    let notes = if no_wait {
        None
    } else {
        // subscribe before queueing so no notification of the new transfer is missed
        let n = ctx
            .client
            .take_notifications()
            .ok_or("notifications unavailable")?;
        ctx.client
            .subscribe(&[Topic::Transfers])
            .await
            .map_err(err)?;
        Some(n)
    };
    let r: FilesPushResult = call(ctx, m, p).await?;
    let Some(notes) = notes else {
        if ctx.json {
            print_json(&r);
        } else {
            println!("queued as transfer {}", r.xfer_id);
        }
        return Ok(());
    };
    let t = follow(ctx, notes, r.xfer_id).await?;
    if ctx.json {
        print_json(&t);
    } else {
        println!("{}", describe(&t));
    }
    match t.state {
        XferState::Done => Ok(()),
        XferState::Cancelled => Err("transfer cancelled".into()),
        _ => Err(t
            .error
            .map(|e| e.message)
            .unwrap_or_else(|| "transfer failed".into())),
    }
}

/// Follows transfer `id` until it finishes: `transfers` notifications, plus a poll of
/// `files.transfers` every second in case notifications were dropped. Ctrl-C cancels it.
async fn follow(
    ctx: &Ctx,
    mut notes: mpsc::Receiver<Notification>,
    id: u64,
) -> Result<Transfer, String> {
    let tty = std::io::stderr().is_terminal();
    let show = |t: &Transfer| {
        if tty {
            let mut e = std::io::stderr();
            let _ = write!(e, "{}", bar(t));
            let _ = e.flush();
        }
    };
    let finish = |t: Transfer| {
        if tty {
            eprintln!();
        }
        t
    };
    let mut poll = tokio::time::interval(Duration::from_secs(1));
    let mut cancelled = false;
    loop {
        tokio::select! {
            n = notes.recv() => match n {
                Some(n) if n.method == notify::TRANSFERS => {
                    if let Ok(t) = serde_json::from_value::<Transfer>(n.params) {
                        if t.xfer_id == id {
                            show(&t);
                            if t.state.is_finished() {
                                return Ok(finish(t));
                            }
                        }
                    }
                }
                Some(_) => {}
                None => return Err("connection closed by m80d".into()),
            },
            _ = poll.tick() => {
                let l: TransfersList = call(ctx, method::FILES_TRANSFERS, &Empty {}).await?;
                match l.transfers.into_iter().find(|t| t.xfer_id == id) {
                    Some(t) if t.state.is_finished() => return Ok(finish(t)),
                    Some(t) => show(&t),
                    None => return Err(format!("transfer {id} is no longer known to m80d")),
                }
            }
            _ = tokio::signal::ctrl_c(), if !cancelled => {
                cancelled = true;
                let _: Empty = call(ctx, method::FILES_CANCEL, &FilesCancelParams { xfer_id: id }).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_into_a_directory_uses_the_remote_name() {
        let d = std::env::temp_dir();
        let t = pull_target(&d, "/wallpapers/cat.png").unwrap();
        assert_eq!(PathBuf::from(t), std::path::absolute(&d).unwrap().join("cat.png"));
        let f = d.join("m80ctl-pull-target-test.bin");
        assert_eq!(pull_target(&f, "/x").unwrap(), f.display().to_string());
    }

    #[test]
    fn mv_takes_from_and_to() {
        use clap::Parser;
        #[derive(Debug, clap::Parser)]
        struct Cli {
            #[command(subcommand)]
            cmd: FilesCmd,
        }
        let c = Cli::try_parse_from(["x", "mv", "/pictures/desk.jpg", "/wallpapers/desk.jpg"]).unwrap();
        let FilesCmd::Mv { from, to } = c.cmd else {
            panic!("{:?}", c.cmd)
        };
        let p = FilesRenameParams { from, to };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::json!({"from": "/pictures/desk.jpg", "to": "/wallpapers/desk.jpg"})
        );
        assert_eq!(method::FILES_RENAME, "files.rename");
        assert!(Cli::try_parse_from(["x", "mv", "/a"]).is_err(), "both paths");
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(5), "5 B");
        assert_eq!(human(1536), "1.5 KiB");
        assert_eq!(human(3 << 20), "3.0 MiB");
    }
}
