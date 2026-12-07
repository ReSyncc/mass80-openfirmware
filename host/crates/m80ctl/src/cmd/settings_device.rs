//! `m80ctl settings_device` — settings changed on the keyboard: the keys this service applies and the
//! recent reports with their answers (`settings_device.get`, `host/docs/ipc/settings_device.md`).

use m80_ipc::api::settings_device::{method, Outcome, Report, SettingsDeviceState};
use serde_json::json;

use super::{err, print_json, Ctx};

/// The `settings_device` command.
#[derive(Debug, clap::Subcommand)]
pub enum Cmd {
    /// Settings changed on the keyboard: the keys this computer applies, the recent reports.
    // `m80ctl settings_device` (docs/contracts/settings-device/ipc.md); clap's kebab spelling stays an alias.
    #[command(name = "settings_device", alias = "settings-device")]
    SettingsDevice,
}

/// One report as a line: `<t_ms>  <key> = <value>  <outcome>[: <reason>]`.
fn report_line(r: &Report) -> String {
    let key = if r.key.is_empty() { "?" } else { &r.key };
    let outcome = match (&r.outcome, &r.reason) {
        (Outcome::Rejected, Some(reason)) => format!("rejected: {reason}"),
        (o, _) => o.as_str().to_owned(),
    };
    format!("{}  {key} = {}  {outcome}", r.t_ms, r.value)
}

/// The human-readable form of `settings_device.get`.
fn render(s: &SettingsDeviceState) -> String {
    let keys = if s.keys.is_empty() {
        "(none)".to_owned()
    } else {
        s.keys.join(", ")
    };
    let mut out = format!("keys    {keys}\nrecent  ");
    if s.recent.is_empty() {
        out.push_str("(none)");
    } else {
        out.push_str("newest first");
        for r in &s.recent {
            out.push_str("\n  ");
            out.push_str(&report_line(r));
        }
    }
    out
}

impl Cmd {
    /// Runs it.
    pub async fn run(self, ctx: &mut Ctx) -> Result<(), String> {
        let s: SettingsDeviceState = ctx
            .client
            .call(method::SETTINGS_DEVICE_GET, &json!({}))
            .await
            .map_err(err)?;
        if ctx.json {
            print_json(&s)
        } else {
            println!("{}", render(&s));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_contract_fixture() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../docs/contracts/settings-device/fixtures/ipc_settings_device_get.json"
        ))
        .unwrap();
        let fx: serde_json::Value = serde_json::from_str(&text).unwrap();
        let s: SettingsDeviceState = serde_json::from_value(fx["result"].clone()).unwrap();
        assert_eq!(
            render(&s),
            "keys    power.override, theme\n\
             recent  newest first\n  \
             1794500030000  brightness = 55  unknown_key\n  \
             1794500020000  theme = \"sunset\"  rejected: unknown theme\n  \
             1794500010000  theme = \"paper\"  ok"
        );
        assert_eq!(
            render(&SettingsDeviceState::default()),
            "keys    (none)\nrecent  (none)"
        );
    }
}
