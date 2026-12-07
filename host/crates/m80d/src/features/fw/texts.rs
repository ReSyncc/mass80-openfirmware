//! Every owner-facing string of the `fw` feature, one table (`docs/contracts/fw-update/ipc.md` "Reason kinds",
//! "Errors"; README "Problems"): the design's final wording (2026-11-15; no contractions, ’ for apostrophes, “ ”
//! around a button's name). A wording change is an edit here only. `fixtures/reason_kinds.json` and
//! `fixtures/problem_cases.json` are checked against it (tests below).

use m80_ipc::api::fw::{Outcome, Reason, Written};

/// One `Reason.kind`: where it belongs (the job outcome of a `result` kind) and its texts with `{placeholders}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    pub kind: &'static str,
    /// The job outcome a `result` kind belongs to (None: a refusal of `fw.check` / `fw.start`, or a `retry_reason`).
    pub outcome: Option<Outcome>,
    pub text: &'static str,
    pub next: &'static str,
}

const fn k(kind: &'static str, outcome: Option<Outcome>, text: &'static str, next: &'static str) -> Kind {
    Kind {
        kind,
        outcome,
        text,
        next,
    }
}

use Outcome::{NotFlashed, Refused, Rehearsed, Stopped, Updated, WriteInterrupted};

/// ipc.md "Reason kinds", in its order.
pub const KINDS: &[Kind] = &[
    k("no_bundled_image", None, "This copy of the app carries no firmware.", "Install from a file, or use an app that carries firmware."),
    k("no_recovery", None, "There is no interrupted update to finish.", "Nothing to do."),
    k("no_previous", None, "No previous firmware is kept for this keyboard.", "Nothing to put back."),
    k("image_unreadable", None, "The firmware file cannot be read.", "Check the file and choose it again."),
    k("image_too_large", Some(Refused), "This firmware is larger than the keyboard\u{2019}s space for it ({max_mb} MB).", "Use an m80fw image built for this keyboard."),
    k("image_invalid", None, "This is not a valid firmware image.", "Use an m80fw image built with firmware/build.sh hw."),
    k("image_chip", None, "This firmware is for another chip.", "Use an m80fw image built for this keyboard."),
    k("image_flash_header", None, "This firmware is set up for another flash chip.", "Use an m80fw image built with firmware/build.sh hw."),
    k("image_project", None, "This firmware is not m80fw.", "Only m80fw can be installed from the app. The original firmware comes back with the guide (docs/FIRST-FLASH.md)."),
    k("image_version", None, "This firmware\u{2019}s version cannot be read.", "Use an m80fw release build."),
    k("image_test_build", None, "This is a test build that crashes on purpose.", "Never install it on the keyboard. Build with firmware/build.sh hw."),
    k("image_profile", None, "This firmware is not built for the keyboard (hw profile).", "Build with firmware/build.sh hw."),
    k("manifest_missing", None, "The firmware\u{2019}s manifest ({name}.json) is missing.", "Make it with tools/hw/preflight.sh --manifest and keep it next to the image."),
    k("manifest_mismatch", None, "The manifest does not belong to this image ({fields}).", "Make the manifest again with tools/hw/preflight.sh --manifest."),
    k("image_proto", None, "This firmware speaks app protocol {image_proto}; this app speaks {proto}.", "Use firmware that matches this app."),
    k("image_revision", Some(Refused), "This firmware does not support the keyboard\u{2019}s chip (revision {revision}).", "Use an m80fw image built for this keyboard."),
    k("same_build", None, "The keyboard already runs this build.", "Nothing to do."),
    k("older", None, "This firmware ({version}) is older than the installed one ({installed}).", "Confirm the older version to install it."),
    k("bundled_older", None, "This app\u{2019}s firmware ({version}) is older than the installed one ({installed}).", "Nothing to do. The keyboard runs newer firmware."),
    k("confirm_mismatch", None, "The firmware or the keyboard changed since you confirmed.", "Review the update again."),
    k("stock_firmware", None, "This keyboard runs its original firmware.", "Installing m80fw the first time is done with the step-by-step guide (docs/FIRST-FLASH.md)."),
    k("two_keyboards", None, "Two keyboards are connected.", "Unplug the other keyboard, then update."),
    k("two_consoles", Some(Refused), "Another Espressif device is connected.", "Unplug it, then update."),
    k("no_keyboard", None, "No keyboard is connected.", "Connect the keyboard."),
    k("unknown_keyboard", None, "The app cannot tell which keyboard this is.", "Connect it while m80fw runs on it, or use the tools in tools/hw."),
    k("console_other", Some(Refused), "The flashing port belongs to another device.", "Unplug other Espressif devices, then try again."),
    k("device_chip", Some(Refused), "This is not the keyboard\u{2019}s chip.", "Nothing was written. Unplug other Espressif devices, then try again."),
    k("device_mac", Some(Refused), "This is not the keyboard you confirmed.", "Nothing was written. Connect only that keyboard and review the update again."),
    k("device_revision", Some(Refused), "The keyboard\u{2019}s chip revision cannot be used ({revision}).", "Nothing was written. Use the tools in tools/hw."),
    k("device_flash_size", Some(Refused), "The keyboard\u{2019}s flash is not 8 MB.", "Nothing was written. Use the tools in tools/hw."),
    k("device_security", Some(Refused), "Secure boot or flash encryption is on.", "Nothing was written. The app cannot update this keyboard."),
    k("boot_region", Some(Refused), "The keyboard\u{2019}s bootloader or partition table is not the one the app knows.", "Nothing was written. Use the tools in tools/hw with your backup."),
    k("partition_table", Some(Refused), "The keyboard\u{2019}s firmware space is not where the app expects it.", "Nothing was written. Use the tools in tools/hw with your backup."),
    k("installed_stock", Some(Refused), "The keyboard has its original firmware installed.", "Nothing was written. Installing m80fw the first time is done with the guide (docs/FIRST-FLASH.md)."),
    k("installed_unknown", Some(Refused), "The keyboard\u{2019}s installed firmware cannot be read.", "Nothing was written. If an update was interrupted, use \u{201c}Write it again\u{201d}. Otherwise use the tools in tools/hw."),
    k("catch_lost_race", None, "The keyboard started too quickly.", "Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, helps."),
    k("catch_never_appeared", None, "The keyboard did not appear.", "Check that the cable is plugged into the keyboard and straight into the computer."),
    k("catch_sync_failed", None, "The keyboard did not answer.", "Nothing was written. Try again, and unplug and plug in when this asks."),
    k("catch_still_plugged", None, "The keyboard is still plugged in.", "Unplug the cable when this asks, then plug it back in."),
    k("cancelled", Some(NotFlashed), "You cancelled the update.", "Nothing was written."),
    k("cancelled_in_flash_mode", Some(NotFlashed), "You cancelled the update.", "Nothing was written. To leave flash mode, unplug the keyboard and plug it in again."),
    k("timed_out", Some(NotFlashed), "The update waited 10 minutes for you to try again.", "Nothing was written. Unplug the keyboard and plug it in; then try again."),
    k("port_busy", Some(NotFlashed), "Another program is using the keyboard\u{2019}s flashing port.", "Nothing was written. Close flashing tools (esptool, tools/hw), then try again."),
    k("sync_failed", Some(NotFlashed), "The keyboard did not answer in download mode.", "Nothing was written. Unplug the keyboard and plug it in, then try again."),
    k("watchdog", Some(NotFlashed), "The keyboard restarted before the update could start.", "Nothing was written. Try again. If it happens again, copy the details and report it."),
    k("lost", Some(NotFlashed), "The connection to the keyboard was lost before anything was written.", "Nothing was written. Unplug the keyboard and plug it in, then try again."),
    k("ended_before_write", Some(NotFlashed), "The update stopped before anything was written (the service ended).", "Nothing was written. Unplug the keyboard and plug it in."),
    k("write_lost", Some(WriteInterrupted), "The connection was lost while writing.", "Write it again. The keyboard cannot start until then, and writing it again always works."),
    k("verify_failed", Some(WriteInterrupted), "What was written does not match the firmware.", "Write it again, with another cable or port if you can."),
    k("ended_while_writing", Some(WriteInterrupted), "The service stopped while writing.", "Write it again. The keyboard cannot start until then."),
    k("not_started", Some(Stopped), "The keyboard did not start the new firmware.", "Unplug it and plug it in. If it still does not start, write the firmware again or put back the previous one."),
    k("other_build", Some(Stopped), "The keyboard runs build {build}, not {expected}.", "Copy the details and report it."),
    k("unconfirmed", Some(Stopped), "The new firmware restarted by itself.", "You can put back m80fw {previous}."),
    k("unconfirmed_no_previous", Some(Stopped), "The new firmware restarted by itself.", "Unplug it and plug it in. If it keeps restarting, write the firmware again."),
    k("not_confirmed_after_restart", Some(Stopped), "The firmware was written, but the update did not see it start.", "Connect the keyboard and the app checks it then."),
    k("updated", Some(Updated), "Updated to m80fw {version}.", ""),
    k("rehearsed", Some(Rehearsed), "The update route works; nothing was written.", ""),
];

/// The row of `kind`.
pub fn kind(kind: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.kind == kind)
}

/// The outcome's `code` and `written` (README "Outcomes").
pub fn outcome_code(o: Outcome) -> (u8, Written) {
    match o {
        Outcome::Updated => (0, Written::Yes),
        Outcome::Rehearsed => (0, Written::No),
        Outcome::Stopped => (1, Written::Yes),
        Outcome::Refused => (2, Written::No),
        Outcome::WriteInterrupted => (3, Written::Partly),
        Outcome::NotFlashed => (4, Written::No),
    }
}

/// Most bytes of a `Reason.detail`.
pub const DETAIL_MAX: usize = 512;

/// `Reason.detail` as ipc.md says: ASCII (anything else as `?`), at most [`DETAIL_MAX`] bytes.
pub fn detail(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if c.is_ascii() && (c == ' ' || !c.is_ascii_control()) { c } else { '?' })
        .collect();
    out.truncate(DETAIL_MAX);
    out
}

/// `template` with every `{name}` replaced from `vals`; a placeholder without a value stays as it is (a bug the
/// tests catch: every kind's placeholders are filled where it is made).
fn fill(template: &str, vals: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (name, v) in vals {
        out = out.replace(&format!("{{{name}}}"), v);
    }
    out
}

/// The `Reason` of `kind` with its placeholders filled and the technical `detail`. An unknown kind (a bug) keeps
/// its name as the text.
pub fn reason(kind_name: &str, detail_text: Option<&str>, vals: &[(&str, String)]) -> Reason {
    let (text, next) = match kind(kind_name) {
        Some(k) => (fill(k.text, vals), fill(k.next, vals)),
        None => {
            tracing::error!(kind = kind_name, "fw: a reason kind without texts");
            (kind_name.to_string(), String::new())
        }
    };
    debug_assert!(!text.contains('{') && !next.contains('{'), "{kind_name}: a placeholder is not filled");
    Reason {
        kind: kind_name.to_string(),
        text,
        next,
        detail: detail_text.map(detail),
    }
}

/// `-32010` messages by `data.kind` (ipc.md "Errors"; `refused` carries the first refusal's text instead).
pub fn error_message(kind: &str) -> &'static str {
    match kind {
        "busy" => "An update is already running.",
        "locked" => "The computer is locked.",
        "unavailable" => "This copy of the service cannot update firmware.",
        "not_cancellable" => "It can no longer be cancelled.",
        "bad_state" => "The update is not waiting for an answer.",
        "no_job" => "There is no such update.",
        _ => "The update was refused.",
    }
}

/// README "Problems": `fw.recovery`.
pub const RECOVERY_TITLE: &str = "The keyboard\u{2019}s firmware needs to be written again";
pub const RECOVERY_DETAIL: &str = "An update was interrupted while writing. The keyboard cannot start until the firmware is written again. Nothing else on it was changed.";
/// `fw.unconfirmed`.
pub const UNCONFIRMED_TITLE: &str = "The new firmware did not finish starting";
/// Both problems' action label.
pub const OPEN_DEVICE: &str = "Open Device";

/// `fw.unconfirmed`'s detail after a job that ended `stopped` with `kind` (`unconfirmed`, `unconfirmed_no_previous`,
/// `not_started`): `version` the job's target, `previous` the previous image kept.
pub fn unconfirmed_detail(kind: &str, version: &str, previous: Option<&str>) -> String {
    match (kind, previous) {
        ("unconfirmed", Some(p)) => {
            format!("m80fw {version} restarted by itself. You can put back m80fw {p} on the Device page.")
        }
        ("unconfirmed" | "unconfirmed_no_previous", _) => format!(
            "m80fw {version} restarted by itself. Unplug the keyboard and plug it in. If it keeps restarting, write the \
             firmware again on the Device page."
        ),
        _ => format!(
            "The keyboard did not start m80fw {version} after the update. Write it again or put back the previous \
             firmware on the Device page."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture(name: &str) -> Value {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/fw-update/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    fn placeholders(s: &str) -> Vec<String> {
        let mut out = vec![];
        let mut rest = s;
        while let Some(i) = rest.find('{') {
            let tail = &rest[i + 1..];
            let j = tail.find('}').unwrap();
            out.push(tail[..j].to_string());
            rest = &tail[j + 1..];
        }
        out
    }

    /// Every kind of `reason_kinds.json` is in the table with the same texts, outcome, code and written; and
    /// nothing else is.
    #[test]
    fn the_table_is_reason_kinds_json() {
        let f = fixture("reason_kinds.json");
        let kinds = f["kinds"].as_array().unwrap();
        assert_eq!(kinds.len(), KINDS.len());
        for (want, have) in kinds.iter().zip(KINDS) {
            assert_eq!(want["kind"], have.kind);
            assert_eq!(want["text"], have.text, "{}", have.kind);
            assert_eq!(want["next"], have.next, "{}", have.kind);
            let outcome = have.outcome.map(|o| serde_json::to_value(o).unwrap());
            assert_eq!(want["outcome"], outcome.clone().unwrap_or(Value::Null), "{}", have.kind);
            if let Some(o) = have.outcome {
                let (code, written) = outcome_code(o);
                assert_eq!(want["code"], code, "{}", have.kind);
                assert_eq!(want["written"], serde_json::to_value(written).unwrap(), "{}", have.kind);
            }
            let mut ph = placeholders(have.text);
            ph.extend(placeholders(have.next));
            ph.sort();
            ph.dedup();
            let want_ph: Vec<String> = want["placeholders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(ph, want_ph, "{}", have.kind);
        }
        for o in f["outcomes"].as_array().unwrap() {
            let outcome: Outcome = serde_json::from_value(o["outcome"].clone()).unwrap();
            let (code, written) = outcome_code(outcome);
            assert_eq!(o["code"], code);
            assert_eq!(o["written"], serde_json::to_value(written).unwrap());
        }
    }

    #[test]
    fn the_error_messages_are_the_contracts() {
        let f = fixture("reason_kinds.json");
        for e in f["errors"].as_array().unwrap() {
            let kind = e["kind"].as_str().unwrap();
            if kind != "refused" {
                assert_eq!(e["message"], error_message(kind), "{kind}");
            }
            assert_eq!(e["code"], m80_ipc::api::fw::FW_REFUSED);
        }
    }

    #[test]
    fn the_problem_texts_are_the_contracts() {
        let f = fixture("problem_cases.json");
        let rec = &f["examples"]["fw.recovery"];
        assert_eq!(rec["title"], RECOVERY_TITLE);
        assert_eq!(rec["detail"], RECOVERY_DETAIL);
        assert_eq!(rec["action"]["label"], OPEN_DEVICE);
        let un = &f["examples"]["fw.unconfirmed"];
        assert_eq!(un["title"], UNCONFIRMED_TITLE);
        assert_eq!(un["detail"], unconfirmed_detail("unconfirmed", "0.3.0", Some("0.2.0")));
        for (kind, tpl) in f["details"]["fw.unconfirmed"].as_object().unwrap() {
            let prev = (kind == "unconfirmed").then_some("{previous}");
            assert_eq!(tpl, &unconfirmed_detail(kind, "{version}", prev), "{kind}");
        }
    }

    #[test]
    fn a_reason_fills_its_placeholders_and_keeps_the_detail_ascii() {
        let r = reason("older", Some("0.2.0 \u{2190} 0.3.0"), &[("version", "0.2.0".into()), ("installed", "0.3.0".into())]);
        assert_eq!(r.text, "This firmware (0.2.0) is older than the installed one (0.3.0).");
        assert_eq!(r.detail.as_deref(), Some("0.2.0 ? 0.3.0"));
        assert!(reason("lost", Some(&"x".repeat(2000)), &[]).detail.unwrap().len() <= DETAIL_MAX);
        assert_eq!(reason("updated", None, &[("version", "0.3.0".into())]).next, "");
    }
}
