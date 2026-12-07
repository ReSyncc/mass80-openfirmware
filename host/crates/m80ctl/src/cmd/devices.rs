//! `m80ctl devices [select <ID> | select --any]`, `m80ctl reboot` (`host/docs/ipc/devices.md`).

use m80_ipc::api::devices::{method, DevicesSelectParams, PortRole};
use m80_ipc::api::Empty;

use super::{err, print_json, Ctx};

/// Device enumeration subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Serial ports, the VID/PID match, each port's role and the chosen keyboard.
    Devices {
        #[command(subcommand)]
        cmd: Option<DevicesCmd>,
    },
    /// Restart the linked device.
    Reboot {
        /// `normal`, `safe` (safe mode: USB stays on the chip's USB-Serial-JTAG) or `bootloader`
        /// (the chip's ROM download mode).
        #[arg(long, default_value = "normal")]
        mode: String,
    },
}

/// `devices` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum DevicesCmd {
    /// Choose the keyboard the `auto` endpoint connects to (`devices.select`).
    Select {
        /// The keyboard's device id (as `m80ctl devices` shows it).
        #[arg(required_unless_present = "any", conflicts_with = "any")]
        id: Option<String>,
        /// Any matching keyboard (clears the choice).
        #[arg(long)]
        any: bool,
    },
}

fn role_words(r: Option<PortRole>) -> &'static str {
    match r {
        Some(PortRole::Keyboard) => "keyboard",
        Some(PortRole::ChipPort) => "chip port (safe mode or flash mode)",
        Some(PortRole::Other) | None => "",
    }
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        match self {
            Cmd::Reboot { mode } => {
                let r = ctx.client.devices_reboot(&mode).await.map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    println!("device restarting ({mode})");
                }
                Ok(())
            }
            Cmd::Devices {
                cmd: Some(DevicesCmd::Select { id, any }),
            } => {
                let params = DevicesSelectParams {
                    device_id: if any { None } else { id },
                };
                let r: Empty = ctx
                    .client
                    .call(method::DEVICES_SELECT, &params)
                    .await
                    .map_err(err)?;
                if ctx.json {
                    print_json(&r);
                } else {
                    match &params.device_id {
                        Some(id) => println!("keyboard {id} chosen"),
                        None => println!("any matching keyboard"),
                    }
                }
                Ok(())
            }
            Cmd::Devices { cmd: None } => list(ctx).await,
        }
    }
}

async fn list(ctx: &mut Ctx) -> Result<(), String> {
    let d = ctx.client.devices_list().await.map_err(err)?;
    if ctx.json {
        print_json(&d);
        return Ok(());
    }
    match &d.usb_product {
        Some(p) => println!(
            "endpoint {} (usb filter {} {p:?})",
            d.endpoint, d.usb_filter
        ),
        None => println!("endpoint {} (usb filter {})", d.endpoint, d.usb_filter),
    }
    match &d.selected {
        Some(id) => println!("keyboard {id} chosen"),
        None => println!("any matching keyboard"),
    }
    for p in d.ports {
        let chosen = d.selected.is_some() && p.device_id == d.selected;
        let role = match role_words(p.role) {
            "" => String::new(),
            w => format!(" [{w}]"),
        };
        println!(
            "{} {} {:04x?}:{:04x?} {} {}{}{role}",
            if chosen {
                ">"
            } else if p.matches {
                "*"
            } else {
                " "
            },
            p.path,
            p.vid,
            p.pid,
            p.manufacturer.unwrap_or_default(),
            p.product.unwrap_or_default(),
            p.device_id
                .map(|id| format!(" (device {id})"))
                .unwrap_or_default(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: Cmd,
    }

    fn parse(args: &[&str]) -> Result<Cmd, clap::Error> {
        Cli::try_parse_from(std::iter::once("m80ctl").chain(args.iter().copied())).map(|c| c.cmd)
    }

    #[test]
    fn the_command_lines() {
        assert!(matches!(parse(&["devices"]).unwrap(), Cmd::Devices { cmd: None }));
        match parse(&["devices", "select", "0a0b0c0d0e0f"]).unwrap() {
            Cmd::Devices {
                cmd: Some(DevicesCmd::Select { id, any }),
            } => assert_eq!((id.as_deref(), any), (Some("0a0b0c0d0e0f"), false)),
            other => panic!("{other:?}"),
        }
        match parse(&["devices", "select", "--any"]).unwrap() {
            Cmd::Devices {
                cmd: Some(DevicesCmd::Select { id, any }),
            } => assert_eq!((id, any), (None, true)),
            other => panic!("{other:?}"),
        }
        assert!(parse(&["devices", "select"]).is_err(), "an id or --any");
        assert!(parse(&["devices", "select", "0a0b0c0d0e0f", "--any"]).is_err());
        assert!(matches!(parse(&["reboot", "--mode", "safe"]).unwrap(), Cmd::Reboot { .. }));
    }
}
