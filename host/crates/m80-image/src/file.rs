//! Device image files (the theme contract's "Image files": `M80I`, fmt 0 / 1 / 2) and PNG for the app.

use sha2::{Digest, Sha256};

use crate::{
    has_transparency, quantize, Alpha8, DeviceImage, Fmt, ImageError, Quantize, Rgb8, Rgba8,
    FILE_SIDE_MAX, HEADER_LEN,
};

/// The magic of a device image file.
const MAGIC: &[u8; 4] = b"M80I";

fn count(w: u32, h: u32) -> usize {
    usize::try_from(u64::from(w) * u64::from(h)).unwrap_or(usize::MAX)
}

pub(crate) fn encode(
    w: u32,
    h: u32,
    fmt: Fmt,
    rgb565: &[u16],
    alpha: &[u8],
) -> Result<DeviceImage, ImageError> {
    if !(1..=FILE_SIDE_MAX).contains(&w) || !(1..=FILE_SIDE_MAX).contains(&h) {
        return Err(ImageError::Param(format!(
            "{w} x {h}: sides must be 1 to 480"
        )));
    }
    let n = count(w, h);
    let (colour, with_alpha) = match fmt {
        Fmt::Rgb565 => (true, false),
        Fmt::Rgb565A8 => (true, true),
        Fmt::A8 => (false, true),
    };
    if colour && rgb565.len() != n {
        return Err(ImageError::Param(format!(
            "{} colour words for {n} pixels",
            rgb565.len()
        )));
    }
    if !colour && !rgb565.is_empty() {
        return Err(ImageError::Param("a colour plane for fmt 2".into()));
    }
    if with_alpha && alpha.len() != n {
        return Err(ImageError::Param(format!(
            "{} alpha bytes for {n} pixels",
            alpha.len()
        )));
    }
    if !with_alpha && !alpha.is_empty() {
        return Err(ImageError::Param("an alpha plane for fmt 0".into()));
    }
    let mut bytes = Vec::with_capacity(HEADER_LEN + rgb565.len() * 2 + alpha.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(w as u16).to_le_bytes());
    bytes.extend_from_slice(&(h as u16).to_le_bytes());
    bytes.extend_from_slice(&[fmt as u8, 0, 0, 0]);
    for word in rgb565 {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(alpha);
    let sha256 = Sha256::digest(&bytes).into();
    Ok(DeviceImage {
        w: w as u16,
        h: h as u16,
        fmt,
        bytes,
        sha256,
    })
}

pub(crate) fn encode_rgba(img: &Rgba8, fmt: Fmt, q: Quantize) -> Result<DeviceImage, ImageError> {
    if fmt == Fmt::A8 && q == Quantize::Dither {
        return Err(ImageError::Param("fmt 2 is never dithered".into()));
    }
    if !crate::scale::sane(img) {
        return Err(ImageError::Param(format!(
            "{} pixels for {} x {}",
            img.px.len(),
            img.w,
            img.h
        )));
    }
    let alpha = || img.px.iter().map(|p| p[3]).collect::<Vec<u8>>();
    let colour = || {
        quantize(
            &Rgb8 {
                w: img.w,
                h: img.h,
                px: img.px.iter().map(|p| [p[0], p[1], p[2]]).collect(),
            },
            q,
        )
    };
    match fmt {
        Fmt::Rgb565 => encode(img.w, img.h, fmt, &colour(), &[]),
        Fmt::Rgb565A8 => {
            let a = alpha();
            let mut words = colour();
            for (w, a) in words.iter_mut().zip(&a) {
                if *a == 0 {
                    *w = 0;
                }
            }
            encode(img.w, img.h, fmt, &words, &a)
        }
        Fmt::A8 => encode(img.w, img.h, fmt, &[], &alpha()),
    }
}

pub(crate) fn encode_alpha(mask: &Alpha8) -> Result<DeviceImage, ImageError> {
    encode(mask.w, mask.h, Fmt::A8, &[], &mask.px)
}

pub(crate) fn parse(file: &[u8]) -> Result<(u16, u16, Fmt), ImageError> {
    if file.len() < HEADER_LEN || &file[..4] != MAGIC {
        return Err(ImageError::Corrupt("not an M80I file".into()));
    }
    let w = u16::from_le_bytes([file[4], file[5]]);
    let h = u16::from_le_bytes([file[6], file[7]]);
    if !(1..=FILE_SIDE_MAX).contains(&u32::from(w)) || !(1..=FILE_SIDE_MAX).contains(&u32::from(h))
    {
        return Err(ImageError::Corrupt(format!(
            "{w} x {h}: sides must be 1 to 480"
        )));
    }
    let (fmt, per_pixel) = match file[8] {
        0 => (Fmt::Rgb565, 2),
        1 => (Fmt::Rgb565A8, 3),
        2 => (Fmt::A8, 1),
        f => return Err(ImageError::Corrupt(format!("fmt {f}"))),
    };
    let want = HEADER_LEN + count(u32::from(w), u32::from(h)) * per_pixel;
    if file.len() != want {
        return Err(ImageError::Corrupt(format!(
            "{} bytes, {want} expected",
            file.len()
        )));
    }
    Ok((w, h, fmt))
}

pub(crate) fn to_rgba(file: &[u8]) -> Result<Rgba8, ImageError> {
    let (w, h, fmt) = parse(file)?;
    let n = count(u32::from(w), u32::from(h));
    let data = &file[HEADER_LEN..];
    let word = |i: usize| u16::from_le_bytes([data[2 * i], data[2 * i + 1]]);
    let px = (0..n)
        .map(|i| match fmt {
            Fmt::Rgb565 => {
                let [r, g, b] = crate::expand565(word(i));
                [r, g, b, 255]
            }
            Fmt::Rgb565A8 => {
                let [r, g, b] = crate::expand565(word(i));
                [r, g, b, data[2 * n + i]]
            }
            Fmt::A8 => [0, 0, 0, data[i]],
        })
        .collect();
    Ok(Rgba8 {
        w: u32::from(w),
        h: u32::from(h),
        px,
    })
}

/// An 8-bit PNG (the encoder's balanced compression and adaptive filter: deterministic for one crate
/// version); empty for a picture with an empty side or the wrong number of samples.
fn png_bytes(w: u32, h: u32, colour: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(colour);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Balanced);
    let ok = e
        .write_header()
        .and_then(|mut wr| wr.write_image_data(data).and_then(|()| wr.finish()));
    if ok.is_err() {
        out.clear();
    }
    out
}

pub(crate) fn png(img: &Rgba8) -> Vec<u8> {
    if has_transparency(img) {
        png_bytes(img.w, img.h, png::ColorType::Rgba, img.px.as_flattened())
    } else {
        let rgb: Vec<u8> = img.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        png_bytes(img.w, img.h, png::ColorType::Rgb, &rgb)
    }
}

pub(crate) fn png_alpha(mask: &Alpha8) -> Vec<u8> {
    let ga: Vec<u8> = mask.px.iter().flat_map(|&a| [255, a]).collect();
    png_bytes(mask.w, mask.h, png::ColorType::GrayscaleAlpha, &ga)
}
