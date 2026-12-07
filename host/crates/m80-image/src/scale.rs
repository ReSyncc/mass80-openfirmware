//! Crop, scale, cover, fit (README "Steps"), in exact integer arithmetic.
//!
//! **Scale** works per axis with integer weights: down (or the same size), area averaging — output pixel
//! `i` of `D` covers source pixels `[i·S/D, (i+1)·S/D)`, each source pixel weighted by its overlap, the
//! weights summing to `S`; up, bilinear with pixel centres aligned — the source position of output `i` is
//! `((2i+1)·S − D) / 2D`, clamped to the picture, the two neighbours weighted `2D − f` and `f` of `2D`.
//! The two axes' weights multiply; sums are kept unrounded (64-bit) and rounded once, half up: alpha is
//! `round(Σw·a / Σw)`, colour `round(Σw·c·a / Σw·a)` (the mean in premultiplied alpha, returned straight;
//! where every weight's alpha is 0 the plain mean of the colour). So a flat picture stays flat and an
//! integer downscale is the rounded mean of each block.

use std::collections::VecDeque;

use crate::{has_transparency, Crop, ImageError, Rect, Rgba8};

/// The centred square: `s = min(w, h)`, `x = (w − s) div 2`, `y = (h − s) div 2`.
pub(crate) fn centre_square(w: u32, h: u32) -> Crop {
    let size = w.min(h);
    Crop {
        x: (w - size) / 2,
        y: (h - size) / 2,
        size,
    }
}

/// `Crop` unless the square is inside a `w` x `h` picture (`size ≥ 1`).
pub(crate) fn check_crop(c: Crop, w: u32, h: u32) -> Result<(), ImageError> {
    let fits = |at: u32, side: u32| at.checked_add(c.size).is_some_and(|end| end <= side);
    if c.size == 0 || !fits(c.x, w) || !fits(c.y, h) {
        return Err(ImageError::Crop);
    }
    Ok(())
}

/// Whether `img` holds exactly `w · h` pixels (a hand-built [`Rgba8`] may not).
pub(crate) fn sane(img: &Rgba8) -> bool {
    img.px.len() as u64 == u64::from(img.w) * u64::from(img.h)
}

pub(crate) fn crop(img: &Rgba8, c: Crop) -> Result<Rgba8, ImageError> {
    check_crop(c, img.w, img.h)?;
    if !sane(img) {
        return Err(ImageError::Param("the pixels do not match the size".into()));
    }
    let mut px = Vec::with_capacity(c.size as usize * c.size as usize);
    for y in c.y..c.y + c.size {
        let row = y as usize * img.w as usize;
        px.extend_from_slice(&img.px[row + c.x as usize..row + (c.x + c.size) as usize]);
    }
    Ok(Rgba8 {
        w: c.size,
        h: c.size,
        px,
    })
}

/// One axis: for each output index of a window, the first source index and its weights; every output
/// index's weights sum to `total`.
struct Axis {
    total: u64,
    /// `(first source index, range in weights)` per output index.
    taps: Vec<(u32, std::ops::Range<usize>)>,
    weights: Vec<u64>,
}

impl Axis {
    /// `src` source pixels scaled to `scaled`, output indices `off .. off + n` of that.
    fn new(src: u32, scaled: u32, off: u32, n: u32) -> Axis {
        let (s, d) = (u64::from(src), u64::from(scaled));
        let mut taps = Vec::with_capacity(n as usize);
        let mut weights = Vec::new();
        let total = if d <= s { s } else { 2 * d };
        for i in u64::from(off)..u64::from(off) + u64::from(n) {
            let start = weights.len();
            let first = if d <= s {
                // area: [i·s, (i+1)·s) against source pixel j's [j·d, (j+1)·d)
                let (lo, hi) = (i * s, (i + 1) * s);
                let (j0, j1) = (lo / d, hi.div_ceil(d).min(s));
                for j in j0..j1 {
                    let w = hi.min((j + 1) * d) - lo.max(j * d);
                    weights.push(w);
                }
                j0
            } else {
                // bilinear, centres aligned: position ((2i+1)·s − d) / 2d
                let q = ((2 * i + 1) * s).saturating_sub(d);
                let (mut j, mut f) = (q / (2 * d), q % (2 * d));
                if j >= s - 1 {
                    (j, f) = (s - 1, 0);
                }
                weights.push(2 * d - f);
                if f > 0 {
                    weights.push(f);
                }
                j
            };
            taps.push((first as u32, start..weights.len()));
        }
        Axis {
            total,
            taps,
            weights,
        }
    }
}

/// The window `out` of the source region `src` of `img` scaled to `scaled` = (`cw`, `ch`) (module
/// docs). `img` must be [`sane`], `src` inside it and not empty, `cw`, `ch` at least 1 and `out` inside
/// `cw` x `ch`.
pub(crate) fn resample(img: &Rgba8, src: Rect, scaled: (u32, u32), out: Rect) -> Rgba8 {
    let (cw, ch) = scaled;
    let (w, h) = (out.w, out.h);
    let ax = Axis::new(src.w, cw, out.x, w);
    let ay = Axis::new(src.h, ch, out.y, h);
    let opaque = !has_transparency(img);
    // per output pixel: opaque Σw·c (3); else Σw·c·a (3), Σw·a, Σw·c (3)
    let k = if opaque { 3 } else { 7 };
    let wn = w as usize;
    let stride = img.w as usize;
    let reduce = |row: u32| -> Vec<u64> {
        let line = &img.px[(src.y + row) as usize * stride + src.x as usize..][..src.w as usize];
        let mut out = vec![0u64; wn * k];
        for (o, (first, r)) in out.chunks_exact_mut(k).zip(&ax.taps) {
            for (p, &wt) in line[*first as usize..].iter().zip(&ax.weights[r.clone()]) {
                let [r8, g8, b8, a8] = p.map(u64::from);
                if opaque {
                    o[0] += wt * r8;
                    o[1] += wt * g8;
                    o[2] += wt * b8;
                } else {
                    let wa = wt * a8;
                    o[0] += wa * r8;
                    o[1] += wa * g8;
                    o[2] += wa * b8;
                    o[3] += wa;
                    o[4] += wt * r8;
                    o[5] += wt * g8;
                    o[6] += wt * b8;
                }
            }
        }
        out
    };
    let total = ax.total * ay.total;
    let round = |num: u64, den: u64| ((2 * num + den) / (2 * den)).min(255) as u8;
    let mut cache: VecDeque<(u32, Vec<u64>)> = VecDeque::with_capacity(3);
    let mut px = Vec::with_capacity(wn * h as usize);
    let mut acc = vec![0u64; wn * k];
    for (first, r) in &ay.taps {
        acc.iter_mut().for_each(|v| *v = 0);
        for (j, &wt) in (*first..).zip(&ay.weights[r.clone()]) {
            let pos = match cache.iter().position(|(row, _)| *row == j) {
                Some(p) => p,
                None => {
                    if cache.len() == 2 {
                        cache.pop_front();
                    }
                    cache.push_back((j, reduce(j)));
                    cache.len() - 1
                }
            };
            for (a, v) in acc.iter_mut().zip(&cache[pos].1) {
                *a += wt * v;
            }
        }
        for s in acc.chunks_exact(k) {
            px.push(if opaque {
                [
                    round(s[0], total),
                    round(s[1], total),
                    round(s[2], total),
                    255,
                ]
            } else if s[3] == 0 {
                [
                    round(s[4], total),
                    round(s[5], total),
                    round(s[6], total),
                    0,
                ]
            } else {
                [
                    round(s[0], s[3]),
                    round(s[1], s[3]),
                    round(s[2], s[3]),
                    round(s[3], total),
                ]
            });
        }
    }
    Rgba8 { w, h, px }
}

/// `w` x `h` of nothing (a degenerate request: an empty side, or a hand-built image that is not sane).
fn blank(w: u32, h: u32) -> Rgba8 {
    Rgba8 {
        w,
        h,
        px: vec![[0; 4]; w as usize * h as usize],
    }
}

fn whole(img: &Rgba8) -> Rect {
    Rect {
        x: 0,
        y: 0,
        w: img.w,
        h: img.h,
    }
}

pub(crate) fn resize(img: &Rgba8, w: u32, h: u32) -> Rgba8 {
    if w == 0 || h == 0 || img.w == 0 || img.h == 0 || !sane(img) {
        return blank(w, h);
    }
    resample(img, whole(img), (w, h), Rect { x: 0, y: 0, w, h })
}

/// The size `sw` x `sh` is scaled to so that it covers `w` x `h` with its aspect kept (rounded half up).
pub(crate) fn cover_size(sw: u32, sh: u32, w: u32, h: u32) -> (u32, u32) {
    let (sw, sh, w, h) = (u64::from(sw), u64::from(sh), u64::from(w), u64::from(h));
    let (cw, ch) = if sw * h >= sh * w {
        (((2 * sw * h + sh) / (2 * sh)).max(w), h)
    } else {
        (w, ((2 * sh * w + sw) / (2 * sw)).max(h))
    };
    (cw as u32, ch as u32)
}

/// Covers `w` x `h` of the region `src` of `img`: scaled (aspect kept), the centred window kept (the odd
/// pixel of the excess at the right / bottom).
pub(crate) fn cover_region(img: &Rgba8, src: Rect, w: u32, h: u32) -> Rgba8 {
    let (cw, ch) = cover_size(src.w, src.h, w, h);
    resample(
        img,
        src,
        (cw, ch),
        Rect {
            x: (cw - w) / 2,
            y: (ch - h) / 2,
            w,
            h,
        },
    )
}

pub(crate) fn cover(img: &Rgba8, w: u32, h: u32) -> Rgba8 {
    if w == 0 || h == 0 || img.w == 0 || img.h == 0 || !sane(img) {
        return blank(w, h);
    }
    cover_region(img, whole(img), w, h)
}

/// The size `fit` gives: the longer side at most `longest`, each side rounded half up, at least 1.
pub(crate) fn fit_size(w: u32, h: u32, longest: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= longest || longest == 0 {
        return (w, h);
    }
    let side = |s: u32| {
        let v = (2 * u64::from(s) * u64::from(longest) + u64::from(long)) / (2 * u64::from(long));
        v.max(1) as u32
    };
    (side(w), side(h))
}

pub(crate) fn fit(img: &Rgba8, longest: u32) -> Rgba8 {
    let (w, h) = fit_size(img.w, img.h, longest);
    if (w, h) == (img.w, img.h) {
        return img.clone();
    }
    resize(img, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Rgba8 {
        let px = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        Rgba8 { w, h, px }
    }

    #[test]
    fn area_weights_sum_to_the_source_and_bilinear_to_twice_the_target() {
        for (s, d) in [
            (10, 3),
            (7, 7),
            (300, 144),
            (12_000, 480),
            (3, 10),
            (1, 5),
            (2, 480),
        ] {
            let a = Axis::new(s, d, 0, d);
            assert_eq!(a.taps.len(), d as usize);
            for (first, r) in &a.taps {
                let sum: u64 = a.weights[r.clone()].iter().sum();
                assert_eq!(sum, a.total, "{s} -> {d}");
                assert!(*first as usize + r.len() <= s as usize, "{s} -> {d}");
            }
        }
    }

    #[test]
    fn integer_downscale_is_the_rounded_block_mean_and_flat_stays_flat() {
        // 4 x 2 blocks of 2 x 2: means 1.5 (→ 2), 2.5 (→ 3) rounded half up
        let src = img(4, 2, |x, y| {
            let v = [[1, 2, 2, 3], [1, 2, 3, 4]][y as usize][x as usize];
            [v, v, v, 255]
        });
        let out = resize(&src, 2, 1);
        assert_eq!(out.px, [[2, 2, 2, 255], [3, 3, 3, 255]]);
        for (w, h) in [(1, 1), (3, 7), (480, 480), (13, 5)] {
            let flat = img(37, 23, |_, _| [9, 200, 77, 255]);
            assert!(resize(&flat, w, h)
                .px
                .iter()
                .all(|p| *p == [9, 200, 77, 255]));
            let clear = img(37, 23, |_, _| [9, 200, 77, 30]);
            assert!(resize(&clear, w, h)
                .px
                .iter()
                .all(|p| *p == [9, 200, 77, 30]));
        }
        let same = img(5, 4, |x, y| [x as u8, y as u8, 7, (40 * x + y) as u8]);
        assert_eq!(resize(&same, 5, 4), same, "the same size is the identity");
    }

    #[test]
    fn premultiplied_mean_ignores_the_colour_of_clear_pixels() {
        // one opaque red pixel beside a clear green one: the mean is red at half alpha
        let src = img(2, 1, |x, _| {
            if x == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 0, 0]
            }
        });
        assert_eq!(resize(&src, 1, 1).px, [[255, 0, 0, 128]]);
    }

    #[test]
    fn upscale_is_bilinear_with_centres_aligned() {
        let src = img(2, 1, |x, _| {
            if x == 0 {
                [0, 0, 0, 255]
            } else {
                [200, 200, 200, 255]
            }
        });
        // positions -0.25, 0.25, 0.75, 1.25 → 0, 50, 150, 200
        let out = resize(&src, 4, 1);
        let v: Vec<u8> = out.px.iter().map(|p| p[0]).collect();
        assert_eq!(v, [0, 50, 150, 200]);
    }

    #[test]
    fn cover_keeps_the_centre_and_fit_rounds_half_up() {
        let src = img(300, 100, |x, _| match x / 100 {
            0 => [255, 0, 0, 255],
            1 => [0, 255, 0, 255],
            _ => [0, 0, 255, 255],
        });
        let c = cover(&src, 48, 48);
        assert_eq!((c.w, c.h), (48, 48));
        assert!(
            c.px.iter().all(|p| *p == [0, 255, 0, 255]),
            "the centre third"
        );
        assert_eq!(cover_size(300, 100, 48, 48), (144, 48));
        assert_eq!(cover_size(100, 301, 84, 84), (84, 253));
        assert_eq!(fit_size(4000, 3000, 448), (448, 336));
        assert_eq!(fit_size(300, 200, 448), (300, 200));
        assert_eq!(fit_size(12_000, 4_000, 448), (448, 149));
        assert_eq!(fit_size(10_000, 1, 448), (448, 1));
    }

    #[test]
    fn degenerate_requests_do_not_panic() {
        let bad = Rgba8 {
            w: 4,
            h: 4,
            px: vec![[0; 4]; 3],
        };
        assert_eq!(resize(&bad, 2, 2).px.len(), 4);
        assert_eq!(cover(&bad, 2, 3).px.len(), 6);
        assert_eq!(resize(&bad, 0, 2).px.len(), 0);
        assert!(crop(
            &bad,
            Crop {
                x: 0,
                y: 0,
                size: 2
            }
        )
        .is_err());
        let one = img(1, 1, |_, _| [1, 2, 3, 4]);
        assert_eq!(resize(&one, 3, 2).px, vec![[1, 2, 3, 4]; 6]);
    }
}
