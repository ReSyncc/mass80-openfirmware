//! SVG for Quick Actions (README "Sources" SVG, "Steps" SVG mask; "Acceptance tests", Service, "For
//! Quick Actions"): the icon library, the size rules, no external resources, embedded images, no fonts,
//! and documents built to cost far more than an icon.

mod common;

use common::*;
use m80_image::*;

const LUCIDE: &str = "design/assets/icons/lucide";

fn lucide(name: &str) -> Vec<u8> {
    std::fs::read(repo().join(LUCIDE).join(format!("{name}.svg"))).unwrap()
}

/// The library shipped with the service (`host/assets/icons/library.json`): every icon's SVG.
fn library() -> Vec<(String, String)> {
    let v = fixture("host/assets/icons/library.json");
    v["icons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["id"].as_str().unwrap().to_owned(),
                i["svg"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn coverage(m: &Alpha8) -> u64 {
    m.px.iter().map(|&a| u64::from(a)).sum()
}

#[test]
fn lucide_masks_at_8_36_and_152_are_square_and_repeatable() {
    let dir = repo().join(LUCIDE);
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".svg").map(str::to_owned))
        .collect();
    names.sort();
    assert!(names.len() >= 10, "{}", dir.display());
    for name in &names[..10] {
        let svg = lucide(name);
        for n in [8, 36, 152] {
            let m = svg_mask(&svg, n).unwrap_or_else(|e| panic!("{name} at {n}: {e}"));
            assert_eq!((m.w, m.h, m.px.len()), (n, n, (n * n) as usize), "{name}");
            assert!(coverage(&m) > 0, "{name} at {n}: something is drawn");
            assert_eq!(
                svg_mask(&svg, n).unwrap(),
                m,
                "{name} at {n}: deterministic"
            );
            // anti-aliased: partial coverage exists at the stroke edges
            if n >= 36 {
                assert!(m.px.iter().any(|&a| a > 0 && a < 255), "{name} at {n}");
            }
        }
    }
}

#[test]
fn the_whole_icon_library_renders_at_the_tile_size() {
    // 2,356 icons at 36 px (the 4-cells-a-side glyph), as fmt 2 files of 12 + 36 · 36 bytes
    let icons = library();
    assert!(icons.len() > 2_000);
    for (id, svg) in &icons {
        let m = svg_mask(svg.as_bytes(), 36).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(coverage(&m) > 0, "{id}: nothing drawn");
        let file = encode_alpha(&m).unwrap();
        assert_eq!((file.bytes.len(), file.bytes[8]), (1_308, 2), "{id}");
    }
}

#[test]
fn a_stroke_scales_with_the_size() {
    // a 2 px stroke on a 24 viewBox: a horizontal line at y 12 covers 2/24 of the height at any size
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M0 12h24"/></svg>"#;
    for n in [24u32, 36, 48, 152] {
        let m = svg_mask(svg, n).unwrap();
        let total = coverage(&m) as f64 / 255.0;
        let want = f64::from(n) * f64::from(n) * 2.0 / 24.0;
        // within the anti-aliasing's quantisation of the two partly covered rows
        assert!((total - want).abs() < want * 0.03, "{n}: {total} vs {want}");
        // the line sits on the middle rows only
        let row = |y: u32| {
            (0..n)
                .map(|x| u32::from(m.px[(y * n + x) as usize]))
                .sum::<u32>()
        };
        assert_eq!(row(0), 0);
        assert!(row(n / 2) > 0);
    }
    // at 24 px the edges fall on pixel boundaries: rows 11 and 12 fully covered, nothing else
    let m = svg_mask(svg, 24).unwrap();
    for y in 0..24 {
        let want = if y == 11 || y == 12 { 255 } else { 0 };
        assert!(
            m.px[y * 24..(y + 1) * 24].iter().all(|&a| a == want),
            "row {y}"
        );
    }
}

#[test]
fn the_viewport_is_scaled_to_fit_and_centred() {
    // a 20 x 10 viewport filled: in a 40 x 40 mask, rows 10..30 covered
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="20" height="10"/></svg>"#;
    let m = svg_mask(svg, 40).unwrap();
    for y in 0..40usize {
        let want = if (10..30).contains(&y) { 255 } else { 0 };
        assert!(
            m.px[y * 40..(y + 1) * 40].iter().all(|&a| a == want),
            "row {y}"
        );
    }
    // colour is ignored: a red, half-opaque fill is coverage 128
    let red = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="red" fill-opacity="0.5"/></svg>"#;
    assert!(svg_mask(red, 8).unwrap().px.iter().all(|&a| a == 128));
    assert!(matches!(svg_mask(svg, 0), Err(ImageError::Param(_))));
    assert!(matches!(svg_mask(svg, 481), Err(ImageError::Param(_))));
    assert_eq!(svg_mask(b"not an svg", 36), Err(ImageError::Unsupported));
    assert_eq!(
        svg_mask(&png_rgb(4, 4, |_, _| [0; 3]), 36),
        Err(ImageError::Unsupported)
    );
    assert!(matches!(
        svg_mask(b"<svg><g>", 36),
        Err(ImageError::Corrupt(_))
    ));
}

#[test]
fn decoded_under_icon_limits_with_the_longer_side_at_448() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect width="200" height="100" fill="#ff0000"/></svg>"##;
    let p = probe(svg, &Limits::ICON).unwrap();
    assert_eq!((p.format, p.w, p.h), (SourceFormat::Svg, 448, 224));
    let img = decode(svg, &Limits::ICON).unwrap();
    assert_eq!((img.w, img.h), (448, 224));
    assert!(img.px.iter().all(|&p| p == [255, 0, 0, 255]));
    // tall, and straight alpha back from the premultiplied canvas
    let tall = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="30"><rect width="10" height="30" fill="#204080" opacity="0.5"/></svg>"##;
    let img = decode(tall, &Limits::ICON).unwrap();
    assert_eq!((img.w, img.h), (149, 448));
    assert!(
        near(img.px[1000], [0x20, 0x40, 0x80, 128], 2),
        "{:?}",
        img.px[1000]
    );
    assert_eq!(decode(svg, &Limits::PICTURE), Err(ImageError::Unsupported));
}

#[test]
fn no_external_resources_are_read() {
    // a real, readable red PNG on disk, referenced every way an SVG can name a file or a URL
    let dir = tempfile::tempdir().unwrap();
    let red = dir.path().join("red.png");
    std::fs::write(&red, png_rgb(4, 4, |_, _| [255, 0, 0])).unwrap();
    let path = red.display().to_string();
    for href in [
        path.clone(),
        format!("file://{path}"),
        "file:///etc/hosts".to_owned(),
        "https://example.com/red.png".to_owned(),
        "red.png".to_owned(),
    ] {
        for attr in ["href", "xlink:href"] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 4 4"><image {attr}="{href}" width="4" height="4"/></svg>"#
            );
            let img = decode(svg.as_bytes(), &Limits::ICON).unwrap();
            assert!(
                img.px.iter().all(|p| p[3] == 0),
                "{attr}={href}: nothing drawn"
            );
            let m = svg_mask(svg.as_bytes(), 16).unwrap();
            assert!(m.px.iter().all(|&a| a == 0), "{attr}={href}");
        }
    }
    // CSS and <use> pointing outside the document draw nothing either
    let css = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><style>@import url("file://{path}");</style><use href="file://{path}#x"/></svg>"#
    );
    assert!(svg_mask(css.as_bytes(), 16)
        .unwrap()
        .px
        .iter()
        .all(|&a| a == 0));
}

#[test]
fn embedded_png_and_jpeg_images_are_drawn_and_others_are_not() {
    let png = png_rgb(4, 4, |_, _| [255, 0, 0]);
    let jpeg = data("baseline.jpg");
    let with = |mime: &str, bytes: &[u8]| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><image href="data:{mime};base64,{}" width="4" height="4" preserveAspectRatio="none"/></svg>"#,
            base64(bytes)
        )
    };
    let img = decode(with("image/png", &png).as_bytes(), &Limits::ICON).unwrap();
    assert!(
        near(img.px[img.px.len() / 2], [255, 0, 0, 255], 1),
        "{:?}",
        img.px[img.px.len() / 2]
    );
    let img = decode(with("image/jpeg", &jpeg).as_bytes(), &Limits::ICON).unwrap();
    assert!(near(img.px[10], [200, 40, 30, 255], 8), "{:?}", img.px[10]);
    // detected by content, not by the stated type
    let img = decode(with("text/plain", &png).as_bytes(), &Limits::ICON).unwrap();
    assert!(img.px[0][3] > 0);
    // a GIF, an SVG inside the SVG, an embedded picture above the icon limits: not drawn
    let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\x00\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    let inner = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="1"/></svg>"#;
    let huge = png_raw(12_001, 1, 8, 2, 0, &[0]);
    for (mime, bytes) in [
        ("image/gif", &gif[..]),
        ("image/svg+xml", &inner[..]),
        ("image/png", &huge[..]),
    ] {
        let m = svg_mask(with(mime, bytes).as_bytes(), 16).unwrap();
        assert!(m.px.iter().all(|&a| a == 0), "{mime}");
    }
}

#[test]
fn text_draws_nothing_without_fonts() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 40"><text x="0" y="30" font-size="30" font-family="Helvetica, Arial, sans-serif">Hello</text><rect width="1" height="1"/></svg>"#;
    let m = svg_mask(svg, 100).unwrap();
    assert_eq!(coverage(&m), 255, "only the 1 x 1 rectangle");
}

#[test]
fn documents_that_cost_far_more_than_an_icon_are_refused() {
    let too_large =
        |svg: &str| matches!(svg_mask(svg.as_bytes(), 152), Err(ImageError::TooLarge(_)));
    // more than 50,000 shapes
    let many: String = (0..60_000)
        .map(|_| "<rect width='1' height='1'/>")
        .collect();
    assert!(too_large(&format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'>{many}</svg>"
    )));
    // 5,000 shapes each covering the whole canvas: about 5,000 canvases of work
    let big: String = (0..5_000)
        .map(|_| "<rect width='10' height='10'/>")
        .collect();
    assert!(too_large(&format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'>{big}</svg>"
    )));
    // a <use> fan-out: 10 x 10 x 10 x 10 references of a full-canvas shape
    let fan = "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' viewBox='0 0 10 10'><defs>\
        <rect id='a' width='10' height='10'/>\
        <g id='b'><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/><use href='#a'/></g>\
        <g id='c'><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/><use href='#b'/></g>\
        <g id='d'><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/><use href='#c'/></g>\
        </defs><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/><use href='#d'/></svg>";
    assert!(svg_mask(fan.as_bytes(), 152).is_err());
    // a pattern tile of millions of pixels
    let tile = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'><defs><pattern id='p' width='100000' height='100000' patternUnits='userSpaceOnUse'><rect width='1' height='1'/></pattern></defs><rect width='10' height='10' fill='url(#p)'/></svg>";
    assert!(too_large(tile));
    // filter primitives whose cost per pixel is unbounded in the format
    let filter = |prim: &str| {
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'><filter id='f'>{prim}</filter><rect width='10' height='10' filter='url(#f)'/></svg>")
    };
    assert!(too_large(&filter(
        "<feTurbulence baseFrequency='0.1' numOctaves='100000'/>"
    )));
    assert!(too_large(&filter(
        "<feMorphology operator='dilate' radius='5'/>"
    )));
    let kernel = ["1"; 121].join(" ");
    assert!(too_large(&filter(&format!(
        "<feConvolveMatrix order='11' kernelMatrix='{kernel}'/>"
    ))));
    let small = ["1"; 9].join(" ");
    assert!(svg_mask(
        filter(&format!(
            "<feConvolveMatrix order='3' kernelMatrix='{small}'/>"
        ))
        .as_bytes(),
        152
    )
    .is_ok());
    // modest ones render
    assert!(svg_mask(filter("<feGaussianBlur stdDeviation='1'/>").as_bytes(), 152).is_ok());
    assert!(svg_mask(
        filter("<feTurbulence baseFrequency='0.1' numOctaves='4'/>").as_bytes(),
        152
    )
    .is_ok());
    assert!(svg_mask(
        filter("<feMorphology operator='dilate' radius='0.2'/>").as_bytes(),
        152
    )
    .is_ok());
    // XML entity expansion ("billion laughs") is refused by the parser
    let mut lol = String::from("<?xml version='1.0'?><!DOCTYPE svg [<!ENTITY l0 'lol'>");
    for i in 1..10 {
        let p = format!("&l{};", i - 1).repeat(10);
        lol.push_str(&format!("<!ENTITY l{i} '{p}'>"));
    }
    lol.push_str("]><svg xmlns='http://www.w3.org/2000/svg'><text>&l9;</text></svg>");
    assert!(svg_mask(lol.as_bytes(), 36).is_err());
    // deep nesting
    let deep = format!(
        "<svg xmlns='http://www.w3.org/2000/svg'>{}{}</svg>",
        "<g>".repeat(5_000),
        "</g>".repeat(5_000)
    );
    assert!(svg_mask(deep.as_bytes(), 36).is_err());
}

#[test]
fn compressed_svg_is_not_an_svg() {
    // svgz (gzip) is not UTF-8 text starting with <svg: Unsupported, never inflated
    let gz = [0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0x03];
    assert_eq!(svg_mask(&gz, 36), Err(ImageError::Unsupported));
    assert_eq!(decode(&gz, &Limits::ICON), Err(ImageError::Unsupported));
}
