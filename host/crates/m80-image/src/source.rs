//! Sources (README "Sources"): format detection by content, the limits, and the PNG and JPEG decoders
//! (SVG: [`crate::svg`]). Every decoder call is bounded before it allocates pixels: the file's size, then
//! each side and the pixel count from the header, then the decode into a buffer of exactly `w · h` pixels.
//! A malformed file is an error, never a panic: the third-party decoders run under [`guarded`] as well.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::{ImageError, Limits, Probe, Rgba8, SourceFormat, IMAGE_SIDE_MAX};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const JPEG_MAGIC: [u8; 3] = [0xFF, 0xD8, 0xFF];
/// What the PNG decoder may allocate besides the pixels (rows, chunks): its own default.
const PNG_INTERNAL_BYTES: usize = 64 << 20;

/// The format of `src` by its content (README "Sources"), or None.
pub(crate) fn sniff(src: &[u8]) -> Option<SourceFormat> {
    if src.starts_with(&PNG_MAGIC) {
        Some(SourceFormat::Png)
    } else if src.starts_with(&JPEG_MAGIC) {
        Some(SourceFormat::Jpeg)
    } else if crate::svg::looks_like_svg(src) {
        Some(SourceFormat::Svg)
    } else {
        None
    }
}

/// Runs a third-party decoder; a panic inside it becomes `Corrupt` (defence in depth: the decoders are
/// expected to return errors, and the crate's own code does not panic).
pub(crate) fn guarded<T>(
    what: &str,
    f: impl FnOnce() -> Result<T, ImageError>,
) -> Result<T, ImageError> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(ImageError::Corrupt(format!("{what}: the decoder failed"))))
}

/// `TooLarge` unless the file fits `limits.max_bytes`.
pub(crate) fn check_bytes(src: &[u8], limits: &Limits) -> Result<(), ImageError> {
    if src.len() as u64 > limits.max_bytes {
        return Err(ImageError::TooLarge(format!(
            "{} bytes, more than {}",
            src.len(),
            limits.max_bytes
        )));
    }
    Ok(())
}

/// The largest side `limits` allow (never above what an [`Rgba8`] may hold).
fn max_side(limits: &Limits) -> u32 {
    limits.max_side.min(IMAGE_SIDE_MAX)
}

/// `Corrupt` for a zero side, `TooLarge` for a side or a pixel count above the limits.
pub(crate) fn check_size(w: u64, h: u64, limits: &Limits) -> Result<(u32, u32), ImageError> {
    if w == 0 || h == 0 {
        return Err(ImageError::Corrupt(format!("{w} x {h} px")));
    }
    let side = u64::from(max_side(limits));
    if w > side || h > side {
        return Err(ImageError::TooLarge(format!(
            "{w} x {h} px, a side above {side}"
        )));
    }
    if w * h > limits.max_pixels {
        return Err(ImageError::TooLarge(format!(
            "{w} x {h} = {} px, more than {}",
            w * h,
            limits.max_pixels
        )));
    }
    Ok((w as u32, h as u32))
}

/// What a source file is (README "Sources"): format and displayed size, under `limits`.
pub(crate) fn probe(src: &[u8], limits: &Limits) -> Result<Probe, ImageError> {
    check_bytes(src, limits)?;
    match sniff(src) {
        None => Err(ImageError::Unsupported),
        Some(SourceFormat::Png) => {
            let (w, h) = guarded("png", || {
                let reader = png_reader(src)?;
                let (w, h) = reader.info().size();
                check_size(u64::from(w), u64::from(h), limits)
            })?;
            Ok(Probe {
                format: SourceFormat::Png,
                w,
                h,
            })
        }
        Some(SourceFormat::Jpeg) => {
            let (w, h, _) = guarded("jpeg", || jpeg_header(src, limits))?;
            Ok(Probe {
                format: SourceFormat::Jpeg,
                w,
                h,
            })
        }
        Some(SourceFormat::Svg) => {
            let longest = limits.svg_longest.ok_or(ImageError::Unsupported)?;
            let (w, h) = crate::svg::rendered_size(src, longest)?;
            Ok(Probe {
                format: SourceFormat::Svg,
                w,
                h,
            })
        }
    }
}

/// A source file to straight RGBA8, as displayed (README "Sources").
pub(crate) fn decode(src: &[u8], limits: &Limits) -> Result<Rgba8, ImageError> {
    check_bytes(src, limits)?;
    match sniff(src) {
        None => Err(ImageError::Unsupported),
        Some(SourceFormat::Png) => guarded("png", || decode_png(src, limits)),
        Some(SourceFormat::Jpeg) => guarded("jpeg", || decode_jpeg(src, limits)),
        Some(SourceFormat::Svg) => {
            let longest = limits.svg_longest.ok_or(ImageError::Unsupported)?;
            crate::svg::decode(src, longest)
        }
    }
}

/// The format and size of a PNG or JPEG under `limits` (an SVG's embedded images), else an error.
pub(crate) fn probe_raster(src: &[u8], limits: &Limits) -> Result<Probe, ImageError> {
    match sniff(src) {
        Some(SourceFormat::Png | SourceFormat::Jpeg) => probe(src, limits),
        _ => Err(ImageError::Unsupported),
    }
}

// ---- PNG -----------------------------------------------------------------------------------------

fn png_error(e: png::DecodingError) -> ImageError {
    match e {
        png::DecodingError::LimitsExceeded => ImageError::TooLarge(format!("png: {e}")),
        e => ImageError::Corrupt(format!("png: {e}")),
    }
}

/// A PNG reader past the header: palette, low bit depths and `tRNS` expanded, 16 bits reduced to the
/// high byte (`v >> 8`), an alpha channel added, text and ICC chunks skipped.
fn png_reader(src: &[u8]) -> Result<png::Reader<Cursor<&[u8]>>, ImageError> {
    let mut d = png::Decoder::new_with_limits(
        Cursor::new(src),
        png::Limits {
            bytes: PNG_INTERNAL_BYTES,
        },
    );
    d.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA,
    );
    d.set_ignore_text_chunk(true);
    d.set_ignore_iccp_chunk(true);
    d.read_info().map_err(png_error)
}

fn decode_png(src: &[u8], limits: &Limits) -> Result<Rgba8, ImageError> {
    let mut reader = png_reader(src)?;
    let (w, h) = reader.info().size();
    let (w, h) = check_size(u64::from(w), u64::from(h), limits)?;
    let n = w as usize * h as usize;
    let (colour, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight {
        return Err(ImageError::Corrupt(format!("png: {depth:?} output")));
    }
    let channels = match colour {
        png::ColorType::Rgba => 4,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Grayscale => 1,
        png::ColorType::Indexed => {
            return Err(ImageError::Corrupt("png: palette not expanded".into()))
        }
    };
    if reader.output_buffer_size() != Some(n * channels) {
        return Err(ImageError::Corrupt("png: unexpected frame size".into()));
    }
    let mut px = vec![[0u8, 0, 0, 255]; n];
    if channels == 4 {
        reader
            .next_frame(px.as_flattened_mut())
            .map_err(png_error)?;
    } else {
        let mut buf = vec![0u8; n * channels];
        reader.next_frame(&mut buf).map_err(png_error)?;
        for (p, s) in px.iter_mut().zip(buf.chunks_exact(channels)) {
            *p = match *s {
                [r, g, b] => [r, g, b, 255],
                [v, a] => [v, v, v, a],
                [v] => [v, v, v, 255],
                _ => *p,
            };
        }
    }
    Ok(Rgba8 { w, h, px })
}

// ---- JPEG ----------------------------------------------------------------------------------------

fn jpeg_error(e: zune_jpeg::errors::DecodeErrors) -> ImageError {
    use zune_jpeg::errors::DecodeErrors;
    match e {
        DecodeErrors::Unsupported(_) => ImageError::Unsupported,
        DecodeErrors::LargeDimensions(_) => ImageError::TooLarge(format!("jpeg: {e}")),
        e => ImageError::Corrupt(format!("jpeg: {e}")),
    }
}

/// A JPEG decoder: RGB output (grey, YCbCr, CMYK and YCCK converted by the decoder; RGB because
/// zune-jpeg 0.5.15's CMYK-to-RGBA conversion writes 3-byte pixels into 4-byte rows), strict (a truncated
/// or non-conforming file is an error, not a guess), the portable code paths only, every size the format
/// can state (the caller checks the limits after the header).
fn jpeg_decoder(src: &[u8]) -> zune_jpeg::JpegDecoder<Cursor<&[u8]>> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX))
        .set_strict_mode(true)
        .set_use_unsafe(false);
    zune_jpeg::JpegDecoder::new_with_options(Cursor::new(src), opts)
}

/// The displayed size and the EXIF orientation (1–8) of a JPEG under `limits`.
fn jpeg_header(src: &[u8], limits: &Limits) -> Result<(u32, u32, u8), ImageError> {
    let mut d = jpeg_decoder(src);
    d.decode_headers().map_err(jpeg_error)?;
    let (w, h) = d
        .dimensions()
        .ok_or_else(|| ImageError::Corrupt("jpeg: no frame header".into()))?;
    let o = d.exif().map_or(1, |e| exif_orientation(e));
    let (w, h) = check_size(w as u64, h as u64, limits)?;
    Ok(if o >= 5 { (h, w, o) } else { (w, h, o) })
}

fn decode_jpeg(src: &[u8], limits: &Limits) -> Result<Rgba8, ImageError> {
    let mut d = jpeg_decoder(src);
    d.decode_headers().map_err(jpeg_error)?;
    let (w, h) = d
        .dimensions()
        .ok_or_else(|| ImageError::Corrupt("jpeg: no frame header".into()))?;
    let o = d.exif().map_or(1, |e| exif_orientation(e));
    let (w, h) = check_size(w as u64, h as u64, limits)?;
    let n = w as usize * h as usize;
    if d.output_buffer_size() != Some(n * 3) {
        return Err(ImageError::Corrupt("jpeg: unexpected output size".into()));
    }
    // RGB into the front of the RGBA buffer, then spread to 4 bytes a pixel from the back (pixel i reads
    // bytes 3i.. and writes 4i..: never a byte a smaller i still has to read)
    let mut px = vec![[0u8; 4]; n];
    let bytes = px.as_flattened_mut();
    d.decode_into(bytes).map_err(jpeg_error)?;
    for i in (0..n).rev() {
        let (r, g, b) = (bytes[3 * i], bytes[3 * i + 1], bytes[3 * i + 2]);
        bytes[4 * i..4 * i + 4].copy_from_slice(&[r, g, b, 255]);
    }
    Ok(orient(Rgba8 { w, h, px }, o))
}

/// The EXIF Orientation (tag 0x0112) of a TIFF structure (what follows `Exif\0\0` in APP1): 1–8, or 1
/// for anything missing, out of range or malformed.
pub(crate) fn exif_orientation(exif: &[u8]) -> u8 {
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let le = match tiff.get(..4) {
        Some([b'I', b'I', 42, 0]) => true,
        Some([b'M', b'M', 0, 42]) => false,
        _ => return 1,
    };
    let u16_at = |i: usize| {
        tiff.get(i..i + 2).map(|b| {
            if le {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        })
    };
    let u32_at = |i: usize| {
        tiff.get(i..i + 4).map(|b| {
            let b = [b[0], b[1], b[2], b[3]];
            if le {
                u32::from_le_bytes(b)
            } else {
                u32::from_be_bytes(b)
            }
        })
    };
    let Some(ifd) = u32_at(4).map(|o| o as usize) else {
        return 1;
    };
    let Some(count) = u16_at(ifd) else {
        return 1;
    };
    for k in 0..usize::from(count) {
        let e = ifd + 2 + 12 * k;
        let (Some(tag), Some(kind), Some(n)) = (u16_at(e), u16_at(e + 2), u32_at(e + 4)) else {
            return 1;
        };
        if tag == 0x0112 {
            // SHORT, one value, stored at the start of the value field
            return match (kind, n, u16_at(e + 8)) {
                (3, 1, Some(v @ 1..=8)) => v as u8,
                _ => 1,
            };
        }
    }
    1
}

/// The stored image turned as EXIF orientation `o` says, so that it is the picture as displayed.
pub(crate) fn orient(img: Rgba8, o: u8) -> Rgba8 {
    if !(2..=8).contains(&o) {
        return img;
    }
    let (sw, sh) = (img.w as usize, img.h as usize);
    let (dw, dh) = if o >= 5 { (sh, sw) } else { (sw, sh) };
    let mut px = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        for x in 0..dw {
            let (sx, sy) = match o {
                2 => (sw - 1 - x, y),
                3 => (sw - 1 - x, sh - 1 - y),
                4 => (x, sh - 1 - y),
                5 => (y, x),
                6 => (y, sh - 1 - x),
                7 => (sw - 1 - y, sh - 1 - x),
                _ => (sw - 1 - y, x), // 8
            };
            px.push(img.px[sy * sw + sx]);
        }
    }
    Rgba8 {
        w: dw as u32,
        h: dh as u32,
        px,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiff(le: bool, entries: &[(u16, u16, u32, u16)]) -> Vec<u8> {
        let mut t = if le {
            vec![b'I', b'I', 42, 0, 8, 0, 0, 0]
        } else {
            vec![b'M', b'M', 0, 42, 0, 0, 0, 8]
        };
        let p16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let p32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        t.extend_from_slice(&p16(entries.len() as u16));
        for &(tag, kind, n, v) in entries {
            t.extend_from_slice(&p16(tag));
            t.extend_from_slice(&p16(kind));
            t.extend_from_slice(&p32(n));
            t.extend_from_slice(&p16(v));
            t.extend_from_slice(&[0, 0]);
        }
        t
    }

    #[test]
    fn exif_orientation_both_byte_orders_and_bad_values() {
        for le in [true, false] {
            for o in 1..=8u16 {
                let t = tiff(le, &[(0x0100, 3, 1, 640), (0x0112, 3, 1, o)]);
                assert_eq!(exif_orientation(&t), o as u8);
                let mut with_prefix = b"Exif\0\0".to_vec();
                with_prefix.extend_from_slice(&t);
                assert_eq!(exif_orientation(&with_prefix), o as u8);
            }
            for bad in [0u16, 9, 0xFFFF] {
                assert_eq!(exif_orientation(&tiff(le, &[(0x0112, 3, 1, bad)])), 1);
            }
            // the wrong type or count, no tag
            assert_eq!(exif_orientation(&tiff(le, &[(0x0112, 4, 1, 6)])), 1);
            assert_eq!(exif_orientation(&tiff(le, &[(0x0112, 3, 2, 6)])), 1);
            assert_eq!(exif_orientation(&tiff(le, &[(0x0100, 3, 1, 6)])), 1);
        }
        // truncated anywhere: 1, never a panic
        let t = tiff(true, &[(0x0100, 3, 1, 640), (0x0112, 3, 1, 6)]);
        for n in 0..t.len() {
            let o = exif_orientation(&t[..n]);
            // the value is complete two bytes before the entry's end
            let want = if n >= t.len() - 2 { 6 } else { 1 };
            assert_eq!(o, want, "{n}");
        }
        assert_eq!(exif_orientation(b"garbage"), 1);
        let mut far = t.clone();
        far[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(exif_orientation(&far), 1);
    }

    #[test]
    fn orientations_turn_a_2_by_3_picture() {
        // stored 2 x 3: a b / c d / e f
        let img = |w, h, v: &[u8]| Rgba8 {
            w,
            h,
            px: v.iter().map(|&c| [c, 0, 0, 255]).collect(),
        };
        let s = img(2, 3, b"abcdef");
        let shown = |o| {
            let r = orient(s.clone(), o);
            (r.w, r.h, r.px.iter().map(|p| p[0]).collect::<Vec<u8>>())
        };
        assert_eq!(shown(1), (2, 3, b"abcdef".to_vec()));
        assert_eq!(shown(2), (2, 3, b"badcfe".to_vec()));
        assert_eq!(shown(3), (2, 3, b"fedcba".to_vec()));
        assert_eq!(shown(4), (2, 3, b"efcdab".to_vec()));
        assert_eq!(shown(5), (3, 2, b"acebdf".to_vec()));
        assert_eq!(shown(6), (3, 2, b"ecafdb".to_vec()));
        assert_eq!(shown(7), (3, 2, b"fdbeca".to_vec()));
        assert_eq!(shown(8), (3, 2, b"bdface".to_vec()));
    }
}
