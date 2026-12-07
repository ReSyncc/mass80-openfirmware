//! `m80ctl @name@` — TODO: the @name@ feature's commands.

use m80_ipc::api::@name@::{method, @Name@State};
use serde_json::json;

use super::{err, print_json, Ctx};

/// @name@ subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Show the @name@ state.
    @Name@,
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let s: @Name@State = ctx
            .client
            .call(method::@NAME@_GET, &json!({}))
            .await
            .map_err(err)?;
        if ctx.json {
            print_json(&s)
        } else {
            println!("{s:?}");
        }
        Ok(())
    }
}
