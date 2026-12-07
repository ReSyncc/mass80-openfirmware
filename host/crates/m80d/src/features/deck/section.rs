//! The profile section `deck.cbor` (contract README "Profile section `deck.cbor`") and the grid
//! geometry the icons are rendered for ("Grid geometry", `fixtures/grid.json`).
//!
//! Encoding: canonical CBOR (RFC 8949 §4.2.1, [`m80_proto::Value::to_canonical`]): map keys in
//! bytewise order of their encoded form, so `v`, `pages`; `id`, `cols`, `rows`, `buttons`; `h`, `w`,
//! `x`, `y`, `bg`, `fg`, `id`, `hue`, `fill`, `icon`, `kind`, `label`, `target`. Optional keys are
//! absent at their default; pages in the configuration's order, buttons in (`y`, `x`) order;
//! labels replaced against the keyboard's glyph set. No button on any page: no section.

use m80_ipc::api::deck::PageCfg;
use m80_proto::chan::deck::{cut, TEXT_MAX};
use m80_proto::Value;

use super::codec;
use super::glyphs;

/// The section's size limit (README "Size").
pub const SECTION_MAX: usize = 262_144;
/// Layout version.
pub const VERSION: u64 = 1;
/// The device's icon cache.
pub const ICON_DIR: &str = "/cache/icons";

/// The drawing area's side and margin (`grid.json` `area`).
pub const AREA: u32 = 448;
const MARGIN: u32 = 16;

/// One axis of the grid with `n` cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis {
    /// Gap between cells.
    pub gap: u32,
    /// Cell side.
    pub cell: u32,
    /// Screen coordinate of the first cell.
    pub offset: u32,
}

/// The axis of `n` cells (1–6): gap 12 for n ≤ 4, else 8; cell = ⌊(448 − (n − 1)·gap) / n⌋; the
/// spare pixels split with the odd one before.
pub fn axis(n: u32) -> Axis {
    let n = n.clamp(1, 6);
    let gap = if n <= 4 { 12 } else { 8 };
    let cell = (AREA - (n - 1) * gap) / n;
    let spare = AREA - (n * cell + (n - 1) * gap);
    Axis {
        gap,
        cell,
        offset: MARGIN + spare.div_ceil(2),
    }
}

/// The glyph side for a shorter cell side: the nearest even integer to 0.34 × side.
pub fn glyph_side(short_cell: u32) -> u32 {
    2 * ((17 * short_cell + 50) / 100)
}

/// The glyph side of a page of `cols` x `rows` (the shorter cell side decides).
pub fn glyph_for(cols: u32, rows: u32) -> u32 {
    glyph_side(axis(cols).cell.min(axis(rows).cell))
}

/// The tile body of a button spanning `w` x `h` cells on a page of `cols` x `rows`.
pub fn body_size(cols: u32, rows: u32, w: u32, h: u32) -> (u32, u32) {
    let (ax, ay) = (axis(cols), axis(rows));
    let w = w.max(1);
    let h = h.max(1);
    (w * ax.cell + (w - 1) * ax.gap, h * ay.cell + (h - 1) * ay.gap)
}

/// The device path of an icon file: `/cache/icons/<first two hex digits>/<hex>`.
pub fn remote_path(hex: &str) -> String {
    format!("{ICON_DIR}/{}/{hex}", &hex[..2.min(hex.len())])
}

fn t(s: &str) -> Value {
    Value::text(s)
}

fn int(n: u64) -> Value {
    Value::Integer(i128::from(n))
}

/// The section's map of one page.
fn page_map(p: &PageCfg) -> Value {
    let mut buttons: Vec<&m80_ipc::api::deck::ButtonCfg> = p.buttons.iter().collect();
    buttons.sort_by_key(|b| (b.y, b.x));
    let buttons = buttons
        .into_iter()
        .map(|b| {
            let mut m = vec![
                (t("id"), t(&b.id)),
                (t("x"), int(b.x.into())),
                (t("y"), int(b.y.into())),
                (t("kind"), t(&b.kind)),
            ];
            if b.w != 1 {
                m.push((t("w"), int(b.w.into())));
            }
            if b.h != 1 {
                m.push((t("h"), int(b.h.into())));
            }
            if !b.label.is_empty() {
                let label = glyphs::for_tile(&b.label);
                m.push((t("label"), t(cut(&label, TEXT_MAX))));
            }
            if let Some(icon) = b.icon.as_deref().and_then(codec::sha_from_hex) {
                m.push((t("icon"), Value::Bytes(icon.to_vec())));
            }
            if b.icon_fill {
                m.push((t("fill"), Value::Bool(true)));
            }
            if b.hue != 0 {
                m.push((t("hue"), int(b.hue.into())));
            }
            if let Some(bg) = b.bg {
                m.push((t("bg"), int(bg.into())));
            }
            if let Some(fg) = b.fg {
                m.push((t("fg"), int(fg.into())));
            }
            if b.kind == "folder" {
                if let Some(target) = &b.target {
                    m.push((t("target"), t(target)));
                }
            }
            Value::Map(m)
        })
        .collect();
    Value::Map(vec![
        (t("id"), t(&p.id)),
        (t("cols"), int(p.cols.into())),
        (t("rows"), int(p.rows.into())),
        (t("buttons"), Value::Array(buttons)),
    ])
}

/// `deck.cbor` of a configuration; None while no page has a button.
pub fn encode(pages: &[PageCfg]) -> Option<Vec<u8>> {
    if pages.iter().all(|p| p.buttons.is_empty()) {
        return None;
    }
    let v = Value::Map(vec![
        (t("v"), int(VERSION)),
        (t("pages"), Value::Array(pages.iter().map(page_map).collect())),
    ]);
    Some(v.to_canonical())
}

/// Every distinct icon hash the configuration's buttons reference, in first-use order.
pub fn icon_hashes(pages: &[PageCfg]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in pages.iter().flat_map(|p| &p.buttons) {
        if let Some(i) = &b.icon {
            if codec::is_sha_hex(i) && !out.contains(i) {
                out.push(i.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as Json;

    fn fixture(name: &str) -> Json {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/deck/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn axes_and_glyphs_equal_grid_json() {
        let g = fixture("grid.json");
        for n in 1..=6u32 {
            let a = &g["axes"][n.to_string()];
            let ax = axis(n);
            assert_eq!(ax.gap, a["gap"].as_u64().unwrap() as u32, "gap {n}");
            assert_eq!(ax.cell, a["cell"].as_u64().unwrap() as u32, "cell {n}");
            assert_eq!(ax.offset, a["offset"].as_u64().unwrap() as u32, "offset {n}");
            let want = g["glyph_by_cell"][ax.cell.to_string()].as_u64().unwrap() as u32;
            assert_eq!(glyph_side(ax.cell), want, "glyph {n}");
        }
        for c in g["cases"].as_array().unwrap() {
            let n = |k: &str| c[k].as_u64().unwrap() as u32;
            let (bw, bh) = body_size(n("cols"), n("rows"), n("w"), n("h"));
            assert_eq!(bw, c["body"]["w"].as_u64().unwrap() as u32, "{c}");
            assert_eq!(bh, c["body"]["h"].as_u64().unwrap() as u32, "{c}");
            assert_eq!(
                glyph_for(n("cols"), n("rows")),
                c["glyph"]["size"].as_u64().unwrap() as u32,
                "{c}"
            );
        }
        assert_eq!(
            [1, 2, 3, 4, 5, 6].map(|n| glyph_for(n, n)),
            [152, 74, 48, 36, 28, 24]
        );
    }

    #[test]
    fn the_example_configuration_encodes_to_section_example_byte_for_byte() {
        let get = fixture("ipc_deck_get.json");
        let pages: Vec<PageCfg> = serde_json::from_value(get["result"]["pages"].clone()).unwrap();
        let want = fixture("section_example.json");
        let bytes = encode(&pages).unwrap();
        assert_eq!(codec::hex(&bytes), want["cbor_hex"].as_str().unwrap());
        assert_eq!(bytes.len() as u64, want["bytes"].as_u64().unwrap());
        assert_eq!(codec::hex(&codec::sha256(&bytes)), want["sha256"]);
        assert_eq!(icon_hashes(&pages).len(), 11, "the 11 files of icons.json");
    }

    /// `worst_case()` of `fixtures/gen_fixtures.py`.
    fn worst_case() -> Vec<PageCfg> {
        let pid = |i: usize| format!("page{i:02}{}", "x".repeat(32))[..32].to_string();
        (0..16)
            .map(|i| {
                let mut buttons = Vec::new();
                for y in 0..6u32 {
                    for x in 0..6u32 {
                        if i > 0 && (x, y) == (0, 0) {
                            continue;
                        }
                        let n = buttons.len();
                        let icon: Vec<u8> = std::iter::repeat_n([i as u8, n as u8], 16)
                            .flatten()
                            .collect();
                        buttons.push(m80_ipc::api::deck::ButtonCfg {
                            id: format!("p{i:02}b{n:02}{}", "y".repeat(32))[..32].to_string(),
                            x,
                            y,
                            w: 1,
                            h: 1,
                            label: "L".repeat(48),
                            hue: 8,
                            bg: Some(0xFF_FFFF),
                            fg: Some(0xFF_FFFF),
                            kind: "folder".into(),
                            target: Some(pid(if (i + 1) % 16 == 0 { 1 } else { (i + 1) % 16 })),
                            action: None,
                            icon_src: None,
                            icon_fill: true,
                            icon: Some(codec::hex(&icon)),
                            imported: false,
                            state: None,
                        });
                    }
                }
                PageCfg {
                    id: pid(i),
                    name: "P".into(),
                    cols: 6,
                    rows: 6,
                    buttons,
                }
            })
            .collect()
    }

    #[test]
    fn the_worst_case_rule_encodes_to_its_size_and_hash() {
        let want = fixture("section_worst_case.json");
        let pages = worst_case();
        let n: usize = pages.iter().map(|p| p.buttons.len()).sum();
        assert_eq!(n as u64, want["buttons"].as_u64().unwrap());
        let bytes = encode(&pages).unwrap();
        assert_eq!(bytes.len() as u64, want["bytes"].as_u64().unwrap());
        assert_eq!(codec::hex(&codec::sha256(&bytes)), want["sha256"]);
        assert!(bytes.len() <= SECTION_MAX);
        assert_eq!(want["limit"].as_u64().unwrap() as usize, SECTION_MAX);
    }

    #[test]
    fn no_button_is_no_section_and_paths_spread_over_256_directories() {
        let page = PageCfg {
            id: "main".into(),
            name: "Main".into(),
            cols: 4,
            rows: 4,
            buttons: vec![],
        };
        assert_eq!(encode(&[page.clone(), page]), None);
        let h = "ab".repeat(32);
        assert_eq!(remote_path(&h), format!("/cache/icons/ab/{h}"));
    }
}
