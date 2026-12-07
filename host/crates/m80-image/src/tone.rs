//! Flatten, blur, darken, quantise to RGB565 and the legibility check (README "Steps", "Quantising",
//! "Darkening until legible"), as the reference `docs/contracts/imaging/fixtures/gen_fixtures.py` computes
//! them.

use std::sync::OnceLock;

use crate::{Legibility, Quantize, Rect, Rgb8, Rgba8};

pub(crate) fn has_transparency(img: &Rgba8) -> bool {
    img.px.iter().any(|p| p[3] < 255)
}

/// Over black `#000000`: `c = (c · a + 127) div 255`.
pub(crate) fn flatten(img: &Rgba8) -> Rgb8 {
    let f = |c: u8, a: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
    Rgb8 {
        w: img.w,
        h: img.h,
        px: img
            .px
            .iter()
            .map(|p| [f(p[0], p[3]), f(p[1], p[3]), f(p[2], p[3])])
            .collect(),
    }
}

/// One line of a box blur of radius `r`, edge pixels repeated: `out = (sum + r) div (2r + 1)`, the sum
/// over `x − r ..= x + r` with every index clamped into the line. `get(i)` reads, `set(i, v)` writes.
fn box_line(n: usize, r: u64, get: impl Fn(usize) -> u8, mut set: impl FnMut(usize, u8)) {
    // prefix sums of the line; a window's sum is its part inside plus the edge pixels repeated
    let mut prefix = Vec::with_capacity(n + 1);
    prefix.push(0u64);
    for i in 0..n {
        prefix.push(prefix[i] + u64::from(get(i)));
    }
    let (first, last) = (u64::from(get(0)), u64::from(get(n - 1)));
    let last_i = n as i64 - 1;
    let win = 2 * r + 1;
    for x in 0..n {
        let (lo, hi) = (x as i64 - r as i64, x as i64 + r as i64);
        let inside_lo = lo.max(0);
        let inside_hi = hi.min(last_i);
        let mut sum = 0u64;
        if inside_lo <= inside_hi {
            sum += prefix[inside_hi as usize + 1] - prefix[inside_lo as usize];
        }
        if lo < 0 {
            sum += (-lo) as u64 * first;
        }
        if hi > last_i {
            sum += (hi - last_i) as u64 * last;
        }
        set(x, ((sum + r) / win).min(255) as u8);
    }
}

/// A separable box blur of `radius`, `passes` times, rows then columns each time (README "Steps").
pub(crate) fn blur(img: &Rgb8, radius: u32, passes: u32) -> Rgb8 {
    let (w, h) = (img.w as usize, img.h as usize);
    if radius == 0 || passes == 0 || w == 0 || h == 0 || img.px.len() != w * h {
        return img.clone();
    }
    let r = u64::from(radius);
    let mut cur = img.px.clone();
    let mut tmp = img.px.clone();
    for _ in 0..passes {
        for c in 0..3 {
            for y in 0..h {
                let row = y * w;
                box_line(w, r, |x| cur[row + x][c], |x, v| tmp[row + x][c] = v);
            }
        }
        for c in 0..3 {
            for x in 0..w {
                box_line(h, r, |y| tmp[y * w + x][c], |y, v| cur[y * w + x][c] = v);
            }
        }
    }
    Rgb8 {
        w: img.w,
        h: img.h,
        px: cur,
    }
}

/// `v' = (v · K + 50) div 100` per 8-bit channel, K in percent.
pub(crate) fn darken(img: &Rgb8, k: u8) -> Rgb8 {
    let d = |v: u8| ((u32::from(v) * u32::from(k) + 50) / 100).min(255) as u8;
    Rgb8 {
        w: img.w,
        h: img.h,
        px: img.px.iter().map(|p| [d(p[0]), d(p[1]), d(p[2])]).collect(),
    }
}

/// The theme contract's snap: `(62·v + 255) div 510` (5 bits), `(126·v + 255) div 510` (6 bits).
fn snap(v: u8, mul: u32) -> u16 {
    ((mul * u32::from(v) + 255) / 510) as u16
}

/// The 4 x 4 ordered dither matrix of the design reference (`design/tools/artwork.py` `quantise565`).
const BAYER: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// For every 8-bit value: the largest level index `i` with `L[i] ≤ v` (capped at `len − 2`),
/// `32 · (v − L[i])` and `L[i+1] − L[i]` (README "Quantising").
struct DitherTable([(u16, u32, u32); 256]);

impl DitherTable {
    fn new(bits: u32) -> DitherTable {
        let levels: Vec<u32> = (0..1u32 << bits)
            .map(|q| {
                if bits == 5 {
                    (q << 3) | (q >> 2)
                } else {
                    (q << 2) | (q >> 4)
                }
            })
            .collect();
        let mut t = [(0, 0, 0); 256];
        for (v, e) in t.iter_mut().enumerate() {
            let v = v as u32;
            let i = levels
                .iter()
                .rposition(|&l| l <= v)
                .unwrap_or(0)
                .min(levels.len() - 2);
            *e = (i as u16, 32 * (v - levels[i]), levels[i + 1] - levels[i]);
        }
        DitherTable(t)
    }

    fn get(&self, v: u8, d: u32) -> u16 {
        let (i, num, den) = self.0[usize::from(v)];
        if num > d * den {
            i + 1
        } else {
            i
        }
    }
}

fn dither_tables() -> &'static (DitherTable, DitherTable) {
    static T: OnceLock<(DitherTable, DitherTable)> = OnceLock::new();
    T.get_or_init(|| (DitherTable::new(5), DitherTable::new(6)))
}

pub(crate) fn quantize(img: &Rgb8, q: Quantize) -> Vec<u16> {
    match q {
        Quantize::Nearest => img
            .px
            .iter()
            .map(|p| (snap(p[0], 62) << 11) | (snap(p[1], 126) << 5) | snap(p[2], 62))
            .collect(),
        Quantize::Dither => {
            let (t5, t6) = dither_tables();
            let w = img.w.max(1) as usize;
            img.px
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let (x, y) = (i % w, i / w);
                    let d = 2 * BAYER[y % 4][x % 4] + 1;
                    (t5.get(p[0], d) << 11) | (t6.get(p[1], d) << 5) | t5.get(p[2], d)
                })
                .collect()
        }
    }
}

/// A word back to 8 bits with the theme contract's bit replication.
pub(crate) fn expand565(word: u16) -> [u8; 3] {
    let (r, g, b) = ((word >> 11) & 31, (word >> 5) & 63, word & 31);
    [
        ((r << 3) | (r >> 2)) as u8,
        ((g << 2) | (g >> 4)) as u8,
        ((b << 3) | (b >> 2)) as u8,
    ]
}

/// The theme contract's "Contrast" `lin` for every 8-bit value (threshold 0.03928, double precision).
fn lin_table() -> &'static [f64; 256] {
    static T: OnceLock<[f64; 256]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0.0; 256];
        for (v, e) in t.iter_mut().enumerate() {
            let s = v as f64 / 255.0;
            *e = if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
        }
        t
    })
}

/// Relative luminance of an 8-bit colour, the coefficients summed left to right.
pub(crate) fn luminance(rgb: [u8; 3]) -> f64 {
    let l = lin_table();
    0.2126 * l[usize::from(rgb[0])]
        + 0.7152 * l[usize::from(rgb[1])]
        + 0.0722 * l[usize::from(rgb[2])]
}

/// The theme contract's contrast ratio.
pub(crate) fn contrast(ya: f64, yb: f64) -> f64 {
    (ya.max(yb) + 0.05) / (ya.min(yb) + 0.05)
}

/// The 98th-percentile luminance over `region` (README "Darkening until legible"): the value at 1-based
/// rank `(98 · n + 99) div 100` of the region's pixels sorted ascending (pixels of a rectangle outside the
/// picture are left out; overlapping rectangles count a pixel once per rectangle). 0.0 for no pixels.
pub(crate) fn y98(words: &[u16], w: u32, region: &[Rect]) -> f64 {
    let w = w as usize;
    if w == 0 {
        return 0.0;
    }
    let h = words.len() / w;
    let mut ys = Vec::new();
    for r in region {
        let (x0, y0) = (r.x as usize, r.y as usize);
        let x1 = (x0 + r.w as usize).min(w);
        let y1 = (y0 + r.h as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                ys.push(luminance(expand565(words[y * w + x])));
            }
        }
    }
    let n = ys.len();
    if n == 0 {
        return 0.0;
    }
    let rank = (98 * n).div_ceil(100); // (98 · n + 99) div 100
    let (_, v, _) = ys.select_nth_unstable_by(rank - 1, f64::total_cmp);
    *v
}

/// README "Darkening until legible": the first K of 60, 55, …, 5 whose dithered result gives white
/// (`image.text`) at least 7:1 against the 98th-percentile luminance of `region`; K = 5 if none does.
pub(crate) fn legible(img: &Rgb8, region: &[Rect]) -> (Vec<u16>, Legibility) {
    let white = luminance([255, 255, 255]);
    let mut k = 60u8;
    loop {
        let words = quantize(&darken(img, k), Quantize::Dither);
        let y = y98(&words, img.w, region);
        let c = contrast(white, y);
        if c >= 7.0 || k == 5 {
            return (
                words,
                Legibility {
                    k,
                    y98: y,
                    contrast: c,
                },
            );
        }
        k -= 5;
    }
}

/// Where on-image text sits outside the widget panels, in both Home layouts: x 16–463 by y 16–119,
/// y 140–275 and y 288–307 (116,480 pixels).
pub(crate) fn home_text_region() -> [Rect; 3] {
    let band = |y, h| Rect {
        x: 16,
        y,
        w: 448,
        h,
    };
    [band(16, 104), band(140, 136), band(288, 20)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dither_table_is_the_reference_rule() {
        // README "Quantising" written out, against the table
        for bits in [5u32, 6] {
            let levels: Vec<u32> = (0..1u32 << bits)
                .map(|q| {
                    if bits == 5 {
                        (q << 3) | (q >> 2)
                    } else {
                        (q << 2) | (q >> 4)
                    }
                })
                .collect();
            let t = DitherTable::new(bits);
            for v in 0..=255u32 {
                let i = (0..levels.len()).filter(|&q| levels[q] <= v).max().unwrap();
                let i = i.min(levels.len() - 2);
                for b in 0..16 {
                    let d = 2 * b + 1;
                    let want = if 32 * (v - levels[i]) > d * (levels[i + 1] - levels[i]) {
                        i + 1
                    } else {
                        i
                    };
                    assert_eq!(t.get(v as u8, d), want as u16, "{bits} bits, v {v}, d {d}");
                }
            }
            // exact levels pass unchanged
            for (q, &l) in levels.iter().enumerate() {
                for b in 0..16 {
                    assert_eq!(t.get(l as u8, 2 * b + 1), q as u16);
                }
            }
        }
    }

    #[test]
    fn box_blur_rounds_and_repeats_the_edges() {
        let img = Rgb8 {
            w: 5,
            h: 1,
            px: [0u8, 0, 99, 0, 0].iter().map(|&v| [v, v, v]).collect(),
        };
        // radius 1: sums 0, 99, 99, 99, 0 over 3, rounded: 0, 33, 33, 33, 0; columns: a single row
        let out = blur(&img, 1, 1);
        assert_eq!(
            out.px.iter().map(|p| p[0]).collect::<Vec<_>>(),
            [0, 33, 33, 33, 0]
        );
        // a radius wider than the picture: the edge pixels repeat
        let edge = Rgb8 {
            w: 2,
            h: 1,
            px: vec![[10, 10, 10], [20, 20, 20]],
        };
        // radius 16 at x 0: 17 × 10 + 16 × 20 = 490, (490 + 16) div 33 = 15
        assert_eq!(blur(&edge, 16, 1).px[0], [15, 15, 15]);
        let flat = Rgb8 {
            w: 40,
            h: 30,
            px: vec![[7, 130, 255]; 1200],
        };
        assert_eq!(blur(&flat, 16, 3), flat);
    }

    #[test]
    fn y98_is_the_nearest_rank_and_skips_outside_pixels() {
        // 100 pixels: 98 black, 2 white → rank 98 is black
        let mut words = vec![0u16; 100];
        words[0] = 0xFFFF;
        words[1] = 0xFFFF;
        let all = [Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        }];
        assert_eq!(y98(&words, 10, &all), 0.0);
        words[2] = 0xFFFF;
        assert_eq!(y98(&words, 10, &all), 1.0);
        let outside = [Rect {
            x: 8,
            y: 8,
            w: 100,
            h: 100,
        }];
        assert_eq!(y98(&words, 10, &outside), 0.0, "4 pixels inside, all black");
        assert_eq!(
            y98(
                &words,
                10,
                &[Rect {
                    x: 20,
                    y: 0,
                    w: 5,
                    h: 5
                }]
            ),
            0.0
        );
        assert_eq!(y98(&[], 0, &all), 0.0);
        assert_eq!(
            home_text_region().iter().map(|r| r.w * r.h).sum::<u32>(),
            116_480
        );
        assert!((luminance([255, 255, 255]) - 1.0).abs() < 1e-12);
    }
}
