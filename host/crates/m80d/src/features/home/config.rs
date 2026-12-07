//! `[home]` in `config.toml` (`docs/contracts/home/README.md` "On the computer"), validated at load:
//!
//! ```toml
//! [home]
//! media = true            # the media widget (and reading media) on this computer
//! sound = true            # the sound controls on Home and reading the computer's sound
//! sound_level = true      # the keyboard's level bar for volume changes made elsewhere
//! widgets = [ { kind = "stats", keys = ["cpu", "mem", "cpu_temp"] } ]
//! ```
//!
//! Absent keys take the defaults (decision H5). An invalid section (an unknown key, a value of the
//! wrong type, more than three strips, a kind other than `stats`, not three keys, a key no strip
//! shows) is reported at load: the configuration is refused, as every feature section's is, with
//! the offending member named; a feature built from a configuration that was not validated uses
//! the defaults. An older config's `clock_12h` is accepted and ignored (clock contract N1); the
//! service never writes it.

use serde::{Deserialize, Serialize};

use super::layout::HomeLayout;
use super::rules;

/// The config section: `[home]`.
pub const SECTION: &str = "home";

/// One strip as written in `[home] widgets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetEntry {
    /// `"stats"`.
    pub kind: String,
    /// Three stat keys.
    pub keys: Vec<String>,
}

/// `[home]` as written in `config.toml`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeSection {
    /// The media widget (and reading media); absent: on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<bool>,
    /// The sound controls on Home (and reading the computer's sound); absent: on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<bool>,
    /// The keyboard's level bar; absent: on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_level: Option<bool>,
    /// The strips, in order; absent: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Vec<WidgetEntry>>,
    /// An older config's 12-hour switch: accepted and ignored, never written.
    #[serde(default, skip_serializing)]
    pub clock_12h: Option<toml::Value>,
}

/// The keys `[home]` may hold.
const KEYS: [&str; 5] = ["media", "sound", "sound_level", "widgets", "clock_12h"];

/// Validator of `[home]` ([`crate::feature::ConfigSection`]).
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    from_section(v).map(drop)
}

/// The layout a `[home]` value describes (a key it lacks is the default's): only [`KEYS`], each
/// checked by `home.set`'s rules ([`rules::parse_members`], which names the offending member, e.g.
/// `widgets[0].keys[1]`).
pub fn from_section(v: &toml::Value) -> Result<HomeLayout, String> {
    let t = v.as_table().ok_or("must be a table")?;
    if let Some(k) = t.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(format!(
            "unknown key `{k}`, expected one of `media`, `sound`, `sound_level`, `widgets`"
        ));
    }
    let j = serde_json::to_value(v).map_err(|e| e.to_string())?;
    let o = j.as_object().ok_or("must be a table")?;
    let m = rules::parse_members(o).map_err(|r| r.to_string())?;
    Ok(m.apply(&HomeLayout::default()))
}

/// `[home]` for `l`: every key written (no `clock_12h`).
pub fn to_section(l: &HomeLayout) -> HomeSection {
    HomeSection {
        media: Some(l.media),
        sound: Some(l.sound),
        sound_level: Some(l.sound_level),
        widgets: Some(
            l.widgets
                .iter()
                .map(|w| WidgetEntry {
                    kind: w.kind.clone(),
                    keys: w.keys.clone(),
                })
                .collect(),
        ),
        clock_12h: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::features::home::layout::Widget;

    fn layout_of(text: &str) -> Result<HomeLayout, String> {
        let cfg = Config::parse(text, "test").map_err(|e| e.to_string())?;
        cfg.features.get(SECTION).map_or(Ok(HomeLayout::default()), from_section)
    }

    #[test]
    fn the_contracts_example_and_absent_keys() {
        let l = layout_of(
            "[home]\nmedia = true\nsound = true\nsound_level = true\n\
             widgets = [ { kind = \"stats\", keys = [\"cpu\", \"mem\", \"cpu_temp\"] } ]\n",
        )
        .unwrap();
        assert_eq!(
            l,
            HomeLayout {
                widgets: vec![Widget {
                    kind: "stats".into(),
                    keys: vec!["cpu".into(), "mem".into(), "cpu_temp".into()],
                }],
                ..HomeLayout::default()
            }
        );
        assert_eq!(layout_of("").unwrap(), HomeLayout::default());
        assert_eq!(layout_of("[home]\n").unwrap(), HomeLayout::default());
        assert_eq!(
            layout_of("[home]\nsound_level = false\n").unwrap(),
            HomeLayout { sound_level: false, ..HomeLayout::default() }
        );
        // an older config's clock_12h is accepted and ignored
        assert_eq!(layout_of("[home]\nclock_12h = true\n").unwrap(), HomeLayout::default());
    }

    #[test]
    fn an_invalid_section_is_reported_naming_the_member() {
        let strip = "{ kind = \"stats\", keys = [\"cpu\", \"mem\", \"cpu_temp\"] }";
        for (text, names) in [
            ("[home]\nzzz = 1\n".to_string(), "zzz"),
            ("[home]\nmedia = 1\n".to_string(), "media"),
            ("[home]\nsound = \"on\"\n".to_string(), "sound"),
            (format!("[home]\nwidgets = [{strip}, {strip}, {strip}, {strip}]\n"), "at most 3 widgets"),
            ("[home]\nwidgets = [ { kind = \"stats\", keys = [\"cpu\", \"fan\", \"mem\"] } ]\n".into(), "widgets[0].keys[1]"),
            ("[home]\nwidgets = [ { kind = \"stats\", keys = [\"cpu\", \"net\", \"mem\"] } ]\n".into(), "widgets[0].keys[1]"),
            ("[home]\nwidgets = [ { kind = \"timer\", keys = [\"cpu\", \"mem\", \"gpu\"] } ]\n".into(), "widgets[0].kind"),
            ("[home]\nwidgets = [ { kind = \"stats\", keys = [\"cpu\", \"mem\"] } ]\n".into(), "widgets[0].keys"),
            ("[home]\nwidgets = { kind = \"stats\" }\n".into(), "widgets"),
            ("[home.media]\nx = 1\n".into(), "media"),
        ] {
            let e = Config::parse(&text, "t").unwrap_err().to_string();
            assert!(e.contains("[home]") && e.contains(names), "{text}: {e}");
        }
    }

    #[test]
    fn the_section_round_trips_without_clock_12h() {
        let l = HomeLayout {
            media: false,
            widgets: vec![
                Widget { kind: "stats".into(), keys: vec!["gpu".into(), "gpu".into(), "mem".into()] },
                Widget { kind: "stats".into(), keys: vec!["cpu".into(), "mem".into(), "cpu_temp".into()] },
            ],
            sound: true,
            sound_level: false,
        };
        let v = toml::Value::try_from(to_section(&l)).unwrap();
        assert_eq!(from_section(&v).unwrap(), l);
        let text = toml::to_string(&to_section(&HomeLayout::default())).unwrap();
        assert!(!text.contains("clock_12h"), "{text}");
        assert!(text.contains("widgets = []"), "every key written: {text}");
    }
}
