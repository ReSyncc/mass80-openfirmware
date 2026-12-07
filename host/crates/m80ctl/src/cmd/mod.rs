//! Subcommands, one module per feature (`cmd/<feature>.rs`), each a clap `Subcommand` enum `Cmd`
//! with `async fn run(self, ctx: &mut Ctx)`. The registry flattens them into one command line, so a
//! feature adds its module and one line below.

use std::path::Path;

use m80_ipc::{Client, ClientError};

/// What a subcommand runs with.
#[derive(Debug)]
pub struct Ctx {
    /// Connected IPC client.
    pub client: Client,
    /// `--json`: print raw JSON results.
    pub json: bool,
}

/// Maps a client error to the CLI's error text.
pub fn err(e: ClientError) -> String {
    e.to_string()
}

/// Canonical absolute path of a local file or directory (the service's working directory is
/// unrelated to ours).
pub fn absolute(p: &Path) -> Result<String, String> {
    std::fs::canonicalize(p)
        .map(|p| p.display().to_string())
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// Pretty-prints a value as JSON.
pub fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

macro_rules! commands {
    ($($m:ident),* $(,)?) => {
        $(pub mod $m;)*

        /// Every subcommand (the per-feature enums, flattened).
        #[derive(Debug, clap::Subcommand)]
        #[allow(non_camel_case_types)]
        pub enum Cmd {
            $(
                #[command(flatten)]
                $m($m::Cmd),
            )*
        }

        impl Cmd {
            /// Runs the subcommand.
            pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
                match self {
                    $(Cmd::$m(c) => c.run(ctx).await,)*
                }
            }
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Registry: one line per feature, in `--help` order. Append only; git merges this list with the
// `union` driver (see .gitattributes).
commands! {
    status,
    devices,
    time,
    settings,
    files,
    plugins,
    watch,
    power,
    profile,
    settings_device,
    theme,
    activity,
    deck,
    imaging,
    media,
    home,
    service,
    stats,
    sound,
    fw,
}
