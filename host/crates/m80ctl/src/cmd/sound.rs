//! `m80ctl sound get | volume <0-100> | mute on|off | mic-mute on|off` (`host/docs/ipc/sound.md`),
//! one-to-one onto the `sound.*` methods. The two switches are `m80ctl home set --sound on|off
//! --sound-level on|off`.

use m80_ipc::api::sound::{method, Sound};
use serde_json::json;

use super::{err, print_json, Ctx};

/// The `sound` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// The computer's volume, mute and microphone on the keyboard.
    Sound {
        #[command(subcommand)]
        cmd: SoundCmd,
    },
}

/// `on` | `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OnOff {
    /// Muted.
    On,
    /// Not muted.
    Off,
}

impl OnOff {
    fn muted(self) -> bool {
        self == OnOff::On
    }
}

/// `m80ctl sound` subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum SoundCmd {
    /// The switches, what this computer offers, the output and the microphone, the keyboard.
    Get,
    /// Set the output's volume (0 to 100; also unmutes it, as the keyboard's slider does).
    Volume {
        /// 0..100.
        #[arg(value_parser = clap::value_parser!(u8).range(0..=100))]
        volume: u8,
    },
    /// Mute or unmute the output.
    Mute {
        /// on | off.
        state: OnOff,
    },
    /// Mute or unmute the microphone.
    MicMute {
        /// on | off.
        state: OnOff,
    },
}

fn yes_no(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "yes",
        Some(false) => "no",
        None => "?",
    }
}

/// Lines for people.
fn describe(s: &Sound) -> String {
    let mut t = format!(
        "sound controls: {}, level bar: {}",
        if s.enabled { "on" } else { "off" },
        if s.level_bar { "on" } else { "off" }
    );
    let c = &s.capability;
    t.push_str(&format!("\ncapability: {} ({})", c.level, c.source));
    if let Some(m) = &c.message {
        t.push_str(&format!(" — {m}"));
    }
    if c.level == "full" {
        t.push_str(&format!(
            "\noffers: volume {}, mute {}, microphone {}",
            yes_no(c.volume),
            yes_no(c.mute),
            yes_no(c.microphone)
        ));
    }
    match &s.output {
        Some(o) => {
            let level = match (o.volume, o.volume_settable) {
                (Some(v), true) => format!("{v}%"),
                (Some(v), false) => format!("{v}% (fixed)"),
                (None, _) => "no volume control".into(),
            };
            let mute = match (o.muted, o.mute_settable) {
                (Some(true), _) => ", muted",
                (Some(false), true) => "",
                (Some(false), false) => ", mute fixed",
                (None, _) => ", no mute control",
            };
            t.push_str(&format!(
                "\noutput: {} ({}), {level}{mute}",
                o.name, o.transport
            ));
        }
        None if s.enabled => t.push_str("\noutput: none"),
        None => {}
    }
    match &s.input {
        Some(i) => {
            let muted = match i.muted {
                Some(true) => "muted",
                Some(false) => "not muted",
                None => "no mute control",
            };
            let used = match i.in_use {
                Some(true) => ", in use",
                Some(false) => ", idle",
                None => "",
            };
            t.push_str(&format!("\nmicrophone: {}, {muted}{used}", i.name));
        }
        None if s.enabled => t.push_str("\nmicrophone: none"),
        None => {}
    }
    match &s.device {
        Some(d) => t.push_str(&format!(
            "\nkeyboard: {} ({} requests)",
            if d.on { "shows sound controls" } else { "shows none" },
            d.requests
        )),
        None => t.push_str("\nkeyboard: —"),
    }
    t
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let Cmd::Sound { cmd } = self;
        let (m, params) = match cmd {
            SoundCmd::Get => (method::SOUND_GET, json!({})),
            SoundCmd::Volume { volume } => (method::SOUND_SET_VOLUME, json!({ "volume": volume })),
            SoundCmd::Mute { state } => (method::SOUND_SET_MUTE, json!({"muted": state.muted()})),
            SoundCmd::MicMute { state } => {
                (method::SOUND_SET_MIC_MUTE, json!({"muted": state.muted()}))
            }
        };
        let s: Sound = ctx.client.call(m, &params).await.map_err(err)?;
        if ctx.json {
            print_json(&s);
        } else {
            println!("{}", describe(&s));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::Value;
    use std::path::Path;

    fn fixture(name: &str) -> Sound {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/sound/fixtures")
            .join(name);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        serde_json::from_value(v["result"].clone()).unwrap()
    }

    #[test]
    fn describes_the_fixtures() {
        let t = describe(&fixture("ipc_sound_get.json"));
        assert!(t.contains("sound controls: on, level bar: on"), "{t}");
        assert!(t.contains("output: MacBook Pro Speakers (built_in), 50%"), "{t}");
        assert!(t.contains("microphone: MacBook Pro Microphone, not muted, idle"), "{t}");
        assert!(t.contains("keyboard: shows sound controls (0 requests)"), "{t}");
        let t = describe(&fixture("ipc_sound_get_hdmi.json"));
        assert!(t.contains("no volume control, no mute control"), "{t}");
        let t = describe(&fixture("ipc_sound_get_unavailable.json"));
        assert!(t.contains("capability: unavailable (none) — Sound controls are not available"), "{t}");
        assert!(t.contains("keyboard: —"), "{t}");
        let t = describe(&fixture("ipc_sound_get_off.json"));
        assert!(t.contains("sound controls: off"), "{t}");
        assert!(t.contains("offers: volume yes, mute yes, microphone yes"), "{t}");
        assert!(!t.contains("output"), "{t}");
    }

    #[derive(Debug, clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: Cmd,
    }

    #[test]
    fn parses_the_commands() {
        let p = |args: &[&str]| Cli::try_parse_from(std::iter::once("m80ctl").chain(args.iter().copied()));
        let Cmd::Sound { cmd } = p(&["sound", "volume", "40"]).unwrap().cmd;
        assert!(matches!(cmd, SoundCmd::Volume { volume: 40 }));
        let Cmd::Sound { cmd } = p(&["sound", "mic-mute", "on"]).unwrap().cmd;
        assert!(matches!(cmd, SoundCmd::MicMute { state: OnOff::On }));
        let Cmd::Sound { cmd } = p(&["sound", "mute", "off"]).unwrap().cmd;
        assert!(matches!(cmd, SoundCmd::Mute { state: OnOff::Off }));
        assert!(p(&["sound", "volume", "101"]).is_err());
        assert!(p(&["sound", "mute", "maybe"]).is_err());
        assert!(p(&["sound", "get"]).is_ok());
    }
}
