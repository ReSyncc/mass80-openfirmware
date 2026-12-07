//! `m80ctl` — talk to a running `m80d` over its IPC socket / pipe.
//!
//! ```text
//! m80ctl status
//! m80ctl devices
//! m80ctl time-sync
//! m80ctl get brightness
//! m80ctl set brightness 40
//! m80ctl push ./cat.png /wallpapers/cat.png
//! m80ctl plugins list | install DIR [--no-enable] | enable ID | disable ID | uninstall ID
//! m80ctl watch [--stats] [--link] [--log] [--transfers] [--topic NAME]...
//! ```
//!
//! `--json` prints raw JSON results; `--socket` overrides the endpoint path. Subcommands live in
//! `cmd/<feature>.rs`, one module per feature (registry in `cmd/mod.rs`).

mod cmd;

use std::process::ExitCode;

use clap::Parser;
use m80_ipc::Client;

#[derive(Debug, Parser)]
#[command(name = "m80ctl", version, about = "Control the m80d service")]
struct Cli {
    /// IPC socket / pipe path (default: $M80D_SOCKET or the platform default).
    #[arg(long, global = true)]
    socket: Option<String>,
    /// Print raw JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: cmd::Cmd,
}

async fn run(cli: Cli) -> Result<(), String> {
    let path = m80_ipc::paths::endpoint(cli.socket.as_deref());
    let client = Client::connect(&path)
        .await
        .map_err(|e| format!("cannot connect to m80d at {path}: {e} (is the service running?)"))?;
    let mut ctx = cmd::Ctx {
        client,
        json: cli.json,
    };
    cli.cmd.run(&mut ctx).await
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("m80ctl: {e}");
            return ExitCode::FAILURE;
        }
    };
    match rt.block_on(run(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("m80ctl: {e}");
            ExitCode::FAILURE
        }
    }
}
