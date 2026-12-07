//! Resolution (`docs/contracts/theme/README.md` "Resolution", normative): a structurally valid
//! source → the flat resolved theme, exactly as the reference `design/tools/m80design/resolve.py`.

use std::collections::BTreeMap;

use m80_ipc::api::theme::{ResolvedTheme, Switches};

use super::color::{self, Rgb};
use super::source::{Parsed, COLOR_KEYS, NEUTRAL_KEYS, SCHEMES, SWITCHES, TOKEN_COUNT};

/// `hue-<n>-fill` = this percentage of the hue mixed into `surface`.
pub const FILL_PCT: u32 = 19;
/// `hue-<n>-edge` = this percentage of the hue mixed into `surface`.
pub const EDGE_PCT: u32 = 36;

/// A resolved theme: every colour snapped to RGB565 and expanded back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// Theme id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `scheme` wire index (0 dark, 1 light).
    pub scheme: u8,
    /// Switch wire indexes `[tile-style, radius, bar-style, typeface]`.
    pub switches: [u8; 4],
    /// The 49 colours in `COLOR_KEYS` order, snapped.
    pub colors: [Rgb; TOKEN_COUNT],
    /// The source's `default-wallpaper`.
    pub default_wallpaper: Option<String>,
}

fn neutral(p: &Parsed, key: &str) -> Rgb {
    p.neutrals[NEUTRAL_KEYS.iter().position(|k| *k == key).unwrap_or(0)]
}

/// Resolves a structurally valid source: table, per-hue derivation from the source values as
/// written, overrides (nothing re-derived), then RGB565 snapping.
pub fn resolve(p: &Parsed) -> Resolved {
    let mut c = [[0u8; 3]; TOKEN_COUNT];
    c[..12].copy_from_slice(&p.neutrals);
    c[12] = p.accent;
    c[13] = p.on_accent;
    c[14..17].copy_from_slice(&p.status);
    let (s, b, t) = (neutral(p, "surface"), neutral(p, "bg"), neutral(p, "text"));
    for (i, &h) in p.hues.iter().enumerate() {
        let base = 13 + 4 * (i + 1);
        c[base] = h;
        c[base + 1] = color::mix(h, s, FILL_PCT);
        c[base + 2] = color::mix(h, s, EDGE_PCT);
        c[base + 3] = if color::contrast(t, h) > color::contrast(b, h) {
            t
        } else {
            b
        };
    }
    for &(token, v) in &p.overrides {
        c[token] = v;
    }
    for v in &mut c {
        *v = color::snap(*v);
    }
    Resolved {
        id: p.id.clone(),
        name: p.name.clone(),
        scheme: p.scheme,
        switches: p.switches,
        colors: c,
        default_wallpaper: p.default_wallpaper.clone(),
    }
}

impl Resolved {
    /// `dark` | `light`.
    pub fn scheme_name(&self) -> &'static str {
        SCHEMES[usize::from(self.scheme).min(SCHEMES.len() - 1)]
    }

    fn switch_name(&self, i: usize) -> String {
        let values = SWITCHES[i].1;
        values[usize::from(self.switches[i]).min(values.len() - 1)].to_owned()
    }

    /// The colours as RGB565 words.
    pub fn words(&self) -> [u16; TOKEN_COUNT] {
        core::array::from_fn(|i| color::to565(self.colors[i]))
    }

    /// The resolved theme JSON (IPC type).
    pub fn to_api(&self) -> ResolvedTheme {
        ResolvedTheme {
            format: 1,
            id: self.id.clone(),
            name: self.name.clone(),
            scheme: self.scheme_name().to_owned(),
            switches: Switches {
                tile_style: self.switch_name(0),
                radius: self.switch_name(1),
                bar_style: self.switch_name(2),
                typeface: self.switch_name(3),
            },
            colors: COLOR_KEYS
                .iter()
                .zip(self.colors)
                .map(|(k, c)| ((*k).to_owned(), color::fmt(c)))
                .collect::<BTreeMap<_, _>>(),
            default_wallpaper: self.default_wallpaper.clone(),
        }
    }
}
