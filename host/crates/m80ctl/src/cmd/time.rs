//! `m80ctl time-sync`.

use super::{err, print_json, Ctx};

/// Time subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Send the current time to the device now.
    TimeSync,
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let t = ctx.client.time_sync().await.map_err(err)?;
        if ctx.json {
            print_json(&t)
        } else {
            println!(
                "sent unix_ms={} tz_min={} tz={}",
                t.unix_ms,
                t.tz_min,
                t.tz.unwrap_or_default()
            );
        }
        Ok(())
    }
}
