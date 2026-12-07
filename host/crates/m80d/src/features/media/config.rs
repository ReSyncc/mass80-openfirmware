//! `[media]` in `config.toml` (`docs/contracts/media/README.md` "Configuration"), validated at load.
//! The media on/off is not here: it is `[home] media` (decision M7).

use serde::{Deserialize, Serialize};

/// Where now playing comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// The platform's (macOS, Windows); any other OS: unavailable, `not_supported`.
    #[default]
    System,
    /// No source: unavailable, `source_none`.
    None,
    /// The file-driven fake (`fake_file`; cross-stack tests, never a product setting).
    Fake,
}

/// macOS: whether the read helper is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperMode {
    /// The helper, falling back to transport only.
    #[default]
    Auto,
    /// Transport only (`helper_off`): nothing is loaded into perl.
    Off,
}

/// `[media]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MediaSection {
    /// `"system"` | `"none"` | `"fake"`.
    pub source: SourceKind,
    /// macOS: `"auto"` | `"off"`.
    pub helper: HelperMode,
    /// false: never the full form; no artwork leaves the computer (or is processed).
    pub artwork: bool,
    /// App ids never shown (exact match).
    pub exclude_apps: Vec<String>,
    /// `source = "fake"` only: the file the fake source reads.
    pub fake_file: String,
}

impl Default for MediaSection {
    fn default() -> Self {
        MediaSection {
            source: SourceKind::System,
            helper: HelperMode::Auto,
            artwork: true,
            exclude_apps: Vec::new(),
            fake_file: String::new(),
        }
    }
}

/// Validator for [`crate::feature::ConfigSection`].
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: MediaSection = v.clone().try_into().map_err(|e| e.to_string())?;
    if s.source == SourceKind::Fake && s.fake_file.trim().is_empty() {
        return Err("fake_file: required with source = \"fake\"".into());
    }
    if let Some(e) = s.exclude_apps.iter().find(|a| a.trim().is_empty()) {
        return Err(format!("exclude_apps: an empty app id ({e:?})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<MediaSection, String> {
        let v: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
        let m = v.get("media").cloned().unwrap_or(toml::Value::Table(Default::default()));
        validate_section(&m)?;
        m.try_into().map_err(|e: toml::de::Error| e.to_string())
    }

    #[test]
    fn defaults_and_validation() {
        assert_eq!(parse("").unwrap(), MediaSection::default());
        let s = parse(
            "[media]\nsource = \"fake\"\nhelper = \"off\"\nartwork = false\nexclude_apps = [\"org.mozilla.firefox\"]\nfake_file = \"/tmp/x.json\"\n",
        )
        .unwrap();
        assert_eq!(s.source, SourceKind::Fake);
        assert_eq!(s.helper, HelperMode::Off);
        assert!(!s.artwork);
        assert_eq!(s.exclude_apps, ["org.mozilla.firefox"]);
        assert!(parse("[media]\nsource = \"fake\"\n").is_err());
        assert!(parse("[media]\nsource = \"magic\"\n").is_err());
        assert!(parse("[media]\nhelper = \"on\"\n").is_err());
        assert!(parse("[media]\nunknown = 1\n").is_err());
        assert!(parse("[media]\nexclude_apps = [\"\"]\n").is_err());
    }
}
