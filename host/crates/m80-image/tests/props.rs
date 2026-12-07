//! Property tests ("Acceptance tests", Service): untrusted bytes never panic (random strings, and valid
//! PNG / JPEG / SVG files with bytes changed), and every wallpaper and artwork background of a random
//! picture passes the legibility rule and is deterministic.

mod common;

use common::*;
use m80_image::*;
use proptest::prelude::*;

/// Everything that reads untrusted bytes, under both limits; the results do not matter, a panic does.
fn read_everything(bytes: &[u8]) {
    for limits in [Limits::PICTURE, Limits::ICON] {
        let _ = probe(bytes, &limits);
        let _ = decode(bytes, &limits);
    }
    let _ = svg_mask(bytes, 24);
    let _ = parse(bytes);
    let _ = to_rgba(bytes);
    let _ = preview_png(bytes, 16);
    let _ = source_preview(bytes, 16);
}

fn seeds() -> Vec<Vec<u8>> {
    vec![
        png_rgba(9, 7, |x, y| [x as u8 * 20, y as u8 * 30, 99, 200]),
        png_raw(11, 9, 8, 2, 1, &adam7_rgb(11, 9, |x, y| [x as u8, y as u8, 3])),
        data("baseline.jpg"),
        data("progressive.jpg"),
        data("cmyk.jpg"),
        data("orient_6.jpg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/><rect x="3" y="3" width="18" height="18" rx="2"/></svg>"#.to_vec(),
        encode(4, 4, Fmt::Rgb565A8, &[7; 16], &[9; 16]).unwrap().bytes,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        read_everything(&bytes);
    }

    #[test]
    fn random_bytes_behind_a_valid_magic_never_panic(
        magic in 0usize..4,
        tail in proptest::collection::vec(any::<u8>(), 0..2048),
    ) {
        let mut bytes = match magic {
            0 => vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
            1 => vec![0xFF, 0xD8, 0xFF],
            2 => b"<svg ".to_vec(),
            _ => b"M80I".to_vec(),
        };
        bytes.extend(tail);
        read_everything(&bytes);
    }

    #[test]
    fn valid_files_with_bytes_changed_never_panic(
        which in 0usize..8,
        edits in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut bytes = seeds()[which].clone();
        for (at, v) in edits {
            let i = at.index(bytes.len());
            bytes[i] = v;
        }
        read_everything(&bytes);
        let n = cut.index(bytes.len() + 1);
        read_everything(&bytes[..n]);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(50))]

    /// 50 random 64 x 48 pictures, scaled up by the recipes: every result reaches 7:1 (or used K = 5),
    /// and the same input gives the same bytes.
    #[test]
    fn wallpapers_and_backgrounds_of_random_pictures_are_legible_and_deterministic(
        px in proptest::collection::vec(any::<[u8; 3]>(), 64 * 48),
        bias in 0u8..4,
    ) {
        // random pictures lean light, dark, or neither, so every K is reached
        let px: Vec<[u8; 3]> = px
            .into_iter()
            .map(|p| match bias {
                0 => p.map(|v| 192 | v),
                1 => p.map(|v| v / 4),
                _ => p,
            })
            .collect();
        let src = png_rgb(64, 48, |x, y| px[(y * 64 + x) as usize]);
        let (a, la) = wallpaper(&src, None).unwrap();
        prop_assert!(la.contrast >= 7.0 || la.k == 5, "{la:?}");
        prop_assert_eq!(a.bytes.len(), 460_812);
        prop_assert_eq!(&wallpaper(&src, None).unwrap().0, &a);
        let (b, lb) = artwork_background(&src).unwrap();
        prop_assert!(lb.contrast >= 7.0 || lb.k == 5, "{lb:?}");
        prop_assert_eq!(&artwork_background(&src).unwrap().0, &b);
    }
}
