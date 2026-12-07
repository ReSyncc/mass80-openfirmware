//! Sources (README "Sources"; "Acceptance tests", Service, "Decoding"): every PNG kind the contract
//! names, made here with the `png` crate (interlaced written byte by byte, since the crate does not write
//! Adam7), the checked-in JPEGs of `tests/data/` (baseline, progressive, grey, CMYK, and a 2 x 3 picture
//! under each EXIF orientation), the limits, and malformed files: truncated, lying headers, garbage.

mod common;

use common::*;
use m80_image::*;

fn decode_pic(src: &[u8]) -> Result<Rgba8, ImageError> {
    decode(src, &Limits::PICTURE)
}

#[test]
fn png_grey_grey_alpha_palette_trns_rgb16_rgba_and_interlaced() {
    use png::{BitDepth as D, ColorType as C};
    // grey 8-bit, 2 x 1
    let g = png_with(2, 1, C::Grayscale, D::Eight, &[10, 250], None);
    assert_eq!(
        decode_pic(&g).unwrap().px,
        [[10, 10, 10, 255], [250, 250, 250, 255]]
    );
    // grey 4-bit: values 0x0 and 0xF expand to 0 and 255
    let g4 = png_with(2, 1, C::Grayscale, D::Four, &[0x0F], None);
    assert_eq!(
        decode_pic(&g4).unwrap().px,
        [[0, 0, 0, 255], [255, 255, 255, 255]]
    );
    // grey + alpha
    let ga = png_with(2, 1, C::GrayscaleAlpha, D::Eight, &[10, 0, 200, 128], None);
    assert_eq!(
        decode_pic(&ga).unwrap().px,
        [[10, 10, 10, 0], [200, 200, 200, 128]]
    );
    // palette with tRNS (entry 1 half transparent, entry 2 without an alpha entry: opaque)
    let plte = [255, 0, 0, 0, 255, 0, 0, 0, 255];
    let pal = png_with(
        3,
        1,
        C::Indexed,
        D::Eight,
        &[0, 1, 2],
        Some((&plte, &[255, 100])),
    );
    assert_eq!(
        decode_pic(&pal).unwrap().px,
        [[255, 0, 0, 255], [0, 255, 0, 100], [0, 0, 255, 255]]
    );
    // RGB 16-bit: reduced by v >> 8
    let rgb16 = png_with(
        1,
        1,
        C::Rgb,
        D::Sixteen,
        &[0x12, 0xFF, 0xAB, 0x01, 0x00, 0x80],
        None,
    );
    assert_eq!(decode_pic(&rgb16).unwrap().px, [[0x12, 0xAB, 0x00, 255]]);
    // RGBA
    let rgba = png_rgba(2, 2, |x, y| [x as u8 * 100, y as u8 * 100, 7, 50 + x as u8]);
    let img = decode_pic(&rgba).unwrap();
    assert_eq!((img.w, img.h), (2, 2));
    assert_eq!(
        img.px,
        [
            [0, 0, 7, 50],
            [100, 0, 7, 51],
            [0, 100, 7, 50],
            [100, 100, 7, 51]
        ]
    );
    // Adam7, 11 x 9 (every pass present), against the same picture not interlaced
    let f = |x: u32, y: u32| [(x * 23) as u8, (y * 27) as u8, (x * y) as u8];
    let inter = png_raw(11, 9, 8, 2, 1, &adam7_rgb(11, 9, f));
    let plain = png_rgb(11, 9, f);
    let a = decode_pic(&inter).unwrap();
    assert_eq!(a, decode_pic(&plain).unwrap());
    assert_eq!(a.px[9 * 11 - 1], [230, 216, 80, 255]);
    let p = probe(&inter, &Limits::PICTURE).unwrap();
    assert_eq!((p.format, p.w, p.h), (SourceFormat::Png, 11, 9));
}

#[test]
fn jpeg_baseline_progressive_grey_and_cmyk() {
    let red = [200, 40, 30, 255];
    let blue = [30, 60, 210, 255];
    for name in ["baseline.jpg", "progressive.jpg", "cmyk.jpg"] {
        let img = decode_pic(&data(name)).unwrap();
        assert_eq!((img.w, img.h), (16, 8), "{name}");
        for y in 0..8 {
            assert!(
                near(img.px[y * 16 + 3], red, 6),
                "{name}: {:?}",
                img.px[y * 16 + 3]
            );
            assert!(
                near(img.px[y * 16 + 12], blue, 6),
                "{name}: {:?}",
                img.px[y * 16 + 12]
            );
        }
        let p = probe(&data(name), &Limits::PICTURE).unwrap();
        assert_eq!((p.format, p.w, p.h), (SourceFormat::Jpeg, 16, 8), "{name}");
    }
    let grey = decode_pic(&data("grey.jpg")).unwrap();
    assert!(near(grey.px[3], [87, 87, 87, 255], 3), "{:?}", grey.px[3]);
    assert!(near(grey.px[12], [68, 68, 68, 255], 3), "{:?}", grey.px[12]);
    // the same under the icon limits (Quick Actions images)
    assert_eq!(decode(&data("baseline.jpg"), &Limits::ICON).unwrap().w, 16);
}

#[test]
fn every_exif_orientation_decodes_to_the_same_displayed_pixels() {
    // tests/data/gen.py: the displayed picture, rows top to bottom
    let shown = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
        [255, 0, 255, 255],
        [0, 0, 0, 255],
    ];
    for o in 1..=8 {
        let src = data(&format!("orient_{o}.jpg"));
        let p = probe(&src, &Limits::PICTURE).unwrap();
        assert_eq!((p.w, p.h), (2, 3), "orientation {o}: the displayed size");
        let img = decode_pic(&src).unwrap();
        assert_eq!((img.w, img.h), (2, 3), "orientation {o}");
        for (i, (got, want)) in img.px.iter().zip(&shown).enumerate() {
            assert!(
                near(*got, *want, 24),
                "orientation {o}, pixel {i}: {got:?} not {want:?}"
            );
        }
    }
}

#[test]
fn the_limits_refuse_before_decoding() {
    // a PNG whose header claims a size (its data does not matter: the header check comes first)
    let claims = |w: u32, h: u32| png_raw(w, h, 8, 2, 0, &[0]);
    let too_large = |r: Result<Rgba8, ImageError>| matches!(r, Err(ImageError::TooLarge(_)));
    // PICTURE: 12,001 px, more than 48,000,000 px
    assert!(too_large(decode_pic(&claims(12_001, 1))));
    assert!(too_large(decode_pic(&claims(1, 12_001))));
    assert!(too_large(decode_pic(&claims(12_000, 4_001))));
    assert!(matches!(
        probe(&claims(12_000, 4_001), &Limits::PICTURE),
        Err(ImageError::TooLarge(_))
    ));
    // at the limits the header passes (probe only: decoding would need 192 MB)
    let p = probe(&claims(8_000, 6_000), &Limits::PICTURE).unwrap();
    assert_eq!((p.w, p.h), (8_000, 6_000));
    assert_eq!(
        probe(&claims(12_000, 1), &Limits::PICTURE).unwrap().w,
        12_000
    );
    // ICON: more than 40,000,000 px (which PICTURE allows)
    assert!(too_large(decode(&claims(8_000, 5_001), &Limits::ICON)));
    assert!(probe(&claims(8_000, 5_001), &Limits::PICTURE).is_ok());
    // a JPEG whose frame header claims 12,001 x 8 or 8,000 x 5,001
    let mut jpeg = data("baseline.jpg");
    let sof = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    jpeg[sof + 5..sof + 9].copy_from_slice(&[0, 8, 0x2E, 0xE1]); // height 8, width 12001
    assert!(too_large(decode_pic(&jpeg)));
    jpeg[sof + 5..sof + 9].copy_from_slice(&[0x13, 0x89, 0x1F, 0x40]); // 5001 x 8000
    assert!(too_large(decode(&jpeg, &Limits::ICON)));
    // file size: 64 MiB + 1 (PICTURE), 20 MiB + 1 (ICON), whatever follows the magic
    let mut big = claims(16, 16);
    big.resize((64 << 20) + 1, 0);
    assert!(too_large(decode_pic(&big)));
    assert!(matches!(
        probe(&big, &Limits::PICTURE),
        Err(ImageError::TooLarge(_))
    ));
    big.truncate((20 << 20) + 1);
    assert!(too_large(decode(&big, &Limits::ICON)));
    assert!(matches!(svg_mask(&big, 36), Err(ImageError::TooLarge(_))));
    // a custom limit above 12,000 still never yields a side an Rgba8 cannot hold
    let wide = Limits {
        max_side: 20_000,
        ..Limits::PICTURE
    };
    assert!(matches!(
        probe(&claims(12_001, 1), &wide),
        Err(ImageError::TooLarge(_))
    ));
}

#[test]
fn formats_are_detected_by_content() {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'><rect width='10' height='10'/></svg>";
    assert_eq!(
        decode_pic(svg),
        Err(ImageError::Unsupported),
        "no SVG for pictures"
    );
    assert_eq!(probe(svg, &Limits::PICTURE), Err(ImageError::Unsupported));
    for other in [
        &b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;"[..],
        b"II*\0\x08\0\0\0", // TIFF
        b"RIFF\0\0\0\0WEBPVP8 ",
        b"",
        b"\x89PNG",
        b"\xFF\xD8",
        b"plain text",
    ] {
        assert_eq!(decode_pic(other), Err(ImageError::Unsupported), "{other:?}");
        assert_eq!(decode(other, &Limits::ICON), Err(ImageError::Unsupported), "{other:?}");
        assert_eq!(probe(other, &Limits::ICON), Err(ImageError::Unsupported), "{other:?}");
    }
    // the name does not matter, the content does: a PNG is a PNG
    assert_eq!(
        probe(&png_rgb(3, 2, |_, _| [1, 2, 3]), &Limits::ICON)
            .unwrap()
            .format,
        SourceFormat::Png
    );
}

#[test]
fn truncated_and_malformed_files_are_corrupt_never_a_panic() {
    let png = png_rgba(32, 32, |x, y| [x as u8, y as u8, 9, 255]);
    let jpeg = data("progressive.jpg");
    for (name, file) in [
        ("png", &png),
        ("jpeg", &jpeg),
        ("jpeg baseline", &data("baseline.jpg")),
    ] {
        // cut in the middle of the pixel data
        let cut = &file[..file.len() * 2 / 3];
        assert!(
            matches!(decode_pic(cut), Err(ImageError::Corrupt(_))),
            "{name}: {:?}",
            decode_pic(cut)
        );
        // every prefix: an error (or, for a prefix that still holds a whole picture, a picture), no panic
        for n in 0..file.len() {
            let _ = decode_pic(&file[..n]);
            let _ = probe(&file[..n], &Limits::ICON);
        }
        // every single byte flipped: no panic
        for i in 0..file.len() {
            let mut bad = file.clone();
            bad[i] ^= 0xA5;
            let _ = decode_pic(&bad);
        }
    }
    // a PNG with a bad CRC
    let mut crc = png.clone();
    let n = crc.len();
    crc[n - 20] ^= 1;
    assert!(decode_pic(&crc).is_err());
    // a PNG header with a zero side, a bad depth for the colour type
    assert!(matches!(
        decode_pic(&png_raw(0, 4, 8, 2, 0, &[0])),
        Err(ImageError::Corrupt(_))
    ));
    assert!(matches!(
        decode_pic(&png_raw(4, 4, 3, 2, 0, &[0])),
        Err(ImageError::Corrupt(_))
    ));
    // too few scanlines for the size the header states
    assert!(matches!(
        decode_pic(&png_raw(4, 4, 8, 2, 0, &[0; 13])),
        Err(ImageError::Corrupt(_))
    ));
    // a JPEG that is only its start
    assert!(decode_pic(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16]).is_err());
}

#[test]
fn has_transparency_follows_the_alpha_channel() {
    let opaque = decode_pic(&png_rgb(4, 4, |_, _| [1, 2, 3])).unwrap();
    assert!(!has_transparency(&opaque));
    let one = decode_pic(&png_rgba(4, 4, |x, y| {
        [0, 0, 0, if (x, y) == (3, 3) { 254 } else { 255 }]
    }))
    .unwrap();
    assert!(has_transparency(&one));
    assert!(!has_transparency(
        &decode_pic(&data("baseline.jpg")).unwrap()
    ));
}
