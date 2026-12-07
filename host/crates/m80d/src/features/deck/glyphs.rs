//! The keyboard's glyph sets (contract README "Labels and the keyboard's glyph set").
//!
//! Tile labels, STATE_SET `label` and `badge` are drawn in `type.mono-s` (glyph set `ascii-plus`), the
//! ACK `reason` in the toast's `type.text-m` (`latin1`). The one definition of both sets is
//! `design/tokens/core.json` (`glyph-sets`, named by `type.<role>.glyphs`); the service reads it from
//! there (embedded at build time) and does not restate it. Every code point outside the set becomes
//! one `?`; the text the person typed is kept everywhere else (`deck.get`).

use std::sync::OnceLock;

/// `design/tokens/core.json`, embedded.
const CORE_JSON: &str = include_str!("../../../../../../design/tokens/core.json");

/// One glyph set: inclusive code point ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphSet {
    /// Its name in `glyph-sets`.
    pub name: String,
    ranges: Vec<(u32, u32)>,
}

impl GlyphSet {
    /// Parses a `glyph-sets` spec such as `"U+0020-007E,U+00B0"`.
    pub fn parse(name: &str, spec: &str) -> Option<GlyphSet> {
        let mut ranges = Vec::new();
        for item in spec.split(',') {
            let item = item.trim();
            let (a, b) = match item.split_once('-') {
                Some((a, b)) => (a, Some(b)),
                None => (item, None),
            };
            let lo = u32::from_str_radix(a.strip_prefix("U+")?, 16).ok()?;
            let hi = match b {
                Some(b) => u32::from_str_radix(b.strip_prefix("U+").unwrap_or(b), 16).ok()?,
                None => lo,
            };
            ranges.push((lo, hi));
        }
        Some(GlyphSet {
            name: name.to_owned(),
            ranges,
        })
    }

    /// True if the set has `c`.
    pub fn contains(&self, c: char) -> bool {
        let c = u32::from(c);
        self.ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&c))
    }

    /// `text` with every code point outside the set replaced by `?`.
    pub fn replace(&self, text: &str) -> String {
        text.chars()
            .map(|c| if self.contains(c) { c } else { '?' })
            .collect()
    }
}

/// The glyph set of the type role `role` (`mono-s`, `text-m`) in `core`.
fn role_set(core: &serde_json::Value, role: &str) -> Option<GlyphSet> {
    let name = core["type"][role]["glyphs"].as_str()?;
    GlyphSet::parse(name, core["glyph-sets"][name].as_str()?)
}

struct Sets {
    label: GlyphSet,
    toast: GlyphSet,
}

fn sets() -> &'static Sets {
    static SETS: OnceLock<Sets> = OnceLock::new();
    SETS.get_or_init(|| {
        // The embedded file is checked by the design-token suite; a broken one is a build bug.
        let core: serde_json::Value =
            serde_json::from_str(CORE_JSON).expect("design/tokens/core.json is JSON");
        Sets {
            label: role_set(&core, "mono-s").expect("type.mono-s has a glyph set"),
            toast: role_set(&core, "text-m").expect("type.text-m has a glyph set"),
        }
    })
}

/// The set of tile labels, STATE_SET `label` and `badge` (`type.mono-s`).
pub fn label_set() -> &'static GlyphSet {
    &sets().label
}

/// The set of the toast text, for the ACK `reason` (`type.text-m`).
pub fn toast_set() -> &'static GlyphSet {
    &sets().toast
}

/// A label or badge as the keyboard gets it.
pub fn for_tile(text: &str) -> String {
    label_set().replace(text)
}

/// A reason as the keyboard's toast gets it.
pub fn for_toast(text: &str) -> String {
    toast_set().replace(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sets_come_from_the_design_tokens() {
        assert_eq!(label_set().name, "ascii-plus");
        assert_eq!(toast_set().name, "latin1");
        for c in [' ', '~', '°', '·', '—'] {
            assert!(label_set().contains(c), "{c:?}");
        }
        for c in ['é', '\u{7f}', '\u{2011}', '日'] {
            assert!(!label_set().contains(c), "{c:?}");
        }
        assert!(toast_set().contains('é') && !toast_set().contains('—'));
    }

    #[test]
    fn every_case_of_label_glyphs_json() {
        let f: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../docs/contracts/deck/fixtures/label_glyphs.json"
        ))
        .unwrap();
        assert_eq!(f["glyph_set"], label_set().name.as_str());
        let cases = f["cases"].as_array().unwrap();
        assert!(cases.len() >= 9);
        for c in cases {
            let typed = c["typed"].as_str().unwrap();
            assert_eq!(for_tile(typed), c["built"].as_str().unwrap(), "{typed:?}");
        }
    }

    #[test]
    fn reasons_are_replaced_against_latin1() {
        assert_eq!(for_toast("café — ok"), "café ? ok");
        assert_eq!(for_toast("日本"), "??");
    }
}
