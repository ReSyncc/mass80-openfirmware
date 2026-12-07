//! The recipes and PNG output (README "Recipes"; "Acceptance tests", Service, "Recipes" and the PNG
//! checks of "For Quick Actions"): sizes and file lengths, the legibility outcome, crops in displayed
//! pixels, previews, determinism, and the IPC line budget of the largest preview.

mod common;

use common::*;
use m80_image::*;

const WALLPAPER_BYTES: usize = 12 + 480 * 480 * 2;

fn noise(w: u32, h: u32, seed: u32) -> impl Fn(u32, u32) -> [u8; 3] {
    move |x, y| {
        let mut v = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ seed)
            .wrapping_mul(2_654_435_761);
        v ^= v >> 13;
        let _ = (w, h);
        [v as u8, (v >> 8) as u8, (v >> 16) as u8]
    }
}

#[test]
fn a_white_picture_is_darkened_until_white_text_reaches_7_to_1() {
    let white = png_rgb(64, 48, |_, _| [255, 255, 255]);
    let (file, leg) = wallpaper(&white, None).unwrap();
    assert_eq!(file.bytes.len(), WALLPAPER_BYTES);
    assert_eq!(file.bytes.len(), 460_812);
    assert_eq!(parse(&file.bytes).unwrap(), (480, 480, Fmt::Rgb565));
    assert_eq!((file.w, file.h, file.fmt), (480, 480, Fmt::Rgb565));
    assert!(leg.contrast >= 7.0, "{leg:?}");
    assert!(leg.k < 60, "{leg:?}");
    // and it is the first K that passes: the next lighter step fails
    let flat = flatten(&Rgba8::new(480, 480, vec![[255, 255, 255, 255]; 480 * 480]).unwrap());
    let lighter = quantize(&darken(&flat, leg.k + 5), Quantize::Dither);
    let y = y98(&lighter, 480, &home_text_region());
    assert!((1.05) / (y + 0.05) < 7.0, "K + 5 would have passed");
    assert_eq!(
        file.path(WALLPAPER_DIR),
        format!("/cache/wallpapers/{}", file.hex())
    );
}

#[test]
fn a_dark_picture_keeps_the_designs_40_percent() {
    let dark = png_rgb(64, 48, |x, y| [20 + (x % 7) as u8, 24, 30 + (y % 5) as u8]);
    let (file, leg) = wallpaper(&dark, None).unwrap();
    assert_eq!(leg.k, 60);
    assert!(leg.contrast >= 7.0);
    assert_eq!(file.bytes.len(), WALLPAPER_BYTES);
}

#[test]
fn the_crop_is_in_displayed_pixels() {
    // left half white, right half black: the right square is dark (K = 60), the left one light
    let pic = png_rgb(
        200,
        100,
        |x, _| if x < 100 { [255, 255, 255] } else { [0, 0, 0] },
    );
    let right = wallpaper(
        &pic,
        Some(Crop {
            x: 100,
            y: 0,
            size: 100,
        }),
    )
    .unwrap();
    assert_eq!(right.1.k, 60);
    assert!(to_rgba(&right.0.bytes)
        .unwrap()
        .px
        .iter()
        .all(|p| *p == [0, 0, 0, 255]));
    let left = wallpaper(
        &pic,
        Some(Crop {
            x: 0,
            y: 0,
            size: 100,
        }),
    )
    .unwrap();
    assert!(left.1.k < 60);
    // the centred square straddles both
    let centre = wallpaper(&pic, None).unwrap();
    assert_ne!(centre.0, left.0);
    assert_ne!(centre.0, right.0);
    // outside the picture, or empty
    for c in [
        Crop {
            x: 101,
            y: 0,
            size: 100,
        },
        Crop {
            x: 0,
            y: 1,
            size: 100,
        },
        Crop {
            x: 0,
            y: 0,
            size: 0,
        },
        Crop {
            x: u32::MAX,
            y: 0,
            size: 2,
        },
    ] {
        assert_eq!(
            wallpaper(&pic, Some(c)).map(|_| ()),
            Err(ImageError::Crop),
            "{c:?}"
        );
    }
    // a JPEG stored 3 x 2 and shown 2 x 3 (EXIF orientation 6): the crop is checked against 2 x 3
    let turned = data("orient_6.jpg");
    assert!(wallpaper(
        &turned,
        Some(Crop {
            x: 0,
            y: 1,
            size: 2
        })
    )
    .is_ok());
    assert_eq!(
        wallpaper(
            &turned,
            Some(Crop {
                x: 1,
                y: 0,
                size: 2
            })
        )
        .map(|_| ()),
        Err(ImageError::Crop)
    );
}

#[test]
fn recipe_sizes_and_errors() {
    let pic = png_rgb(120, 90, noise(120, 90, 1));
    let cover = artwork_cover(&pic).unwrap();
    assert_eq!((cover.w, cover.h, cover.bytes.len()), (84, 84, 14_124));
    assert_eq!(parse(&cover.bytes).unwrap(), (84, 84, Fmt::Rgb565));
    let (bg, leg) = artwork_background(&pic).unwrap();
    assert_eq!(bg.bytes.len(), 460_812);
    assert!(leg.contrast >= 7.0 || leg.k == 5, "{leg:?}");
    // pictures only: no SVG, nothing unknown
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/>";
    for r in [
        wallpaper(svg, None).map(|_| ()),
        artwork_cover(svg).map(|_| ()),
        artwork_background(svg).map(|_| ()),
        source_preview(svg, 448).map(|_| ()),
        wallpaper(b"GIF89a", None).map(|_| ()),
    ] {
        assert_eq!(r, Err(ImageError::Unsupported));
    }
    assert!(matches!(
        wallpaper(&pic[..pic.len() / 2], None),
        Err(ImageError::Corrupt(_))
    ));
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let pic = png_rgba(97, 61, |x, y| {
        [(x * 3) as u8, (y * 4) as u8, (x ^ y) as u8, (x * y) as u8]
    });
    assert_eq!(
        wallpaper(&pic, None).unwrap(),
        wallpaper(&pic, None).unwrap()
    );
    assert_eq!(artwork_cover(&pic).unwrap(), artwork_cover(&pic).unwrap());
    assert_eq!(
        artwork_background(&pic).unwrap(),
        artwork_background(&pic).unwrap()
    );
    assert_eq!(
        source_preview(&pic, 48).unwrap(),
        source_preview(&pic, 48).unwrap()
    );
    let svg = std::fs::read(repo().join("design/assets/icons/lucide/activity.svg")).unwrap();
    assert_eq!(svg_mask(&svg, 36).unwrap(), svg_mask(&svg, 36).unwrap());
    assert_eq!(
        decode(&svg, &Limits::ICON).unwrap(),
        decode(&svg, &Limits::ICON).unwrap()
    );
}

#[test]
fn source_preview_fits_the_picture_and_reports_its_displayed_size() {
    let pic = png_rgb(1000, 750, noise(1000, 750, 7));
    let (p, png_bytes) = source_preview(&pic, 448).unwrap();
    assert_eq!((p.format, p.w, p.h), (SourceFormat::Png, 1000, 750));
    let (w, h, colour, _) = read_png(&png_bytes);
    assert_eq!((w, h, colour), (448, 336, png::ColorType::Rgb));
    // a small picture is not scaled up
    let (p, small) = source_preview(&png_rgb(40, 30, |_, _| [1, 2, 3]), 448).unwrap();
    assert_eq!((p.w, p.h), (40, 30));
    assert_eq!(read_png(&small).0, 40);
    // a JPEG shown turned: the displayed size
    let (p, _) = source_preview(&data("orient_8.jpg"), 448).unwrap();
    assert_eq!((p.format, p.w, p.h), (SourceFormat::Jpeg, 2, 3));
    assert!(matches!(source_preview(&pic, 0), Err(ImageError::Param(_))));
}

#[test]
fn preview_png_scales_a_device_file_and_its_largest_result_fits_one_ipc_line() {
    // the worst case of `imaging.image`: a noise picture's wallpaper at 480, as base64 in a JSON line
    let pic = png_rgb(480, 480, noise(480, 480, 3));
    let (file, _) = wallpaper(&pic, None).unwrap();
    let full = preview_png(&file.bytes, 480).unwrap();
    let (w, h, colour, samples) = read_png(&full);
    assert_eq!((w, h, colour), (480, 480, png::ColorType::Rgb));
    let back = to_rgba(&file.bytes).unwrap();
    let rgb: Vec<u8> = back.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    assert_eq!(samples, rgb, "at 480 the PNG is the device file's pixels");
    let line = 64 + full.len().div_ceil(3) * 4;
    assert!(line < 1 << 20, "{line} bytes");
    // thumbnails
    let thumb = preview_png(&file.bytes, 128).unwrap();
    assert_eq!(read_png(&thumb).0, 128);
    // a non-square file: its longer side to `size`; fmt 2: black with the mask as alpha
    let mask = Alpha8 {
        w: 40,
        h: 20,
        px: (0..800).map(|i| (i % 256) as u8).collect(),
    };
    let icon = encode_alpha(&mask).unwrap();
    let (w, h, colour, _) = read_png(&preview_png(&icon.bytes, 80).unwrap());
    assert_eq!((w, h, colour), (80, 40, png::ColorType::Rgba));
    let (_, _, _, same) = read_png(&preview_png(&icon.bytes, 40).unwrap());
    assert!(same
        .chunks(4)
        .zip(&mask.px)
        .all(|(p, &a)| p == [0, 0, 0, a]));
    for bad in [0, 481] {
        assert!(matches!(
            preview_png(&file.bytes, bad),
            Err(ImageError::Param(_))
        ));
    }
    assert!(matches!(
        preview_png(b"M80I", 128),
        Err(ImageError::Corrupt(_))
    ));
    assert!(matches!(
        preview_png(&file.bytes[..1000], 128),
        Err(ImageError::Corrupt(_))
    ));
}

#[test]
fn png_is_rgb_when_opaque_rgba_otherwise_and_png_alpha_is_white() {
    let opaque = Rgba8::new(3, 2, vec![[10, 20, 30, 255]; 6]).unwrap();
    let (w, h, colour, samples) = read_png(&png(&opaque));
    assert_eq!((w, h, colour), (3, 2, png::ColorType::Rgb));
    assert_eq!(samples, [10, 20, 30].repeat(6));
    let mut clear = opaque.clone();
    clear.px[4] = [1, 2, 3, 254];
    let (_, _, colour, samples) = read_png(&png(&clear));
    assert_eq!(colour, png::ColorType::Rgba);
    assert_eq!(&samples[16..20], &[1, 2, 3, 254]);
    // round trip through the decoder
    assert_eq!(decode(&png(&clear), &Limits::ICON).unwrap(), clear);
    let mask = Alpha8 {
        w: 4,
        h: 3,
        px: (0..12).map(|i| i * 20).collect(),
    };
    let (w, h, colour, samples) = read_png(&png_alpha(&mask));
    assert_eq!((w, h, colour), (4, 3, png::ColorType::GrayscaleAlpha));
    let want: Vec<u8> = mask.px.iter().flat_map(|&a| [255, a]).collect();
    assert_eq!(samples, want);
    assert_eq!(png(&opaque), png(&opaque), "deterministic");
    // degenerate: an empty side gives no PNG, never a panic
    assert!(png(&Rgba8 {
        w: 0,
        h: 0,
        px: vec![]
    })
    .is_empty());
    assert!(png_alpha(&Alpha8 {
        w: 2,
        h: 2,
        px: vec![1]
    })
    .is_empty());
}
