//! The renderer seam: everything the deck feature asks of an image library (contract README "What
//! Deck needs from `m80-image`", operations 1–4 and 7), behind one trait so that every test runs on a
//! fake. Encoding the M80I files (operation 5) and the transparency check (6) are `m80-image`'s exact,
//! I/O-free functions and are called directly ([`super::icons`]).
//!
//! * [`ImageRenderer`] — the service's default: the `m80-image` crate. **Until the imaging lane
//!   replaces that crate's stub** its `svg_mask`, `decode`, `png` and `png_alpha` are not
//!   implemented (they return `Unsupported` or nothing): library icons are then stored without an
//!   icon (logged), images are refused as `not_image`, previews fail. No code here changes when the
//!   real crate lands.
//! * [`FakeRenderer`] — tests (`ServiceOptions::extensions`, `Box<dyn Renderer>`): deterministic
//!   patterns standing in for glyphs and pictures, counted.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use m80_image::{Alpha8, ImageError, Limits, Rgba8};

use super::codec;

/// The image operations the deck feature uses.
pub trait Renderer: Send + Sync + std::fmt::Debug + 'static {
    /// Operation 1: an SVG to an `n` x `n` coverage mask (`n` 8–152), the viewBox scaled to fill it,
    /// anti-aliased, colour ignored.
    fn svg_mask(&self, svg: &[u8], n: u32) -> Result<Alpha8, ImageError>;
    /// Operation 2: a user image (PNG, JPEG with EXIF orientation, SVG at 448) to straight RGBA8,
    /// under the icon limits (20 MiB, 40 megapixels); an error, never a panic, for anything else.
    fn decode(&self, src: &[u8]) -> Result<Rgba8, ImageError>;
    /// Operation 3: scaled to cover `w` x `h`, centre crop.
    fn cover(&self, img: &Rgba8, w: u32, h: u32) -> Rgba8;
    /// Operation 4: scaled down (never up) so the longer side is at most `longest`.
    fn fit(&self, img: &Rgba8, longest: u32) -> Rgba8;
    /// Operation 7: a PNG of `img`.
    fn png(&self, img: &Rgba8) -> Vec<u8>;
    /// Operation 7: a mask as a PNG, white with the mask as alpha.
    fn png_alpha(&self, mask: &Alpha8) -> Vec<u8>;
}

/// The `m80-image` crate.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImageRenderer;

impl Renderer for ImageRenderer {
    fn svg_mask(&self, svg: &[u8], n: u32) -> Result<Alpha8, ImageError> {
        m80_image::svg_mask(svg, n)
    }
    fn decode(&self, src: &[u8]) -> Result<Rgba8, ImageError> {
        m80_image::decode(src, &Limits::ICON)
    }
    fn cover(&self, img: &Rgba8, w: u32, h: u32) -> Rgba8 {
        m80_image::cover(img, w, h)
    }
    fn fit(&self, img: &Rgba8, longest: u32) -> Rgba8 {
        m80_image::fit(img, longest)
    }
    fn png(&self, img: &Rgba8) -> Vec<u8> {
        m80_image::png(img)
    }
    fn png_alpha(&self, mask: &Alpha8) -> Vec<u8> {
        m80_image::png_alpha(mask)
    }
}

/// Calls made to a [`FakeRenderer`].
#[derive(Debug, Default)]
pub struct RenderCounts {
    /// `svg_mask` calls.
    pub masks: AtomicU64,
    /// `decode` calls.
    pub decodes: AtomicU64,
}

/// A deterministic stand-in for `m80-image` (tests). It is not an image library:
///
/// * `svg_mask`: an alpha pattern from the SVG's SHA-256 (as the contract's synthetic icons); text
///   without `<svg` is refused;
/// * `decode`: a PNG's header gives the size (`IHDR`), the pixels are a pattern from the file's
///   hash; a PNG whose colour type has alpha (4, 6) is translucent (alpha 200, the corners 0), others
///   are opaque. A
///   JPEG (`FF D8 FF`) is 64 x 48 and opaque, an SVG 448 x 448 with transparency; anything
///   else is `Unsupported`; more than 40 megapixels is `TooLarge`;
/// * `cover` / `fit`: `m80-image`'s (nearest-neighbour in its stub);
/// * `png` / `png_alpha`: real, uncompressed PNGs (RGB when every alpha is 255, as `m80-image`'s).
///
/// Clones share their counters.
#[derive(Debug, Default, Clone)]
pub struct FakeRenderer {
    counts: Arc<RenderCounts>,
}

impl FakeRenderer {
    /// A fresh fake.
    pub fn new() -> FakeRenderer {
        FakeRenderer::default()
    }

    /// `svg_mask` calls so far (library icons rendered).
    pub fn masks(&self) -> u64 {
        self.counts.masks.load(Ordering::SeqCst)
    }

    /// `decode` calls so far (images imported or rendered).
    pub fn decodes(&self) -> u64 {
        self.counts.decodes.load(Ordering::SeqCst)
    }

    /// Every render so far.
    pub fn renders(&self) -> u64 {
        self.masks() + self.decodes()
    }
}

fn pattern(seed: &[u8], w: u32, h: u32, alpha: bool) -> Rgba8 {
    let d = codec::sha256(seed);
    let (a, b, c) = (u32::from(d[0] | 1), u32::from(d[1] | 1), u32::from(d[2]));
    let px = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let v = ((x * a + y * b + c) & 0xFF) as u8;
            let a = if !alpha {
                255
            } else if (x == 0 || x == w - 1) && (y == 0 || y == h - 1) {
                0
            } else {
                200
            };
            [v, v.wrapping_add(85), v.wrapping_add(170), a]
        })
        .collect();
    Rgba8 { w, h, px }
}

impl Renderer for FakeRenderer {
    fn svg_mask(&self, svg: &[u8], n: u32) -> Result<Alpha8, ImageError> {
        self.counts.masks.fetch_add(1, Ordering::SeqCst);
        if !(1..=480).contains(&n) {
            return Err(ImageError::Param(format!("{n}")));
        }
        if !String::from_utf8_lossy(svg).contains("<svg") {
            return Err(ImageError::Unsupported);
        }
        let img = pattern(svg, n, n, false);
        Ok(Alpha8 {
            w: n,
            h: n,
            px: img.px.iter().map(|p| p[0]).collect(),
        })
    }

    fn decode(&self, src: &[u8]) -> Result<Rgba8, ImageError> {
        self.counts.decodes.fetch_add(1, Ordering::SeqCst);
        if src.len() as u64 > Limits::ICON.max_bytes {
            return Err(ImageError::TooLarge(format!("{} bytes", src.len())));
        }
        let (w, h, alpha) = if let Some((w, h, ct)) = codec::png_header(src) {
            (w, h, ct == 4 || ct == 6)
        } else if src.starts_with(&[0xFF, 0xD8, 0xFF]) {
            (64, 48, false)
        } else if String::from_utf8_lossy(&src[..src.len().min(512)]).contains("<svg") {
            (448, 448, true)
        } else {
            return Err(ImageError::Unsupported);
        };
        if w == 0 || h == 0 || w > 12_000 || h > 12_000 {
            return Err(ImageError::Corrupt(format!("{w} x {h}")));
        }
        if u64::from(w) * u64::from(h) > Limits::ICON.max_pixels {
            return Err(ImageError::TooLarge(format!("{w} x {h}")));
        }
        Ok(pattern(src, w, h, alpha))
    }

    fn cover(&self, img: &Rgba8, w: u32, h: u32) -> Rgba8 {
        m80_image::cover(img, w, h)
    }

    fn fit(&self, img: &Rgba8, longest: u32) -> Rgba8 {
        m80_image::fit(img, longest)
    }

    fn png(&self, img: &Rgba8) -> Vec<u8> {
        // as m80-image's: RGB when every alpha is 255, else RGBA
        if m80_image::has_transparency(img) {
            codec::png_rgba(img.w, img.h, &img.px)
        } else {
            let px: Vec<[u8; 3]> = img.px.iter().map(|p| [p[0], p[1], p[2]]).collect();
            codec::png_rgb(img.w, img.h, &px)
        }
    }

    fn png_alpha(&self, mask: &Alpha8) -> Vec<u8> {
        let px: Vec<[u8; 4]> = mask.px.iter().map(|&a| [255, 255, 255, a]).collect();
        codec::png_rgba(mask.w, mask.h, &px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_is_deterministic_and_counts() {
        let f = FakeRenderer::new();
        let a = f.svg_mask(b"<svg viewBox='0 0 24 24'/>", 36).unwrap();
        let b = f.svg_mask(b"<svg viewBox='0 0 24 24'/>", 36).unwrap();
        assert_eq!(a, b);
        assert_eq!((a.w, a.h, a.px.len()), (36, 36, 36 * 36));
        assert!(f.svg_mask(b"nope", 36).is_err());
        assert_eq!(f.masks(), 3);
        let png = codec::png_rgba(8, 4, &[[1, 2, 3, 255]; 32]);
        let img = f.decode(&png).unwrap();
        assert_eq!((img.w, img.h), (8, 4));
        assert!(m80_image::has_transparency(&img), "RGBA PNG: transparent corners");
        let rgb = f.decode(&codec::png_rgb(8, 4, &[[1, 2, 3]; 32])).unwrap();
        assert!(!m80_image::has_transparency(&rgb), "RGB PNG: opaque");
        assert!(f.decode(b"plain text").is_err());
        assert_eq!(f.decodes(), 3);
        let jpeg = f.decode(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]).unwrap();
        assert!(!m80_image::has_transparency(&jpeg));
        assert_eq!(codec::png_header(&f.png(&jpeg)), Some((64, 48, 2)), "opaque: RGB");
        assert_eq!(codec::png_header(&f.png(&img)).map(|h| h.2), Some(6), "RGBA");
    }

    /// With the real `m80-image` (once the imaging lane has replaced its stub): a Lucide SVG at 36
    /// gives a 1,308-byte fmt 2 file, twice the same bytes. While the crate is a stub its
    /// `svg_mask` answers `Unsupported` and there is nothing to measure.
    #[test]
    fn with_the_real_m80_image_a_lucide_svg_at_36_is_a_1308_byte_fmt_2_file() {
        let lib = super::super::library::Library::embedded();
        let svg = lib.get("lucide/square-terminal").unwrap().svg.as_bytes();
        let once = || {
            ImageRenderer
                .svg_mask(svg, 36)
                .map(|m| m80_image::encode_alpha(&m).unwrap().bytes)
        };
        match once() {
            Err(ImageError::Unsupported) => {} // the stub
            Err(e) => panic!("{e}"),
            Ok(a) => {
                assert_eq!(a.len(), 1308);
                assert_eq!(a[8], 2, "fmt 2");
                assert_eq!(once().unwrap(), a, "deterministic");
            }
        }
    }

    #[test]
    fn the_real_renderer_is_the_imaging_crate() {
        // Until m80-image's stub is replaced these are its stub answers; afterwards real ones. Either
        // way nothing panics.
        let r = ImageRenderer;
        let _ = r.svg_mask(b"<svg/>", 36);
        let _ = r.decode(b"not an image");
        let img = Rgba8::new(4, 4, vec![[0, 0, 0, 255]; 16]).unwrap();
        assert_eq!((r.cover(&img, 2, 3).w, r.cover(&img, 2, 3).h), (2, 3));
        assert_eq!(r.fit(&img, 448), img);
        let _ = r.png(&img);
    }
}
