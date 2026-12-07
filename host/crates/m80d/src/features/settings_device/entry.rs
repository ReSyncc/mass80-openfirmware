//! The activity kind **`keyboard_setting`** (`docs/contracts/gaps1/README.md` "Row 4", "Activity kinds"): one
//! entry per answered report a person made on the keyboard: applied (`ok`), refused by the owning feature
//! (`rejected`) or with no owner (`unknown_key`). A report answered `busy` (the device sends it again) or
//! `bad_payload` (not a person's change) adds none.
//!
//! The title names the change ("Theme picked on the keyboard"); the detail is the value in words when applied
//! (`paper`, `for 1 h`, `55%`), `Refused: <reason>` when refused, `Not applied` without an owner; `data` is the
//! report log entry without its time (`{"key", "value", "outcome", "reason"}`). Setting values are allowed in
//! the history (README "Never recorded" lists what is not).

use m80_ipc::api::settings_device::{Outcome, Report};
use serde_json::{json, Value};

use crate::features::activity::NewEntry;

/// The activity kind (owner: settings_device).
pub const KIND: &str = "keyboard_setting";

/// The entry of an answered report, or None for an outcome that is not recorded.
pub fn entry(r: &Report) -> Option<NewEntry> {
    let detail = match r.outcome {
        Outcome::Ok => value_words(&r.key, &r.value),
        Outcome::Rejected => format!("Refused: {}", r.reason.as_deref().unwrap_or_default()),
        Outcome::UnknownKey => "Not applied".into(),
        Outcome::BadPayload | Outcome::Busy => return None,
    };
    Some(NewEntry {
        kind: KIND,
        title: title(&r.key, &r.value),
        detail,
        data: Some(json!({
            "key": r.key,
            "value": r.value,
            "outcome": r.outcome,
            "reason": r.reason,
        })),
    })
}

/// What was changed, in words.
fn title(key: &str, value: &Value) -> String {
    match key {
        "theme" => "Theme picked on the keyboard".into(),
        "brightness" => "Brightness set on the keyboard".into(),
        "power.override" => match value.get("mode").and_then(Value::as_str) {
            Some("awake") => "Keep awake set on the keyboard".into(),
            Some("sleep") => "Sleep now on the keyboard".into(),
            Some("none") => "Keep awake turned off on the keyboard".into(),
            _ => format!("{key} changed on the keyboard"),
        },
        _ => format!("{key} changed on the keyboard"),
    }
}

/// An applied value in words: a theme id as it is, a brightness as `55%`, Keep awake's time as `for 1 h`
/// (nothing for Sleep now and Keep awake off: the title says it); any other value as text.
fn value_words(key: &str, value: &Value) -> String {
    match (key, value) {
        ("brightness", Value::Number(n)) if n.is_u64() => format!("{n}%"),
        ("power.override", Value::Object(o)) => match (
            o.get("mode").and_then(Value::as_str),
            o.get("for_s").and_then(Value::as_u64),
        ) {
            (Some("awake"), Some(s)) => format!("for {}", duration_words(s)),
            (Some(_), _) => String::new(),
            (None, _) => plain_words(value),
        },
        _ => plain_words(value),
    }
}

/// A value as text: text as it is, `on` / `off`, a number, nothing for null, else compact JSON.
fn plain_words(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "on".into(),
        Value::Bool(false) => "off".into(),
        Value::Null => String::new(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// `1 h`, `30 min`, `1 h 30 min` (to the nearest minute), `45 s` under a minute.
fn duration_words(secs: u64) -> String {
    if secs < 60 {
        return format!("{secs} s");
    }
    let minutes = (secs + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn report(key: &str, value: Value, outcome: Outcome, reason: Option<&str>) -> Report {
        Report {
            t_ms: 1,
            key: key.into(),
            value,
            outcome,
            reason: reason.map(str::to_owned),
        }
    }

    /// Every `keyboard_setting` example of `fixtures/activity_kinds.json`, from the report it describes.
    #[test]
    fn the_fixture_entries() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/gaps1/fixtures/activity_kinds.json");
        let all: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        let examples = all["keyboard_setting"].as_array().unwrap();
        assert!(!examples.is_empty());
        for x in examples {
            let d = &x["data"];
            let r: Report = serde_json::from_value(json!({
                "t_ms": 1, "key": d["key"], "value": d["value"],
                "outcome": d["outcome"], "reason": d["reason"],
            }))
            .unwrap();
            let e = entry(&r).unwrap();
            assert_eq!(e.kind, x["kind"].as_str().unwrap());
            assert_eq!(e.title, x["title"].as_str().unwrap(), "{x}");
            assert_eq!(e.detail, x["detail"].as_str().unwrap(), "{x}");
            assert_eq!(e.data.as_ref(), Some(d), "{x}");
        }
    }

    #[test]
    fn titles_and_details() {
        let e = |key: &str, value: Value, outcome: Outcome, reason: Option<&str>| {
            let e = entry(&report(key, value, outcome, reason)).unwrap();
            (e.title, e.detail)
        };
        assert_eq!(
            e("theme", json!("paper"), Outcome::Ok, None),
            ("Theme picked on the keyboard".into(), "paper".into())
        );
        assert_eq!(
            e("brightness", json!(55), Outcome::UnknownKey, None),
            ("Brightness set on the keyboard".into(), "Not applied".into())
        );
        assert_eq!(
            e("brightness", json!(101), Outcome::Rejected, Some("not a brightness")),
            (
                "Brightness set on the keyboard".into(),
                "Refused: not a brightness".into()
            )
        );
        assert_eq!(
            e("power.override", json!({"mode": "sleep"}), Outcome::Ok, None),
            ("Sleep now on the keyboard".into(), String::new())
        );
        assert_eq!(
            e("power.override", json!({"mode": "none"}), Outcome::Ok, None),
            ("Keep awake turned off on the keyboard".into(), String::new())
        );
        assert_eq!(
            e(
                "power.override",
                json!({"mode": "awake", "for_s": 5400}),
                Outcome::Ok,
                None
            ),
            ("Keep awake set on the keyboard".into(), "for 1 h 30 min".into())
        );
        assert_eq!(
            e("power.override", json!("odd"), Outcome::Rejected, Some("not supported")),
            (
                "power.override changed on the keyboard".into(),
                "Refused: not supported".into()
            )
        );
        assert_eq!(
            e("clock.h12", json!(true), Outcome::Ok, None),
            ("clock.h12 changed on the keyboard".into(), "on".into())
        );
        assert_eq!(
            e("power.unlinked_off_s", json!(600), Outcome::Ok, None),
            ("power.unlinked_off_s changed on the keyboard".into(), "600".into())
        );
        assert!(entry(&report("theme", json!("x"), Outcome::Busy, None)).is_none());
        assert!(entry(&report("", Value::Null, Outcome::BadPayload, None)).is_none());
    }

    #[test]
    fn durations_in_words() {
        assert_eq!(duration_words(3600), "1 h");
        assert_eq!(duration_words(3597), "1 h", "seconds lost on the way round off");
        assert_eq!(duration_words(1800), "30 min");
        assert_eq!(duration_words(5400), "1 h 30 min");
        assert_eq!(duration_words(45), "45 s");
        assert_eq!(duration_words(2_592_000), "720 h");
    }
}
