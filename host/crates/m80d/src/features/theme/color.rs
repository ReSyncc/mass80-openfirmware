//! Colour arithmetic of the theme contract (`docs/contracts/theme/README.md` "Resolution",
//! "Contrast", "Lightness"), reproducing the reference `design/tools/m80design/color.py`
//! operation for operation: integer mixing and RGB565 snapping, and WCAG 2 contrast / CIE L* in
//! IEEE 754 double precision computed in the reference's order (`powf` is the C library `pow` the
//! reference's `**` also calls; no FMA contraction happens in Rust).

/// An 8-bit sRGB colour.
pub type Rgb = [u8; 3];

/// `#rrggbb` with six lowercase hex digits, else `None` (`#FFB02E`, `#fff`, `"#ffb02e\n"` fail).
pub fn parse(s: &str) -> Option<Rgb> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let hex = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([hex(1)?, hex(3)?, hex(5)?])
}

/// `#rrggbb`, lowercase.
pub fn fmt(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// `pct` percent of `a` mixed into `b`, per channel, rounded half up:
/// `(a·p + b·(100 − p) + 50) div 100`.
pub fn mix(a: Rgb, b: Rgb, pct: u32) -> Rgb {
    debug_assert!(pct <= 100);
    core::array::from_fn(|i| {
        ((u32::from(a[i]) * pct + u32::from(b[i]) * (100 - pct) + 50) / 100) as u8
    })
}

/// The nearest `bits`-bit value of an 8-bit one: `(v·top·2 + 255) div 510`.
fn quantize(v: u8, bits: u32) -> u16 {
    let top = (1u32 << bits) - 1;
    ((u32::from(v) * top * 2 + 255) / 510) as u16
}

/// The RGB565 word of a colour (rounded to the nearest panel colour).
pub fn to565(c: Rgb) -> u16 {
    (quantize(c[0], 5) << 11) | (quantize(c[1], 6) << 5) | quantize(c[2], 5)
}

/// An RGB565 word expanded to 8 bits per channel by bit replication.
pub fn from565(w: u16) -> Rgb {
    let (r5, g6, b5) = ((w >> 11) & 0x1f, (w >> 5) & 0x3f, w & 0x1f);
    [
        ((r5 << 3) | (r5 >> 2)) as u8,
        ((g6 << 2) | (g6 >> 4)) as u8,
        ((b5 << 3) | (b5 >> 2)) as u8,
    ]
}

/// The colour the panel shows: snapped to RGB565 and expanded back.
pub fn snap(c: Rgb) -> Rgb {
    from565(to565(c))
}

fn lin(v: u8) -> f64 {
    let c = f64::from(v) / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2 relative luminance (summed left to right).
pub fn luminance(c: Rgb) -> f64 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG 2 contrast ratio, 1..21 (order does not matter).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// CIE L* (D65) from the same luminance; `pow(Y, 1/3)` as written, not `cbrt`.
pub fn lstar(c: Rgb) -> f64 {
    let y = luminance(c);
    let f = if y > 216.0 / 24389.0 {
        y.powf(1.0 / 3.0)
    } else {
        (24389.0 / 27.0 * y + 16.0) / 116.0
    };
    116.0 * f - 16.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_exactly_lowercase_rrggbb() {
        assert_eq!(parse("#ffb02e"), Some([0xff, 0xb0, 0x2e]));
        for bad in ["#FFB02E", "#F1F2F4", "#fff", "#ff5f5", "ffb02e", "#ffb02e\n", "#ffb02e0", "#gggggg", ""] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert_eq!(fmt([0x0a, 0xb0, 0xff]), "#0ab0ff");
    }

    #[test]
    fn snapping_is_the_contract_formula() {
        for v in 0..=255u32 {
            let r5 = (62 * v + 255) / 510;
            let g6 = (126 * v + 255) / 510;
            let c = [v as u8, v as u8, v as u8];
            assert_eq!(u32::from(to565(c) >> 11), r5);
            assert_eq!(u32::from((to565(c) >> 5) & 0x3f), g6);
            let s = snap(c);
            assert_eq!(u32::from(s[0]), (r5 << 3) | (r5 >> 2));
            assert_eq!(u32::from(s[1]), (g6 << 2) | (g6 >> 4));
            assert_eq!(snap(s), s, "snapping is idempotent");
            assert_eq!(to565(s), to565(c));
        }
        // RGB565 has no exact mid grey (fixtures/image_*.json)
        assert_eq!(snap([0x80, 0x80, 0x80]), [0x84, 0x82, 0x84]);
    }

    #[test]
    fn mix_rounds_half_up_and_contrast_is_symmetric() {
        assert_eq!(mix([255, 0, 10], [0, 255, 11], 50), [128, 128, 11]);
        assert_eq!(mix([200, 1, 2], [3, 4, 5], 100), [200, 1, 2]);
        assert_eq!(mix([200, 1, 2], [3, 4, 5], 0), [3, 4, 5]);
        let (w, k) = ([255; 3], [0; 3]);
        assert!((contrast(w, k) - 21.0).abs() < 1e-12);
        assert_eq!(contrast(w, k), contrast(k, w));
        assert_eq!(contrast(w, w), 1.0);
        assert!((lstar(w) - 100.0).abs() < 1e-9 && lstar(k) == 0.0);
    }
}
