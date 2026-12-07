//! `m80ctl home get | set [--media on|off] [--strip k1,k2,k3]… [--no-strips] [--sound on|off]
//! [--sound-level on|off]` — this computer's Home screen on the keyboard (`host/docs/ipc/home.md`,
//! contract `docs/contracts/home/ipc.md`), one-to-one onto `home.get` / `home.set`: each `--strip`
//! adds one strip in order, `--no-strips` sends `"widgets": []`, the others send only the members
//! given. The service checks the values and names the offending one. 12- or 24-hour time is the
//! keyboard's own setting: `m80ctl settings set clock.h12 true`.

use m80_ipc::api::home::{method, Home};
use serde_json::{json, Map, Value};

use super::{err, print_json, Ctx};

/// The `home` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// This computer's Home screen on the keyboard: media, stats strips, sound controls.
    Home {
        #[command(subcommand)]
        cmd: HomeCmd,
    },
}

/// `m80ctl home` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum HomeCmd {
    /// Show the layout.
    Get,
    /// Change the members given (the others keep their value) and show the layout after it.
    Set {
        /// The media widget on Home, and reading what plays at all: on | off.
        #[arg(long, value_name = "on|off", value_parser = on_off, action = clap::ArgAction::Set)]
        media: Option<bool>,
        /// One stats strip of three stat keys, left to right (of cpu, gpu, mem, gpu_mem, cpu_temp,
        /// gpu_temp); repeat for more strips, in order (at most 3). Replaces every strip.
        #[arg(long = "strip", value_name = "K1,K2,K3", conflicts_with = "no_strips")]
        strips: Vec<String>,
        /// Remove every strip.
        #[arg(long)]
        no_strips: bool,
        /// The sound controls on Home, and reading the computer's sound at all: on | off.
        #[arg(long, value_name = "on|off", value_parser = on_off, action = clap::ArgAction::Set)]
        sound: Option<bool>,
        /// The keyboard's level bar for volume changes made elsewhere: on | off.
        #[arg(long = "sound-level", value_name = "on|off", value_parser = on_off, action = clap::ArgAction::Set)]
        sound_level: Option<bool>,
    },
}

fn on_off(s: &str) -> Result<bool, String> {
    match s {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("{s:?}: expected on or off")),
    }
}

/// The method and params of a subcommand.
fn request(cmd: HomeCmd) -> (&'static str, Value) {
    match cmd {
        HomeCmd::Get => (method::HOME_GET, json!({})),
        HomeCmd::Set {
            media,
            strips,
            no_strips,
            sound,
            sound_level,
        } => {
            let mut p = Map::new();
            if let Some(m) = media {
                p.insert("media".into(), json!(m));
            }
            if no_strips || !strips.is_empty() {
                let widgets: Vec<Value> = strips
                    .iter()
                    .map(|s| {
                        let keys: Vec<&str> = s.split(',').map(str::trim).collect();
                        json!({"kind": "stats", "keys": keys})
                    })
                    .collect();
                p.insert("widgets".into(), Value::Array(widgets));
            }
            if let Some(s) = sound {
                p.insert("sound".into(), json!(s));
            }
            if let Some(s) = sound_level {
                p.insert("sound_level".into(), json!(s));
            }
            (method::HOME_SET, Value::Object(p))
        }
    }
}

fn on(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// The layout for people.
fn describe(h: &Home) -> String {
    let mut out = format!("media: {}\n", on(h.media));
    if h.widgets.is_empty() {
        out.push_str("strips: none\n");
    } else {
        out.push_str("strips:\n");
        for (i, w) in h.widgets.iter().enumerate() {
            out.push_str(&format!("  {}. {}\n", i + 1, w.keys.join(", ")));
        }
    }
    out.push_str(&format!("sound: {}\n", on(h.sound)));
    out.push_str(&format!("sound level: {}", on(h.sound_level)));
    out
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Home { cmd } = self;
        let (m, p) = request(cmd);
        let home: Home = ctx.client.call(m, &p).await.map_err(err)?;
        if ctx.json {
            print_json(&home);
        } else {
            println!("{}", describe(&home));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use m80_ipc::api::home::{stat_keys, Widget};

    #[derive(Debug, clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: Cmd,
    }

    fn parse(args: &[&str]) -> (&'static str, Value) {
        let mut all = vec!["x"];
        all.extend_from_slice(args);
        let Cmd::Home { cmd } = Cli::try_parse_from(all).unwrap().cmd;
        request(cmd)
    }

    #[test]
    fn options_map_one_to_one_onto_the_methods() {
        assert_eq!(parse(&["home", "get"]), ("home.get", json!({})));
        assert_eq!(
            parse(&["home", "set", "--media", "off"]),
            ("home.set", json!({"media": false}))
        );
        assert_eq!(
            parse(&["home", "set", "--strip", "cpu,mem,cpu_temp", "--strip", "gpu, gpu_mem, gpu_temp"]),
            (
                "home.set",
                json!({"widgets": [
                    {"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]},
                    {"kind": "stats", "keys": ["gpu", "gpu_mem", "gpu_temp"]}
                ]})
            )
        );
        assert_eq!(
            parse(&["home", "set", "--no-strips", "--sound", "off", "--sound-level", "on"]),
            ("home.set", json!({"widgets": [], "sound": false, "sound_level": true}))
        );
        // the service checks the keys (and names the offending one); with no option it refuses
        // naming `params`
        assert_eq!(
            parse(&["home", "set", "--strip", "cpu,net"]),
            ("home.set", json!({"widgets": [{"kind": "stats", "keys": ["cpu", "net"]}]}))
        );
        assert_eq!(parse(&["home", "set"]), ("home.set", json!({})));
        for bad in [
            &["home", "set", "--media", "yes"][..],
            &["home", "set", "--sound"],
            &["home", "set", "--strip", "cpu,mem,gpu", "--no-strips"],
            &["home", "set", "--clock", "12"],
        ] {
            let mut all = vec!["x"];
            all.extend_from_slice(bad);
            assert!(Cli::try_parse_from(all).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_layout_is_shown_member_by_member() {
        let mut h = Home {
            media: true,
            widgets: vec![],
            sound: false,
            sound_level: true,
            stat_keys: stat_keys(),
        };
        assert_eq!(describe(&h), "media: on\nstrips: none\nsound: off\nsound level: on");
        h.widgets.push(Widget {
            kind: "stats".into(),
            keys: vec!["cpu".into(), "mem".into(), "cpu_temp".into()],
        });
        assert_eq!(
            describe(&h),
            "media: on\nstrips:\n  1. cpu, mem, cpu_temp\nsound: off\nsound level: on"
        );
    }
}
