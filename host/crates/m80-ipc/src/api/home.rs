//! `home.*` and the `home` topic: this computer's Home screen layout on the keyboard
//! (`host/docs/ipc/home.md`, contract `docs/contracts/home/ipc.md`). No method talks to the device:
//! the layout reaches it as this computer's profile section `home.cbor`.

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// This computer's Home layout ([`super::Home`]); never fails, works without a device.
    pub const HOME_GET: &str = "home.get";
    /// Sets the given members ([`super::HomeSet`]); returns the [`super::Home`] after the change.
    pub const HOME_SET: &str = "home.set";
}

/// Notification method names.
pub mod notify {
    /// The whole [`super::Home`], on subscribe and whenever it changes. Topic `home`.
    pub const HOME: &str = "home";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["home"];

/// The only strip kind of v1.
pub const KIND_STATS: &str = "stats";
/// At most this many strips (all that fit on Home without media; decision H3).
pub const MAX_WIDGETS: usize = 3;
/// A strip shows exactly this many values, left to right.
pub const KEYS_PER_STRIP: usize = 3;

/// The stat keys a strip may show, in the order the app offers them: `(key, label, hue)`; the
/// label as the keyboard shows it, the hue index 0–8 (contract README "Stats strip"). They are the
/// gaps1 contract's stat ids without `net` (decision H4).
pub const STAT_KEYS: [(&str, &str, u8); 6] = [
    ("cpu", "CPU", 6),
    ("gpu", "GPU", 7),
    ("mem", "MEM", 4),
    ("gpu_mem", "GPU MEM", 7),
    ("cpu_temp", "TEMP", 1),
    ("gpu_temp", "GPU TEMP", 1),
];

/// [`STAT_KEYS`] as `Home.stat_keys` carries them.
pub fn stat_keys() -> Vec<StatKey> {
    STAT_KEYS
        .iter()
        .map(|(key, label, hue)| StatKey {
            key: (*key).to_owned(),
            label: (*label).to_owned(),
            hue: *hue,
        })
        .collect()
}

/// True if a strip may show `key` (one of [`STAT_KEYS`]).
pub fn is_strip_key(key: &str) -> bool {
    STAT_KEYS.iter().any(|(k, _, _)| *k == key)
}

/// Result of `home.get` and `home.set`, params of the `home` notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
    /// The media widget shows on Home, and media is read on this computer at all.
    pub media: bool,
    /// The strips, in order (0–3).
    pub widgets: Vec<Widget>,
    /// The sound controls on Home, and the computer's sound is read at all (`docs/contracts/sound/`).
    pub sound: bool,
    /// The keyboard's level bar for volume changes made elsewhere.
    pub sound_level: bool,
    /// Every key a strip may show, in the order the app offers them ([`STAT_KEYS`]).
    pub stat_keys: Vec<StatKey>,
}

/// One strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Widget {
    /// `"stats"` ([`KIND_STATS`]).
    pub kind: String,
    /// Its three values, left to right (keys of [`STAT_KEYS`]; a key may appear in several columns).
    pub keys: Vec<String>,
}

/// A key a strip may show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatKey {
    /// The gaps1 contract's stat id.
    pub key: String,
    /// As the keyboard shows it.
    pub label: String,
    /// Hue index 0–8 (theme contract "Hue index").
    pub hue: u8,
}

/// Params of `home.set`: at least one member; the others keep their value.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HomeSet {
    /// The media widget (and reading media) on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<bool>,
    /// The whole list of strips (0–3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Vec<Widget>>,
    /// The sound controls on Home (and reading the computer's sound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<bool>,
    /// The keyboard's level bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_level: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stat_keys_are_the_contracts_six_in_order() {
        let v = serde_json::to_value(stat_keys()).unwrap();
        assert_eq!(
            v,
            json!([
                {"key": "cpu", "label": "CPU", "hue": 6},
                {"key": "gpu", "label": "GPU", "hue": 7},
                {"key": "mem", "label": "MEM", "hue": 4},
                {"key": "gpu_mem", "label": "GPU MEM", "hue": 7},
                {"key": "cpu_temp", "label": "TEMP", "hue": 1},
                {"key": "gpu_temp", "label": "GPU TEMP", "hue": 1}
            ])
        );
        assert!(is_strip_key("gpu_temp"));
        assert!(!is_strip_key("net"), "net is not offered in a strip (H4)");
        assert!(!is_strip_key("CPU"));
    }

    #[test]
    fn home_set_writes_only_the_members_given() {
        let p = HomeSet {
            sound: Some(false),
            ..HomeSet::default()
        };
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({"sound": false}));
        let p = HomeSet {
            widgets: Some(vec![]),
            ..HomeSet::default()
        };
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({"widgets": []}));
    }
}
