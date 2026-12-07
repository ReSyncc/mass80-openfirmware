//! SVG (README "Sources" SVG, "Steps" SVG mask): icons only, rendered with `resvg`.
//!
//! **No external resources**: no resources directory, an `<image>` reference resolver that resolves
//! nothing (no file, no network), embedded `data:` PNG and JPEG images only (checked against the icon
//! limits and one pixel budget for the whole document before `resvg` decodes them), no fonts (the font
//! database is empty and nothing loads into it: `<text>` draws nothing).
//!
//! **Bounded work**: the parser keeps its own limits (nesting 256, a million nodes, XML entity
//! expansion); before rendering, [`check_budget`] walks the tree and refuses (`TooLarge`) a document
//! whose rendering would cost far more than any icon: more than [`MAX_NODES`] nodes, drawing more than
//! [`MAX_WORK`] canvases' worth of pixels, a pattern tile larger than four canvases, or a filter primitive
//! whose cost per pixel is unbounded in the format (turbulence octaves, morphology radii, convolution
//! kernels) above a small cap. Rendering runs under [`guarded`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use resvg::tiny_skia;
use resvg::usvg;

use crate::source::{check_bytes, guarded, probe_raster};
use crate::{Alpha8, ImageError, Limits, Rgba8};

/// At most this many nodes (groups, paths, images, including clip paths, masks, patterns and filter
/// images) in a rendered document.
pub(crate) const MAX_NODES: u64 = 50_000;
/// At most this many canvases' worth of pixels drawn (each path's and image's bounding box on the
/// canvas, each pattern tile, each filter primitive counted at four canvases).
pub(crate) const MAX_WORK: f64 = 1_024.0;
/// Element nesting the parser accepts (its default is 1,024).
const MAX_DEPTH: u32 = 256;
/// Filter primitives: turbulence octaves, morphology window (pixels per side), convolution kernel cells.
const MAX_OCTAVES: u32 = 10;
const MAX_MORPHOLOGY_SIDE: f32 = 33.0;
const MAX_KERNEL_CELLS: u32 = 100;
/// XML whitespace.
const WS: [char; 4] = [' ', '\t', '\r', '\n'];

/// README "Sources": UTF-8 text whose first element, after an optional BOM, whitespace, an XML
/// declaration (or other processing instructions), comments and a document type declaration, is `<svg`.
pub(crate) fn looks_like_svg(src: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(src) else {
        return false;
    };
    let mut s = text.strip_prefix('\u{feff}').unwrap_or(text);
    loop {
        s = s.trim_start_matches(WS);
        if let Some(rest) = s.strip_prefix("<?") {
            match rest.find("?>") {
                Some(i) => s = &rest[i + 2..],
                None => return false,
            }
        } else if let Some(rest) = s.strip_prefix("<!--") {
            match rest.find("-->") {
                Some(i) => s = &rest[i + 3..],
                None => return false,
            }
        } else if s.starts_with("<!DOCTYPE") {
            match doctype_end(s) {
                Some(i) => s = &s[i..],
                None => return false,
            }
        } else {
            break;
        }
    }
    s.strip_prefix("<svg")
        .and_then(|r| r.chars().next())
        .is_some_and(|c| WS.contains(&c) || c == '>' || c == '/')
}

/// The byte after a `<!DOCTYPE …>` declaration (its internal subset in `[ … ]` may hold `>`).
fn doctype_end(s: &str) -> Option<usize> {
    let mut depth = 0u32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => depth += 1,
            (None, ']') => depth = depth.saturating_sub(1),
            (None, '>') if depth == 0 => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// Parses an SVG (already detected as one) with the crate's rules; `budget` counts the pixels of embedded
/// images against the icon limits.
fn parse(src: &[u8], budget: &AtomicU64) -> Result<usvg::Tree, ImageError> {
    let text = std::str::from_utf8(src).map_err(|_| ImageError::Unsupported)?;
    let limits = Limits::ICON;
    let opt = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(move |_mime: &str, data: Arc<Vec<u8>>, _: &usvg::Options| {
                embedded(data, budget, &limits)
            }),
            // a file path or a URL: nothing is opened or fetched
            resolve_string: Box::new(|_href: &str, _: &usvg::Options| None),
        },
        // far deeper than any icon, shallow enough for the parser's and renderer's recursion on a
        // 2 MiB thread stack
        max_depth: MAX_DEPTH,
        // `Options::default()`'s font database is empty; nothing is loaded into it
        ..usvg::Options::default()
    };
    usvg::Tree::from_str(text, &opt).map_err(|e| ImageError::Corrupt(format!("svg: {e}")))
}

/// An embedded `data:` image: PNG or JPEG by content, within `limits`, and the document's embedded images
/// together at most `limits.max_pixels`; anything else is left out (not drawn).
fn embedded(data: Arc<Vec<u8>>, budget: &AtomicU64, limits: &Limits) -> Option<usvg::ImageKind> {
    let p = probe_raster(&data, limits).ok()?;
    let px = u64::from(p.w) * u64::from(p.h);
    let before = budget.fetch_add(px, Ordering::Relaxed);
    if before.saturating_add(px) > limits.max_pixels {
        return None;
    }
    Some(match p.format {
        crate::SourceFormat::Png => usvg::ImageKind::PNG(data),
        _ => usvg::ImageKind::JPEG(data),
    })
}

/// Refuses a document whose rendering at `ts` onto a `w` x `h` canvas would cost more than the module's
/// limits (module docs).
fn check_budget(
    tree: &usvg::Tree,
    ts: tiny_skia::Transform,
    w: u32,
    h: u32,
) -> Result<(), ImageError> {
    let mut b = Budget {
        ts,
        canvas: f64::from(w) * f64::from(h),
        cw: w as f32,
        ch: h as f32,
        nodes: 0,
        work: 0.0,
        refused: None,
    };
    b.group(tree.root());
    if let Some(why) = b.refused {
        return Err(ImageError::TooLarge(format!("svg: {why}")));
    }
    if b.nodes > MAX_NODES {
        return Err(ImageError::TooLarge(format!(
            "svg: {} nodes, more than {MAX_NODES}",
            b.nodes
        )));
    }
    if b.work > MAX_WORK * b.canvas {
        return Err(ImageError::TooLarge(format!(
            "svg: draws about {:.0} canvases of pixels, more than {MAX_WORK}",
            b.work / b.canvas
        )));
    }
    Ok(())
}

struct Budget {
    ts: tiny_skia::Transform,
    canvas: f64,
    cw: f32,
    ch: f32,
    nodes: u64,
    work: f64,
    refused: Option<String>,
}

impl Budget {
    /// The canvas pixels a box (absolute coordinates) covers.
    fn area(&self, r: Option<tiny_skia::Rect>) -> f64 {
        let Some(r) = r.and_then(|r| r.transform(self.ts)) else {
            return 0.0;
        };
        let w = (r.right().min(self.cw) - r.left().max(0.0)).max(0.0);
        let h = (r.bottom().min(self.ch) - r.top().max(0.0)).max(0.0);
        f64::from(w) * f64::from(h)
    }

    fn refuse(&mut self, why: String) {
        self.refused.get_or_insert(why);
    }

    fn group(&mut self, g: &usvg::Group) {
        if self.refused.is_some() || self.nodes > MAX_NODES {
            return;
        }
        for f in g.filters() {
            let (sx, sy) = self.ts.pre_concat(g.abs_transform()).get_scale();
            for p in f.primitives() {
                self.work += 4.0 * self.canvas;
                match p.kind() {
                    usvg::filter::Kind::Turbulence(t) if t.num_octaves() > MAX_OCTAVES => self
                        .refuse(format!(
                            "feTurbulence with {} octaves, more than {MAX_OCTAVES}",
                            t.num_octaves()
                        )),
                    usvg::filter::Kind::Morphology(m) => {
                        let side = |r: f32, s: f32| 2.0 * (r * s).abs().round() + 1.0;
                        let (a, b) = (side(m.radius_x().get(), sx), side(m.radius_y().get(), sy));
                        // a NaN radius is refused too
                        if a.is_nan()
                            || b.is_nan()
                            || a > MAX_MORPHOLOGY_SIDE
                            || b > MAX_MORPHOLOGY_SIDE
                        {
                            self.refuse(format!(
                                "feMorphology window {a} x {b} px, more than {MAX_MORPHOLOGY_SIDE}"
                            ));
                        }
                    }
                    usvg::filter::Kind::ConvolveMatrix(c) => {
                        let cells = c.matrix().columns().saturating_mul(c.matrix().rows());
                        if cells > MAX_KERNEL_CELLS {
                            self.refuse(format!(
                                "feConvolveMatrix of {cells} cells, more than {MAX_KERNEL_CELLS}"
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        for node in g.children() {
            self.nodes += 1;
            if self.nodes > MAX_NODES {
                return;
            }
            match node {
                usvg::Node::Group(g) => self.group(g),
                usvg::Node::Path(p) => {
                    self.work += self.area(p.abs_stroke_bounding_box().or(p.abs_bounding_box()));
                    for paint in [p.fill().map(|f| f.paint()), p.stroke().map(|s| s.paint())]
                        .into_iter()
                        .flatten()
                    {
                        if let usvg::Paint::Pattern(pat) = paint {
                            let (sx, sy) = self
                                .ts
                                .pre_concat(p.abs_transform())
                                .pre_concat(pat.transform())
                                .get_scale();
                            let tile = f64::from(pat.rect().width() * sx)
                                * f64::from(pat.rect().height() * sy);
                            if tile.is_nan() || tile > 4.0 * self.canvas {
                                self.refuse(format!("a pattern tile of {tile:.0} px"));
                            }
                            self.work += tile;
                        }
                    }
                }
                usvg::Node::Image(i) => self.work += self.area(Some(i.abs_bounding_box())),
                usvg::Node::Text(_) => {}
            }
            node.subroots(|sub| self.group(sub));
        }
    }
}

/// The size of the SVG rendered with its longer side at `longest` px (each side rounded half up, at
/// least 1), and the scale.
fn fitted(tree: &usvg::Tree, longest: u32) -> Result<(u32, u32, f32), ImageError> {
    let s = tree.size();
    let (w, h) = (f64::from(s.width()), f64::from(s.height()));
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return Err(ImageError::Corrupt(format!("svg: size {w} x {h}")));
    }
    let long = w.max(h);
    let side = |v: f64| ((v * f64::from(longest) / long + 0.5).floor() as u32).clamp(1, longest);
    Ok((side(w), side(h), (f64::from(longest) / long) as f32))
}

/// Renders `tree` at `ts` onto a transparent `w` x `h` canvas.
fn render(
    tree: &usvg::Tree,
    ts: tiny_skia::Transform,
    w: u32,
    h: u32,
) -> Result<tiny_skia::Pixmap, ImageError> {
    check_budget(tree, ts, w, h)?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| ImageError::Param(format!("canvas {w} x {h}")))?;
    resvg::render(tree, ts, &mut pixmap.as_mut());
    Ok(pixmap)
}

/// What an SVG is under the icon rules: its size rendered with the longer side at `longest`.
pub(crate) fn rendered_size(src: &[u8], longest: u32) -> Result<(u32, u32), ImageError> {
    check_bytes(src, &Limits::ICON)?;
    guarded("svg", || {
        let budget = AtomicU64::new(0);
        let tree = parse(src, &budget)?;
        fitted(&tree, longest).map(|(w, h, _)| (w, h))
    })
}

/// An SVG to straight RGBA8, rendered with its longer side at `longest` (README "Sources").
pub(crate) fn decode(src: &[u8], longest: u32) -> Result<Rgba8, ImageError> {
    check_bytes(src, &Limits::ICON)?;
    if !(1..=crate::IMAGE_SIDE_MAX).contains(&longest) {
        return Err(ImageError::Param(format!("SVG size {longest}")));
    }
    guarded("svg", || {
        let budget = AtomicU64::new(0);
        let tree = parse(src, &budget)?;
        let (w, h, s) = fitted(&tree, longest)?;
        let pixmap = render(&tree, tiny_skia::Transform::from_scale(s, s), w, h)?;
        let px = pixmap
            .pixels()
            .iter()
            .map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        Ok(Rgba8 { w, h, px })
    })
}

/// README "Steps" SVG mask: the SVG rendered to `n` x `n`, its viewport scaled uniformly to fit and
/// centred, anti-aliased; the alpha plane is the shape's coverage, colour ignored.
pub(crate) fn mask(svg: &[u8], n: u32) -> Result<Alpha8, ImageError> {
    if !(1..=crate::FILE_SIDE_MAX).contains(&n) {
        return Err(ImageError::Param(format!("mask size {n}: 1 to 480")));
    }
    check_bytes(svg, &Limits::ICON)?;
    if !looks_like_svg(svg) {
        return Err(ImageError::Unsupported);
    }
    guarded("svg", || {
        let budget = AtomicU64::new(0);
        let tree = parse(svg, &budget)?;
        let size = tree.size();
        let (w, h) = (size.width(), size.height());
        if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
            return Err(ImageError::Corrupt(format!("svg: size {w} x {h}")));
        }
        let nf = n as f32;
        let s = nf / w.max(h);
        let ts =
            tiny_skia::Transform::from_row(s, 0.0, 0.0, s, (nf - w * s) / 2.0, (nf - h * s) / 2.0);
        let pixmap = render(&tree, ts, n, n)?;
        Ok(Alpha8 {
            w: n,
            h: n,
            px: pixmap.pixels().iter().map(|p| p.alpha()).collect(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_follows_the_contract_and_skips_the_prolog() {
        let yes: [&[u8]; 8] = [
            b"<svg/>",
            b"<svg xmlns='http://www.w3.org/2000/svg'></svg>",
            b"\xEF\xBB\xBF  \n<svg>",
            b"<?xml version=\"1.0\"?>\n<!-- a comment -->\n<svg\n viewBox='0 0 1 1'/>",
            b"<!-- @license lucide-static - ISC -->\n<svg\n  class=\"x\"/>",
            b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\">\n<svg/>",
            b"<!DOCTYPE svg [ <!ENTITY a \"<b>\"> ]><svg/>",
            b"<?xml version='1.0'?><?xml-stylesheet href='x'?><svg>",
        ];
        for s in yes {
            assert!(looks_like_svg(s), "{}", String::from_utf8_lossy(s));
        }
        let no: [&[u8]; 9] = [
            b"",
            b"<svgx/>",
            b"<html><svg/></html>",
            b"text <svg/>",
            b"<!-- unterminated <svg/>",
            b"<?xml version='1.0' <svg/>",
            b"\xFF\xFE<\0s\0v\0g\0",
            b"<svg\xFF/>",
            b"<!DOCTYPE svg [ <svg/>",
        ];
        for s in no {
            assert!(!looks_like_svg(s), "{}", String::from_utf8_lossy(s));
        }
    }
}
