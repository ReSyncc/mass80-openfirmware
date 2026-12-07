//! The profile section `theme.cbor` (`docs/contracts/theme/README.md` "Profile section"):
//! canonical CBOR (RFC 8949 §4.2.1, `m80_proto::Value::to_canonical`, which sorts the keys as
//! `c`, `v`, `id`, `sw`, `wp`, `alt`, `scheme`, `wp_rotate_s`), colours as little-endian RGB565
//! words in `COLOR_KEYS` order. The same themes always give the same bytes.
//!
//! `wp` / `wp_rotate_s` come from the imaging contract's seam (`docs/contracts/imaging/README.md`
//! "The theme section keys", S2; theme amendment T1): [`with_wallpaper`] adds them to the theme's
//! own section. With no wallpaper the section is the theme's own, byte for byte.

use m80_proto::Value;

use super::resolve::Resolved;
use crate::features::imaging::WallpaperKeys;

/// `v`: the section layout version.
pub const SECTION_VERSION: i128 = 1;
/// Size limit of the section file.
pub const MAX_BYTES: usize = 8192;
/// Most user themes carried in `alt`.
pub const ALT_MAX: usize = 8;

fn text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

/// `id`, `scheme`, `sw` and `c` of a theme.
fn theme_fields(r: &Resolved) -> Vec<(Value, Value)> {
    let c: Vec<u8> = r.words().iter().flat_map(|w| w.to_le_bytes()).collect();
    vec![
        (text("id"), text(&r.id)),
        (text("scheme"), Value::Integer(i128::from(r.scheme))),
        (
            text("sw"),
            Value::Array(r.switches.iter().map(|s| Value::Integer(i128::from(*s))).collect()),
        ),
        (text("c"), Value::Bytes(c)),
    ]
}

/// The section for `active` with `alt` (at most [`ALT_MAX`] user themes, the caller's order: by
/// id). An empty `alt` writes no `alt` key.
pub fn encode(active: &Resolved, alt: &[&Resolved]) -> Vec<u8> {
    let mut m = vec![(text("v"), Value::Integer(SECTION_VERSION))];
    m.extend(theme_fields(active));
    if !alt.is_empty() {
        let entries = alt
            .iter()
            .take(ALT_MAX)
            .map(|a| {
                let mut e = vec![(text("name"), text(&a.name))];
                e.extend(theme_fields(a));
                Value::Map(e)
            })
            .collect();
        m.push((text("alt"), Value::Array(entries)));
    }
    Value::Map(m).to_canonical()
}

/// `section` (the theme's own, from [`encode`]) with the wallpaper keys of `keys`: `wp` (the SHA-256 of each
/// device file, in rotation order) when at least one entry is given, and `wp_rotate_s` when `wp` is written
/// and the rotation is not 0. With no entry the bytes are returned unchanged.
pub fn with_wallpaper(section: &[u8], keys: &WallpaperKeys) -> Vec<u8> {
    if keys.wp.is_empty() {
        return section.to_vec();
    }
    let Ok(Value::Map(mut m)) = Value::decode_exact(section) else {
        // (never: `section` is this module's own canonical map)
        return section.to_vec();
    };
    m.push((
        text("wp"),
        Value::Array(keys.wp.iter().map(|h| Value::Bytes(h.to_vec())).collect()),
    ));
    if keys.rotate_s != 0 {
        m.push((text("wp_rotate_s"), Value::Integer(i128::from(keys.rotate_s))));
    }
    Value::Map(m).to_canonical()
}

#[cfg(test)]
mod wallpaper_tests {
    use std::path::PathBuf;

    use serde_json::Value as Json;

    use super::*;

    fn fixture(rel: &str) -> Json {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").join(rel);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    fn bytes(v: &Json) -> Vec<u8> {
        m80_proto::from_hex(v.as_str().unwrap()).unwrap()
    }

    fn keys(f: &Json) -> WallpaperKeys {
        WallpaperKeys {
            wp: f["wp"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| bytes(h).try_into().unwrap())
                .collect(),
            rotate_s: f["rotate_s"].as_u64().unwrap() as u32,
            assets: vec![],
        }
    }

    /// The imaging contract's examples: graphite's section plus two entries rotating hourly, and one
    /// entry with no rotation; no entry gives graphite's section byte for byte.
    #[test]
    fn wallpaper_keys_are_added_byte_exact() {
        let graphite = bytes(&fixture("docs/contracts/theme/fixtures/section_graphite.json")["cbor_hex"]);
        for name in ["section_theme_wp", "section_theme_wp_single"] {
            let f = fixture(&format!("docs/contracts/imaging/fixtures/{name}.json"));
            assert_eq!(f["base"], "section_graphite");
            assert_eq!(with_wallpaper(&graphite, &keys(&f)), bytes(&f["cbor_hex"]), "{name}");
        }
        assert_eq!(with_wallpaper(&graphite, &WallpaperKeys::default()), graphite);
        let no_entry = WallpaperKeys {
            rotate_s: 3600,
            ..WallpaperKeys::default()
        };
        assert_eq!(with_wallpaper(&graphite, &no_entry), graphite);
    }
}
