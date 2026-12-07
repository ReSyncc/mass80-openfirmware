//! `m80ctl get KEY` / `m80ctl set KEY VALUE`.

use serde_json::Value;

use super::{err, print_json, Ctx};

/// Settings subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Read a device setting.
    Get {
        /// Setting name (e.g. brightness).
        key: String,
    },
    /// Write a device setting. VALUE is parsed as JSON, falling back to a plain string.
    Set {
        /// Setting name.
        key: String,
        /// Value.
        value: String,
    },
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        match self {
            Cmd::Get { key } => {
                let v = ctx.client.settings_get(&key).await.map_err(err)?;
                if ctx.json {
                    print_json(&v)
                } else {
                    println!("{} = {}", v.key, v.value);
                }
            }
            Cmd::Set { key, value } => {
                let v: Value = serde_json::from_str(&value).unwrap_or(Value::String(value));
                ctx.client.settings_set(&key, v).await.map_err(err)?;
                println!("ok");
            }
        }
        Ok(())
    }
}
