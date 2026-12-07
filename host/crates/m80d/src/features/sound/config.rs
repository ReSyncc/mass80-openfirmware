//! `[sound]` in `config.toml` (`docs/contracts/sound/README.md` "Configuration"), validated at load.
//! The two switches are not here: they are `[home] sound` and `[home] sound_level` (decision S10).

use serde::{Deserialize, Serialize};

/// Which source runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// The source `main.rs` injects (macOS, Windows); none injected: unavailable, `no_source`.
    #[default]
    System,
    /// No source: unavailable, `source_none`.
    None,
    /// The file-driven fake (`fake_file`; cross-stack tests, never a product setting).
    Fake,
}

/// `[sound]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SoundSection {
    /// `"system"` | `"none"` | `"fake"`.
    pub source: SourceKind,
    /// `source = "fake"` only: the file the fake source reads.
    pub fake_file: String,
}

/// Validator for [`crate::feature::ConfigSection`].
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: SoundSection = v.clone().try_into().map_err(|e| e.to_string())?;
    if s.source == SourceKind::Fake && s.fake_file.trim().is_empty() {
        return Err("fake_file: required with source = \"fake\"".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<SoundSection, String> {
        let v: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
        let m = v
            .get("sound")
            .cloned()
            .unwrap_or(toml::Value::Table(Default::default()));
        validate_section(&m)?;
        m.try_into().map_err(|e: toml::de::Error| e.to_string())
    }

    #[test]
    fn defaults_and_validation() {
        assert_eq!(parse("").unwrap(), SoundSection::default());
        assert_eq!(parse("").unwrap().source, SourceKind::System);
        let s = parse("[sound]\nsource = \"fake\"\nfake_file = \"/tmp/x.json\"\n").unwrap();
        assert_eq!((s.source, s.fake_file.as_str()), (SourceKind::Fake, "/tmp/x.json"));
        assert_eq!(
            parse("[sound]\nsource = \"none\"\n").unwrap().source,
            SourceKind::None
        );
        assert!(parse("[sound]\nsource = \"fake\"\n").is_err());
        assert!(parse("[sound]\nsource = \"magic\"\n").is_err());
        assert!(parse("[sound]\nunknown = 1\n").is_err());
        assert!(parse("[sound]\nsound = false\n").is_err(), "the switches are [home]'s");
    }
}
