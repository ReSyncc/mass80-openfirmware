//! The rules `home.set`, the profile part and `[home]` share (`docs/contracts/home/ipc.md`
//! "Errors"), the `Home` IPC value, and the profile section `home.cbor` (README "The profile
//! section").

use m80_ipc::api::home::{self as api, is_strip_key, KEYS_PER_STRIP, KIND_STATS, MAX_WIDGETS};
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::Value as Cbor;
use serde_json::{json, Map, Value};

use super::layout::{HomeLayout, Widget};

/// `v` of `home.cbor`.
pub const VERSION: u64 = 1;
/// `-32602` message when no member is given (`data.key` `params`).
pub const NOTHING_GIVEN: &str = "give media, widgets, sound or sound_level";
/// `-32602` message for more than [`MAX_WIDGETS`] strips (`data.key` `widgets`).
pub const TOO_MANY: &str = "at most 3 widgets";

/// The members `home.set` and the profile part know; `clock_12h` (an older client's or archive's)
/// is accepted and ignored (clock contract N1).
const IGNORED: &str = "clock_12h";

/// A refused value: the offending member (`data.key`, e.g. `widgets[0].keys[1]`) and the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// `data.key`.
    pub key: String,
    /// For people.
    pub message: String,
}

impl Refusal {
    fn new(key: impl Into<String>, message: impl Into<String>) -> Refusal {
        Refusal {
            key: key.into(),
            message: message.into(),
        }
    }

    /// The `-32602` error with `data.key`.
    pub fn to_rpc(&self) -> ErrorObject {
        ErrorObject::new(code::INVALID_PARAMS, self.message.clone())
            .with_data(json!({ "key": self.key }))
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.key, self.message)
    }
}

/// The strips of a `widgets` value: 0–3 entries, each `kind` `"stats"` with exactly three keys of
/// the six strip keys (a key may appear in several columns). Checked in that order (the count
/// first), entry by entry; other members of an entry are ignored.
pub fn check_widgets(v: &Value) -> Result<Vec<Widget>, Refusal> {
    let list = v
        .as_array()
        .ok_or_else(|| Refusal::new("widgets", "widgets must be a list"))?;
    if list.len() > MAX_WIDGETS {
        return Err(Refusal::new("widgets", TOO_MANY));
    }
    let mut out = Vec::with_capacity(list.len());
    for (i, entry) in list.iter().enumerate() {
        if entry.get("kind").and_then(Value::as_str) != Some(KIND_STATS) {
            return Err(Refusal::new(
                format!("widgets[{i}].kind"),
                format!("kind must be {KIND_STATS:?}"),
            ));
        }
        let keys = entry
            .get("keys")
            .and_then(Value::as_array)
            .filter(|k| k.len() == KEYS_PER_STRIP)
            .ok_or_else(|| {
                Refusal::new(
                    format!("widgets[{i}].keys"),
                    format!("keys must hold exactly {KEYS_PER_STRIP} stat keys"),
                )
            })?;
        let mut ks = Vec::with_capacity(KEYS_PER_STRIP);
        for (j, k) in keys.iter().enumerate() {
            match k.as_str() {
                Some(s) if is_strip_key(s) => ks.push(s.to_owned()),
                Some("net") => {
                    return Err(Refusal::new(
                        format!("widgets[{i}].keys[{j}]"),
                        "stat key \"net\" is not offered in a strip",
                    ))
                }
                _ => {
                    return Err(Refusal::new(
                        format!("widgets[{i}].keys[{j}]"),
                        format!("unknown stat key {k}"),
                    ))
                }
            }
        }
        out.push(Widget {
            kind: KIND_STATS.to_owned(),
            keys: ks,
        });
    }
    Ok(out)
}

/// The members given in a `home.set` params object or a profile part, checked (`media`, `sound`,
/// `sound_level`, then `widgets`); unknown members are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Members {
    /// `media`.
    pub media: Option<bool>,
    /// `widgets`.
    pub widgets: Option<Vec<Widget>>,
    /// `sound`.
    pub sound: Option<bool>,
    /// `sound_level`.
    pub sound_level: Option<bool>,
    /// At least one known member was given (`clock_12h` counts: alone, it changes nothing).
    pub any: bool,
}

impl Members {
    /// `base` with the members given.
    pub fn apply(self, base: &HomeLayout) -> HomeLayout {
        HomeLayout {
            media: self.media.unwrap_or(base.media),
            widgets: self.widgets.unwrap_or_else(|| base.widgets.clone()),
            sound: self.sound.unwrap_or(base.sound),
            sound_level: self.sound_level.unwrap_or(base.sound_level),
        }
    }
}

/// Checks the members of `o` ([`Members`]).
pub fn parse_members(o: &Map<String, Value>) -> Result<Members, Refusal> {
    let flag = |name: &str| -> Result<Option<bool>, Refusal> {
        match o.get(name) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(Refusal::new(name, format!("{name} must be true or false"))),
        }
    };
    let media = flag("media")?;
    let sound = flag("sound")?;
    let sound_level = flag("sound_level")?;
    let widgets = o.get("widgets").map(check_widgets).transpose()?;
    let any = ["media", "widgets", "sound", "sound_level", IGNORED]
        .iter()
        .any(|k| o.contains_key(*k));
    Ok(Members {
        media,
        widgets,
        sound,
        sound_level,
        any,
    })
}

/// `home.set` params against `current`: the layout after the change. At least one member; absent
/// or `null` params count as `{}`. Every refusal is `-32602` with `data.key`.
pub fn apply_params(current: &HomeLayout, params: Option<&Value>) -> Result<HomeLayout, ErrorObject> {
    let empty = Map::new();
    let o = match params {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(o)) => o,
        Some(_) => return Err(Refusal::new("params", "params must be an object").to_rpc()),
    };
    let m = parse_members(o).map_err(|r| r.to_rpc())?;
    if !m.any {
        return Err(Refusal::new("params", NOTHING_GIVEN).to_rpc());
    }
    Ok(m.apply(current))
}

/// The profile part `home` (`{"media", "widgets", "sound", "sound_level"}`, `home.set`'s rules):
/// the layout it describes; a member it lacks is the default's (a part is a whole layout). The
/// error names the offending member.
pub fn parse_part(part: &Value) -> Result<HomeLayout, String> {
    let o = part
        .as_object()
        .ok_or("the home part is not a JSON object")?;
    let m = parse_members(o).map_err(|r| r.to_string())?;
    if !m.any {
        return Err(format!("the home part has no member ({NOTHING_GIVEN})"));
    }
    Ok(m.apply(&HomeLayout::default()))
}

/// The profile part of `l` (what `profile.export` writes for it).
pub fn part_of(l: &HomeLayout) -> Value {
    json!({
        "media": l.media,
        "widgets": l.widgets,
        "sound": l.sound,
        "sound_level": l.sound_level,
    })
}

/// `home.get`'s result (and the `home` notification's params) for `l`.
pub fn home_of(l: &HomeLayout) -> api::Home {
    api::Home {
        media: l.media,
        widgets: l
            .widgets
            .iter()
            .map(|w| api::Widget {
                kind: w.kind.clone(),
                keys: w.keys.clone(),
            })
            .collect(),
        sound: l.sound,
        sound_level: l.sound_level,
        stat_keys: api::stat_keys(),
    }
}

/// The canonical CBOR of `home.cbor` for `l`: `{"v": 1, "media": bool, "widgets": [{"keys":
/// [text], "kind": "stats"}]}`, every key written, `widgets` possibly empty; neither `sound` nor
/// `sound_level` (they reach the keyboard over channel 9) nor `h12` (clock contract N1).
pub fn section_bytes(l: &HomeLayout) -> Vec<u8> {
    let widgets = l
        .widgets
        .iter()
        .map(|w| {
            Cbor::Map(vec![
                (Cbor::text("kind"), Cbor::text(w.kind.as_str())),
                (
                    Cbor::text("keys"),
                    Cbor::Array(w.keys.iter().map(|k| Cbor::text(k.as_str())).collect()),
                ),
            ])
        })
        .collect();
    Cbor::Map(vec![
        (Cbor::text("v"), Cbor::Integer(i128::from(VERSION))),
        (Cbor::text("media"), Cbor::Bool(l.media)),
        (Cbor::text("widgets"), Cbor::Array(widgets)),
    ])
    .to_canonical()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(keys: &[&str]) -> Widget {
        Widget {
            kind: "stats".into(),
            keys: keys.iter().map(|k| (*k).to_string()).collect(),
        }
    }

    fn key_of(e: &ErrorObject) -> String {
        assert_eq!(e.code, code::INVALID_PARAMS, "{e:?}");
        e.data.as_ref().unwrap()["key"].as_str().unwrap().to_owned()
    }

    #[test]
    fn params_are_merged_with_the_current_layout() {
        let cur = HomeLayout::default();
        let l = apply_params(&cur, Some(&json!({"media": false}))).unwrap();
        assert_eq!(l, HomeLayout { media: false, ..cur.clone() });
        let l = apply_params(
            &cur,
            Some(&json!({"widgets": [{"kind": "stats", "keys": ["cpu", "cpu", "gpu_temp"], "x": 1}], "zzz": 1})),
        )
        .unwrap();
        assert_eq!(l.widgets, [strip(&["cpu", "cpu", "gpu_temp"])], "repeats allowed, unknown members ignored");
        let l = apply_params(&cur, Some(&json!({"sound": false, "sound_level": false}))).unwrap();
        assert_eq!((l.sound, l.sound_level, l.media), (false, false, true));
        // an older client's clock_12h is ignored: alone it changes nothing
        assert_eq!(apply_params(&cur, Some(&json!({"clock_12h": true}))).unwrap(), cur);
        assert_eq!(
            apply_params(&cur, Some(&json!({"clock_12h": "yes", "media": false}))).unwrap(),
            HomeLayout { media: false, ..cur.clone() }
        );
    }

    #[test]
    fn every_refusal_names_its_key() {
        let cur = HomeLayout::default();
        let ok = json!({"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]});
        for (p, key) in [
            (json!({}), "params"),
            (json!({"zzz": 1}), "params"),
            (json!({"media": 1}), "media"),
            (json!({"media": null}), "media"),
            (json!({"sound": "on"}), "sound"),
            (json!({"sound_level": 0}), "sound_level"),
            (json!({"media": 1, "widgets": 7}), "media"),
            (json!({"widgets": 7}), "widgets"),
            (json!({"widgets": {"kind": "stats"}}), "widgets"),
            (json!({"widgets": [ok, ok, ok, ok]}), "widgets"),
            (json!({"widgets": [7]}), "widgets[0].kind"),
            (json!({"widgets": [ok, {"kind": "timer", "keys": ["cpu", "mem", "gpu"]}]}), "widgets[1].kind"),
            (json!({"widgets": [{"kind": 3, "keys": ["cpu", "mem", "gpu"]}]}), "widgets[0].kind"),
            (json!({"widgets": [{"keys": ["cpu", "mem", "gpu"]}]}), "widgets[0].kind"),
            (json!({"widgets": [{"kind": "stats"}]}), "widgets[0].keys"),
            (json!({"widgets": [{"kind": "stats", "keys": "cpu"}]}), "widgets[0].keys"),
            (json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem"]}]}), "widgets[0].keys"),
            (json!({"widgets": [{"kind": "stats", "keys": ["cpu", "mem", "gpu", "gpu_mem"]}]}), "widgets[0].keys"),
            (json!({"widgets": [ok, {"kind": "stats", "keys": ["cpu", "mem", "net"]}]}), "widgets[1].keys[2]"),
            (json!({"widgets": [{"kind": "stats", "keys": ["cpu", "net_up", "mem"]}]}), "widgets[0].keys[1]"),
            (json!({"widgets": [{"kind": "stats", "keys": [5, "cpu", "mem"]}]}), "widgets[0].keys[0]"),
            (json!({"widgets": [{"kind": "stats", "keys": ["CPU", "cpu", "mem"]}]}), "widgets[0].keys[0]"),
        ] {
            let e = apply_params(&cur, Some(&p)).unwrap_err();
            assert_eq!(key_of(&e), key, "{p}");
        }
        assert_eq!(key_of(&apply_params(&cur, None).unwrap_err()), "params");
        assert_eq!(key_of(&apply_params(&cur, Some(&Value::Null)).unwrap_err()), "params");
        assert_eq!(key_of(&apply_params(&cur, Some(&json!([1]))).unwrap_err()), "params");
        let e = apply_params(&cur, Some(&json!({"widgets": [ok, ok, ok, ok]}))).unwrap_err();
        assert_eq!(e.message, TOO_MANY);
        let e = apply_params(
            &cur,
            Some(&json!({"widgets": [{"kind": "stats", "keys": ["cpu", "net_up", "mem"]}]})),
        )
        .unwrap_err();
        assert_eq!(e.message, "unknown stat key \"net_up\"");
    }

    #[test]
    fn parts_are_whole_layouts() {
        let l = HomeLayout {
            media: false,
            widgets: vec![strip(&["gpu", "gpu_mem", "gpu_temp"])],
            sound: false,
            sound_level: true,
        };
        assert_eq!(parse_part(&part_of(&l)).unwrap(), l);
        assert_eq!(
            parse_part(&json!({"sound": false})).unwrap(),
            HomeLayout { sound: false, ..HomeLayout::default() },
            "a member it lacks is the default's"
        );
        assert_eq!(
            parse_part(&json!({"media": true, "clock_12h": true, "widgets": []})).unwrap(),
            HomeLayout::default()
        );
        for (bad, names) in [
            (json!([]), "not a JSON object"),
            (json!({}), "no member"),
            (json!({"media": "off"}), "media"),
            (json!({"widgets": [{"kind": "stats", "keys": ["cpu", "fan", "mem"]}]}), "widgets[0].keys[1]"),
        ] {
            let e = parse_part(&bad).unwrap_err();
            assert!(e.contains(names), "{bad}: {e}");
        }
    }

    #[test]
    fn the_section_has_every_key_but_the_sound_switches() {
        let d = HomeLayout::default();
        assert_eq!(
            m80_proto::to_hex(&section_bytes(&d)),
            "a3617601656d65646961f5677769646765747380"
        );
        let quiet = HomeLayout { sound: false, sound_level: false, ..d.clone() };
        assert_eq!(section_bytes(&quiet), section_bytes(&d));
        // three strips with the longest keys stay far below the 1024-byte allocation
        let big = HomeLayout {
            widgets: vec![strip(&["gpu_temp", "gpu_temp", "gpu_temp"]); 3],
            ..d
        };
        assert!(section_bytes(&big).len() < 256);
    }

    #[test]
    fn home_carries_the_layout_and_the_six_keys() {
        let l = HomeLayout {
            widgets: vec![strip(&["cpu", "mem", "cpu_temp"])],
            ..HomeLayout::default()
        };
        let v = serde_json::to_value(home_of(&l)).unwrap();
        assert_eq!(v["widgets"], json!([{"kind": "stats", "keys": ["cpu", "mem", "cpu_temp"]}]));
        assert_eq!(v["stat_keys"].as_array().unwrap().len(), 6);
        assert_eq!((v["media"].clone(), v["sound"].clone()), (json!(true), json!(true)));
    }
}
