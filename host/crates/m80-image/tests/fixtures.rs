//! The contracts' fixtures: quantising, legibility and the image file format
//! (`docs/contracts/imaging/fixtures/pipeline_dither.json`, `pipeline_legible.json`,
//! `docs/contracts/theme/fixtures/image_fmt*.json`).

use std::path::{Path, PathBuf};

use m80_image::*;
use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn fixture(rel: &str) -> Value {
    let p = repo().join(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn rgb(v: &Value) -> Vec<[u8; 3]> {
    v.as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row.as_array().unwrap().iter())
        .map(|c| {
            let b = unhex(c.as_str().unwrap().trim_start_matches('#'));
            [b[0], b[1], b[2]]
        })
        .collect()
}

fn ints<T: TryFrom<u64>>(v: &Value) -> Vec<T>
where
    T::Error: std::fmt::Debug,
{
    v.as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row.as_array().unwrap().iter())
        .map(|n| T::try_from(n.as_u64().unwrap()).unwrap())
        .collect()
}

fn size(v: &Value) -> (u32, u32) {
    (
        v["w"].as_u64().unwrap() as u32,
        v["h"].as_u64().unwrap() as u32,
    )
}

#[test]
fn quantize_both_ways_and_the_dithered_file() {
    let f = fixture("docs/contracts/imaging/fixtures/pipeline_dither.json");
    let (w, h) = size(&f);
    let img = Rgb8 {
        w,
        h,
        px: rgb(&f["rgb888"]),
    };
    let dither = quantize(&img, Quantize::Dither);
    assert_eq!(dither, ints::<u16>(&f["dither"]));
    assert_eq!(
        quantize(&img, Quantize::Nearest),
        ints::<u16>(&f["nearest"])
    );
    let file = encode(w, h, Fmt::Rgb565, &dither, &[]).unwrap();
    assert_eq!(file.bytes, unhex(f["m80i_dither_hex"].as_str().unwrap()));
}

#[test]
fn nearest_of_an_expanded_word_is_the_word() {
    for word in 0..=u16::MAX {
        let img = Rgb8 {
            w: 1,
            h: 1,
            px: vec![expand565(word)],
        };
        assert_eq!(quantize(&img, Quantize::Nearest), [word], "{word:#06x}");
    }
}

/// The theme contract's image files: the planes of each give its `hex`, which parses back and expands.
#[test]
fn image_files_encode_parse_and_expand() {
    for (name, fmt) in [
        ("image_fmt0", Fmt::Rgb565),
        ("image_fmt1", Fmt::Rgb565A8),
        ("image_fmt2", Fmt::A8),
    ] {
        let f = fixture(&format!("docs/contracts/theme/fixtures/{name}.json"));
        let (w, h) = size(&f);
        let hex = unhex(f["hex"].as_str().unwrap());
        let words = if f["rgb888"].is_null() {
            vec![]
        } else {
            quantize(
                &Rgb8 {
                    w,
                    h,
                    px: rgb(&f["rgb888"]),
                },
                Quantize::Nearest,
            )
        };
        let alpha: Vec<u8> = if f["alpha"].is_null() {
            vec![]
        } else {
            ints::<u8>(&f["alpha"])
        };
        let file = encode(w, h, fmt, &words, &alpha).unwrap();
        assert_eq!(file.bytes, hex, "{name}");
        assert_eq!((file.w, file.h, file.fmt), (w as u16, h as u16, fmt));
        assert_eq!(file.hex().len(), 64);
        assert_eq!(
            file.path(WALLPAPER_DIR),
            format!("/cache/wallpapers/{}", file.hex())
        );
        assert_eq!(parse(&hex).unwrap(), (w as u16, h as u16, fmt), "{name}");

        let back = to_rgba(&hex).unwrap();
        assert_eq!((back.w, back.h), (w, h));
        for (i, p) in back.px.iter().enumerate() {
            let want = match fmt {
                Fmt::Rgb565 | Fmt::Rgb565A8 => {
                    let [r, g, b] = expand565(words[i]);
                    let a = if fmt == Fmt::Rgb565 { 255 } else { alpha[i] };
                    [r, g, b, a]
                }
                Fmt::A8 => [0, 0, 0, alpha[i]],
            };
            assert_eq!(*p, want, "{name} pixel {i}");
        }

        // the device's header rules: wrong magic, a byte short or long, w 0 or 481, fmt 3
        let mut bad = vec![];
        let mut b = hex.clone();
        b[0] = b'X';
        bad.push(b);
        bad.push(hex[..hex.len() - 1].to_vec());
        bad.push([&hex[..], &[0]].concat());
        for side in [0u16, 481] {
            let mut b = hex.clone();
            b[4..6].copy_from_slice(&side.to_le_bytes());
            bad.push(b);
        }
        let mut b = hex.clone();
        b[8] = 3;
        bad.push(b);
        for b in bad {
            assert!(parse(&b).is_err(), "{name}");
        }
    }
}

#[test]
fn encode_rgba_zeroes_colour_where_alpha_is_0_and_never_dithers_fmt_2() {
    let f = fixture("docs/contracts/theme/fixtures/image_fmt1.json");
    let (w, h) = size(&f);
    let alpha = ints::<u8>(&f["alpha"]);
    let px = rgb(&f["rgb888"])
        .iter()
        .zip(&alpha)
        .map(|(c, a)| [c[0], c[1], c[2], *a])
        .collect();
    let img = Rgba8::new(w, h, px).unwrap();
    let mut want = unhex(f["hex"].as_str().unwrap());
    assert_eq!(alpha[0], 0);
    want[HEADER_LEN..HEADER_LEN + 2].copy_from_slice(&[0, 0]);
    assert_eq!(
        encode_rgba(&img, Fmt::Rgb565A8, Quantize::Nearest)
            .unwrap()
            .bytes,
        want
    );
    assert!(matches!(
        encode_rgba(&img, Fmt::A8, Quantize::Dither),
        Err(ImageError::Param(_))
    ));
    assert!(has_transparency(&img));
    let mask = Alpha8 { w, h, px: alpha };
    let a8 = fixture("docs/contracts/theme/fixtures/image_fmt2.json");
    assert_eq!(
        encode_alpha(&mask).unwrap().bytes,
        unhex(a8["hex"].as_str().unwrap())
    );
}

#[test]
fn encode_refuses_bad_planes_and_sides() {
    let one = [0u16];
    assert!(matches!(
        encode(0, 1, Fmt::Rgb565, &[], &[]),
        Err(ImageError::Param(_))
    ));
    assert!(matches!(
        encode(481, 1, Fmt::Rgb565, &[0; 481], &[]),
        Err(ImageError::Param(_))
    ));
    assert!(matches!(
        encode(1, 1, Fmt::Rgb565, &[0, 0], &[]),
        Err(ImageError::Param(_))
    ));
    assert!(matches!(
        encode(1, 1, Fmt::Rgb565, &one, &[9]),
        Err(ImageError::Param(_))
    ));
    assert!(matches!(
        encode(1, 1, Fmt::Rgb565A8, &one, &[]),
        Err(ImageError::Param(_))
    ));
    assert!(matches!(
        encode(1, 1, Fmt::A8, &[], &[]),
        Err(ImageError::Param(_))
    ));
    assert!(encode(1, 1, Fmt::A8, &[], &[7]).is_ok());
}

#[test]
fn sizes_and_regions() {
    assert_eq!(
        centre_square(4032, 3024),
        Crop {
            x: 504,
            y: 0,
            size: 3024
        }
    );
    assert_eq!(
        centre_square(100, 301),
        Crop {
            x: 0,
            y: 100,
            size: 100
        }
    );
    let px: u32 = home_text_region().iter().map(|r| r.w * r.h).sum();
    assert_eq!(px, 116_480);
    let opaque = Rgba8::new(300, 200, vec![[1, 2, 3, 255]; 60_000]).unwrap();
    assert!(!has_transparency(&opaque));
    assert_eq!(fit(&opaque, 448), opaque);
    let big = Rgba8::new(4000, 3000, vec![[0, 0, 0, 255]; 12_000_000]).unwrap();
    let f = fit(&big, 448);
    assert_eq!((f.w, f.h), (448, 336));
    let c = cover(
        &Rgba8::new(300, 100, vec![[9, 9, 9, 255]; 30_000]).unwrap(),
        48,
        48,
    );
    assert_eq!((c.w, c.h, c.px.len()), (48, 48, 48 * 48));
    assert_eq!(
        crop(
            &opaque,
            Crop {
                x: 100,
                y: 0,
                size: 201
            }
        ),
        Err(ImageError::Crop)
    );
    assert_eq!(
        crop(
            &opaque,
            Crop {
                x: 0,
                y: 0,
                size: 0
            }
        ),
        Err(ImageError::Crop)
    );
    assert_eq!(
        crop(
            &opaque,
            Crop {
                x: 100,
                y: 0,
                size: 200
            }
        )
        .unwrap()
        .w,
        200
    );
    assert!(Rgba8::new(0, 1, vec![]).is_err());
    assert!(Rgba8::new(2, 2, vec![[0; 4]; 3]).is_err());
    assert!(Rgba8::new(12_001, 1, vec![[0; 4]; 12_001]).is_err());
}

#[test]
fn flatten_and_darken_are_the_contracts_integer_rules() {
    let img = Rgba8::new(2, 1, vec![[255, 128, 1, 128], [10, 20, 30, 255]]).unwrap();
    let flat = flatten(&img);
    assert_eq!(flat.px, [[128, 64, 1], [10, 20, 30]]);
    assert_eq!(darken(&flat, 60).px, [[77, 38, 1], [6, 12, 18]]);
}

/// `pipeline_legible.json`: the chosen K, the dithered words, `y98` within 1e-9 and `contrast` within
/// 1e-6 (README "Darkening until legible").
#[test]
fn legible_picks_the_first_passing_darkening() {
    let f = fixture("docs/contracts/imaging/fixtures/pipeline_legible.json");
    let cases = f["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let (w, h) = size(c);
        let img = Rgb8 {
            w,
            h,
            px: rgb(&c["rgb888"]),
        };
        let region: Vec<Rect> = c["region"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let v: Vec<u32> = r
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_u64().unwrap() as u32)
                    .collect();
                Rect {
                    x: v[0],
                    y: v[1],
                    w: v[2],
                    h: v[3],
                }
            })
            .collect();
        let (words, leg) = legible(&img, &region);
        assert_eq!(u64::from(leg.k), c["k"].as_u64().unwrap(), "{name}");
        assert_eq!(words, ints::<u16>(&c["words"]), "{name}");
        assert!(
            (leg.y98 - c["y98"].as_f64().unwrap()).abs() < 1e-9,
            "{name}: {}",
            leg.y98
        );
        assert!(
            (leg.contrast - c["contrast"].as_f64().unwrap()).abs() < 1e-6,
            "{name}: {}",
            leg.contrast
        );
        // the words are the dithered darkening by that K, and y98 is theirs
        assert_eq!(words, quantize(&darken(&img, leg.k), Quantize::Dither));
        assert_eq!(y98(&words, w, &region), leg.y98);
    }
}
