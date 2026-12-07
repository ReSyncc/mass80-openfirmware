//! The recipes (README "Recipes"): whole jobs from a source file to a device file or a PNG.

use crate::scale::{check_crop, cover_region, resample};
use crate::source::sniff;
use crate::{
    blur, decode, encode, fit, flatten, home_text_region, legible, png, quantize, to_rgba, Crop,
    DeviceImage, Fmt, ImageError, Legibility, Limits, Probe, Quantize, Rect, Rgba8, COVER_SIZE,
    FILE_SIDE_MAX, WALLPAPER_SIZE,
};

/// The artwork background's blur: radius 16 (a 33 px window), three passes.
const ARTWORK_BLUR_RADIUS: u32 = 16;
const ARTWORK_BLUR_PASSES: u32 = 3;

fn whole(img: &Rgba8) -> Rect {
    Rect {
        x: 0,
        y: 0,
        w: img.w,
        h: img.h,
    }
}

/// Wallpapers: decode (`PICTURE`), the crop (or the centred square), 480 x 480, flattened over black,
/// darkened until legible over the Home text region, dithered, fmt 0.
pub(crate) fn wallpaper(
    src: &[u8],
    crop: Option<Crop>,
) -> Result<(DeviceImage, Legibility), ImageError> {
    let img = decode(src, &Limits::PICTURE)?;
    let c = match crop {
        Some(c) => {
            check_crop(c, img.w, img.h)?;
            c
        }
        None => crate::centre_square(img.w, img.h),
    };
    let side = WALLPAPER_SIZE;
    let square = resample(
        &img,
        Rect {
            x: c.x,
            y: c.y,
            w: c.size,
            h: c.size,
        },
        (side, side),
        Rect {
            x: 0,
            y: 0,
            w: side,
            h: side,
        },
    );
    drop(img);
    let (words, leg) = legible(&flatten(&square), &home_text_region());
    Ok((encode(side, side, Fmt::Rgb565, &words, &[])?, leg))
}

/// The media cover: decode (`PICTURE`), cover 84 x 84, flattened, dithered, fmt 0 (not darkened).
pub(crate) fn artwork_cover(src: &[u8]) -> Result<DeviceImage, ImageError> {
    let img = decode(src, &Limits::PICTURE)?;
    let small = cover_region(&img, whole(&img), COVER_SIZE, COVER_SIZE);
    drop(img);
    let words = quantize(&flatten(&small), Quantize::Dither);
    encode(COVER_SIZE, COVER_SIZE, Fmt::Rgb565, &words, &[])
}

/// The media background: decode (`PICTURE`), cover 480 x 480, flattened, blurred, darkened until legible,
/// dithered, fmt 0.
pub(crate) fn artwork_background(src: &[u8]) -> Result<(DeviceImage, Legibility), ImageError> {
    let img = decode(src, &Limits::PICTURE)?;
    let side = WALLPAPER_SIZE;
    let big = cover_region(&img, whole(&img), side, side);
    drop(img);
    let soft = blur(&flatten(&big), ARTWORK_BLUR_RADIUS, ARTWORK_BLUR_PASSES);
    let (words, leg) = legible(&soft, &home_text_region());
    Ok((encode(side, side, Fmt::Rgb565, &words, &[])?, leg))
}

/// The app's crop dialog: the picture's probe (as displayed) and a PNG of it fitted to `longest`.
pub(crate) fn source_preview(src: &[u8], longest: u32) -> Result<(Probe, Vec<u8>), ImageError> {
    if longest == 0 {
        return Err(ImageError::Param("a preview of 0 px".into()));
    }
    let img = decode(src, &Limits::PICTURE)?;
    let format = sniff(src).ok_or(ImageError::Unsupported)?;
    let probe = Probe {
        format,
        w: img.w,
        h: img.h,
    };
    let small = fit(&img, longest);
    drop(img);
    Ok((probe, png(&small)))
}

/// Thumbnails and previews: a device file expanded to 8 bits, scaled so its longer side is `size`
/// (1–480; the other side rounded half up, at least 1), as a PNG.
pub(crate) fn preview_png(file: &[u8], size: u32) -> Result<Vec<u8>, ImageError> {
    if !(1..=FILE_SIDE_MAX).contains(&size) {
        return Err(ImageError::Param(format!("preview size {size}: 1 to 480")));
    }
    let img = to_rgba(file)?;
    let long = img.w.max(img.h);
    let side = |s: u32| {
        let v = (2 * u64::from(s) * u64::from(size) + u64::from(long)) / (2 * u64::from(long));
        v.max(1) as u32
    };
    let (w, h) = (side(img.w), side(img.h));
    let out = if (w, h) == (img.w, img.h) {
        img
    } else {
        crate::resize(&img, w, h)
    };
    Ok(png(&out))
}
