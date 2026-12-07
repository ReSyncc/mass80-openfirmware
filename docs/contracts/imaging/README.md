# Contract: imaging (image pipeline, wallpapers, the Home background)

> **Draft** by the Home-wave contract author (2026-11-14), for review. Nothing here is built.
> Every point marked **Decided by the author, to be confirmed** is listed again in "Decisions".

Behaviour: `design/SPEC.md` §6.7 (wallpaper and artwork backgrounds), `design/components/keyboard/image-background.md`,
`design/patterns/home-widgets.md` "Image backgrounds", `design/screens/desktop/appearance.md` (Wallpaper panel),
`design/assets/wallpapers/README.md` (the starter set). This directory is normative for interfaces. Feature id
**`imaging`**. Device channel: **none**: wallpapers reach the device as keys of the theme's profile section
`theme.cbor` with their image files as section assets (`docs/contracts/profiles/` "Sync", `SectionContent.assets`);
media artwork reaches it through the files channel (`docs/contracts/media/`). Service ↔ UI: `ipc.md`. Fixtures:
`fixtures/` (`fixtures/README.md`).

This contract owns three things:
1. **The image pipeline** on the computer: a pure Rust crate `host/crates/m80-image` (decode PNG, JPEG and, for
   icons, SVG; crop, cover, fit, scale, flatten, blur, darken until legible, dither or snap to RGB565, encode the theme
   contract's `M80I` files, SVG alpha masks, PNG for the app, SHA-256 names). It is a library seam: wallpapers (this
   contract), media artwork (`docs/contracts/media/`) and Quick Actions icons (`docs/contracts/deck/`, the Deck wave,
   built in parallel) all call it.
2. **Wallpapers on the computer**: the starter set, the pictures a person adds (with a square crop), their order,
   the rotation interval, thumbnails for the app, the scope (it is the theme's), the theme's `default-wallpaper`, and
   the theme section's `wp` / `wp_rotate_s` keys with their image files.
3. **The Home background on the device**: drawing the selected wallpaper or the media artwork full screen behind
   Home, from the SD card through PSRAM, one full repaint per change.

Depends on: theme (built: `theme.cbor` wallpaper keys, "Image files", `ThemeFeature`), profiles (built: section
assets, `ProfileSections::changed`, `profile_each_section`), theme-fw's wallpaper selection and rotation (merging in
wave 2; a small seam added by the maintainer, "Seams this contract uses"), home (`docs/contracts/home/`: decides
which background Home wants), power (built: display pause and wake), protect (built: pixel shift).

## Sizes and timing assumed

| item | size | note |
|---|---|---|
| wallpaper or artwork background file, 480 x 480 fmt 0 | **460,812 bytes** (12-byte header + 480 · 480 · 2) | the theme contract's "Image files" |
| media cover file, 84 x 84 fmt 0 | 14,124 bytes (12 + 84 · 84 · 2) | `docs/contracts/media/` |
| one background in PSRAM (pixels only) | 460,800 bytes | the header is not kept |
| upload of one 480 x 480 file over the files channel | at least 129 WRITE_CHUNK round trips | m80d negotiates 4,096-byte frames; the device's chunk is at most 3,584 bytes (whole 512-byte sectors, `files_chunk_size`); one transfer at a time on the device |
| upload time of one 480 x 480 file | **to measure on hardware** | no figure exists in the repo (the emulator's 1 MiB cross-stack push is not timed). Nothing in this contract depends on a rate: a profile sync with many wallpapers simply takes longer, and media shows its no-artwork form until the files are there |
| reading one 480 x 480 file from the SD card | **to measure on hardware** | the device reads it on its own task and shows it only when complete |

## Decisions

Decided by the author, to be confirmed (each is normative below; changing one changes the contract):

Confirmed (2026-11-14). The hardware measurements under "Sizes and timing assumed" stay open; no
decision below depends on one.

| # | decision | where |
|---|---|---|
| I1 | The pipeline is a pure Rust crate, `host/crates/m80-image`, with no OS image API: PNG through the `png` crate (0.18, already in the local cache through the Tauri app), JPEG through `zune-jpeg`, SVG (icons only) through `resvg` (with `usvg` and `tiny-skia`); `zune-jpeg` and `resvg` are pinned by the maintainer in `host/Cargo.lock` when the scaffold is committed (one online fetch). Identical input gives identical bytes. | "The image pipeline" |
| I2 | Darkening multiplies every 8-bit sRGB channel by K % with K = 60, 55, … 5, the first K whose dithered result lets `image.text` reach 7:1 against the 98th-percentile luminance of the Home text region; the design's 40 % (K = 60) is the minimum darkening. Dither is the design reference's 4 x 4 ordered dither. | "Darkening until legible", "Quantising" |
| I3 | Pictures (wallpapers, artwork) are PNG and JPEG only (HEIC and WebP are not decoded in v1); SVG is decoded only under the icon limits Quick Actions use. | "Sources" |
| I4 | **Wallpapers follow the theme's scope** (one scope pill on Appearance, `design/patterns/scope.md`): two wallpaper slots (global, this computer), the active scope is the theme's; an `imaging.*` call with `scope` switches it through the theme feature. | "Scope" |
| I5 | A slot is an ordered list of wallpapers (the rotation order; the first is the one shown without rotation) and a rotation interval. The six starter pictures are built in; a picture a person adds is stored once and deleted when no slot lists it. | "Wallpapers on the computer" |
| I6 | A theme's `default-wallpaper` (a starter id) is the slot's list while the slot has never been written. | "The theme's default wallpaper" |
| I7 | theme-host writes `wp` / `wp_rotate_s` into `theme.cbor` from an imaging seam; the maintainer wires it into the built theme feature with the scaffold (a theme contract amendment, "Requests to other contracts"). | "The theme section keys" |
| I8 | The device draws the widget panels itself; the computer never paints panels into an image. | "On the device" |
| I9 | The keyboard shows no image while no computer is linked (the design's "No computer" state), whatever the profile's wallpaper keys say. | "On the device" |
| I10 | Wallpapers are not part of a profile export in v1 (an archive would have to carry the image files; its limit is 4 MiB). | "Profile export" |
| I11 | The app receives images as PNG in base64 over IPC (the app's CSP allows only `data:` images), at most 480 px, so one result stays under the 1 MiB IPC line limit. | `ipc.md` |
| I12 | `/cache/wallpapers/` stays flat as theme-fw built it (64 per profile; 16 cached profiles of different computers could hold 1,024 files, 196 KB of directory entries — open point 7) and `/cache/media/` is flat (at most 64 files, media contract). Quick Actions icons fan out into `/cache/icons/<hh>/` (deck contract). | "Steps" (name) |

## The image pipeline (`host/crates/m80-image`)

A library crate with no I/O (no file, no network), no threads and no `unsafe` (`#![forbid(unsafe_code)]`): bytes in,
bytes out. Callers run it off the controller task (`tokio::task::spawn_blocking`): a 12-megapixel JPEG takes on the
order of a second. **Deterministic**: identical input and parameters give byte-identical output on every run of the
same crate version (Deck's icon hashes and the wallpapers' ids rely on it); the PNG, JPEG, scaling, dithering and
darkening paths are integer arithmetic and identical on every computer, SVG rasterisation (floating point in
`tiny-skia`) on every computer of the same CPU architecture.

### Sources

| rule | value |
|---|---|
| formats | PNG (every colour type and bit depth the `png` crate reads: grey, grey + alpha, RGB, RGBA, palette with `tRNS`; 16-bit reduced to 8 by `v >> 8`; interlaced), JPEG (baseline and progressive, grey, YCbCr, CMYK) and, only when the limits allow it, SVG. Detected by content (`89 50 4E 47 0D 0A 1A 0A`, `FF D8 FF`; SVG: UTF-8 text, after an optional BOM, whitespace, an XML declaration and comments, whose first element is `<svg`), never by the file name. Anything else → `Unsupported` |
| limits (`Limits`) | `Limits::PICTURE` (wallpapers, media artwork): file at most 64 MiB, sides 1–12,000 px, at most 48,000,000 px, no SVG. `Limits::ICON` (Quick Actions, deck contract): file at most 20 MiB, sides 1–12,000 px, at most 40,000,000 px, SVG rendered with its longer side at 448 px. Above a limit → `TooLarge` |
| SVG | rendered with `resvg`: the viewBox scaled uniformly, anti-aliased; **no external resources**: no `resources_dir`, an image-href resolver that resolves nothing (no file, no network, no `<image>` by reference; embedded `data:` PNG/JPEG images are drawn), no fonts loaded (`<text>` draws nothing) |
| orientation | a JPEG's EXIF Orientation (tag 0x0112, values 1–8) is applied while decoding, so every size and crop refers to the picture **as displayed**; other values and missing EXIF = 1. PNG `eXIf` is ignored |
| colour | every source is taken as sRGB; ICC profiles and gamma chunks are ignored. Decoded pixels are RGBA8 with **straight** alpha |
| transparency | kept through cropping and scaling (scaled in premultiplied alpha, returned straight); pictures are flattened over black `#000000` before darkening: `c = (c · a + 127) div 255` |
| errors | a truncated or malformed file → `Corrupt` with the decoder's message; never a panic |

### Steps

| step | exact rule |
|---|---|
| crop | a square `{x, y, size}` in displayed source pixels: `size ≥ 1`, `x + size ≤ w`, `y + size ≤ h`, else `Crop`. Without a crop the recipes use the centred square: `s = min(w, h)`, `x = (w − s) div 2`, `y = (h − s) div 2` |
| scale | to exactly the target size. Down: area averaging (each output pixel is the coverage-weighted mean of the source pixels under it, in premultiplied alpha, rounded half up). Up: bilinear with pixel centres aligned. A flat image stays flat; an integer downscale is the rounded mean of each block |
| cover | scale (as above) so the image covers W x H with its aspect kept, then cut the centred W x H (the excess split evenly, the odd pixel at the right / bottom) |
| fit | scale down, never up, so the longer side is at most L (aspect kept, each side rounded half up, at least 1) |
| SVG mask | render the SVG to N x N (the viewBox scaled uniformly to fit, centred), anti-aliased; the alpha plane is the shape's coverage, colour ignored |
| blur (artwork background only) | a separable box blur of radius 16 (window 33 px) applied 3 times, rows then columns each time, edge pixels repeated: `out = (sum + 16) div 33` |
| darken | `v' = (v · K + 50) div 100` per 8-bit channel, K in percent |
| quantise | to RGB565 words, two ways (below): the caller chooses. Wallpapers and artwork are dithered; icons (deck contract) and other small art use the nearest snap, never dithered |
| encode | the theme contract's "Image files": `"M80I"`, `w` and `h` u16 LE, `fmt`, three zero bytes, then the pixel plane(s), little-endian words. fmt 0 = RGB565 (alpha ignored), 1 = RGB565 with straight colour, **colour 0 where alpha is 0**, then one alpha byte per pixel, 2 = alpha only |
| name | `sha256` of the whole file (header included); the device path is `<dir>/<64 lowercase hex>` with `<dir>` `/cache/wallpapers` or `/cache/media` (both flat); Quick Actions icons use `/cache/icons/<first two hex digits>/<64 hex>` and name their files themselves (deck contract) |

**Quantising.** *Nearest* is the theme contract's snap formula (`r5 = (62·r + 255) div 510`, `g6 = (126·g + 255)
div 510`, `b5` like `r5`). *Dither* is the design reference's 4 x 4 ordered dither (`design/tools/artwork.py`
`quantise565`): with the representable 8-bit levels `L5[q] = (q << 3) | (q >> 2)` and `L6[q] = (q << 2) | (q >> 4)`,
for a channel value `v` at pixel `(x, y)` let `i` be the largest level index with `L[i] ≤ v`, capped at `len − 2`,
`lo = L[i]`, `hi = L[i + 1]`, `d = 2 · B[y mod 4][x mod 4] + 1` with
`B = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]`; the channel takes index `i + 1` when
`32 · (v − lo) > d · (hi − lo)`, else `i`. Exact levels pass unchanged. The word is `(r5 << 11) | (g6 << 5) | b5`.
Conformance: `fixtures/pipeline_dither.json` (both ways, and the encoded file).

**Darkening until legible.** The rule of SPEC §6.7 ("darkened enough that white text passes §6.4 against it, checked
on the processed image"):
1. For K = 60, 55, 50, …, 5: darken the flattened image by K, dither it, expand every word back to 8 bits with the
   theme contract's bit replication (`L5`, `L6`), and compute each pixel's relative luminance `Y` with the theme
   contract's "Contrast" formula (threshold 0.03928, coefficients summed left to right, double precision).
2. Over the pixels of the check region, sorted ascending, `Y98` is the value at 1-based rank `(98 · n + 99) div 100`
   (nearest rank of the 98th percentile: the brightest 2 % are ignored, as the design's check of the starter set
   does).
3. The first K with `contrast(Y(#ffffff), Y98) ≥ 7.0` is used (`image.text` is `#ffffff`); K = 5 is used if nothing
   passed before it. The result records `k`, `y98` and `contrast`.

The **Home text region** is where on-image text sits outside the widget panels, in both Home layouts
(`design/screens/keyboard/home.md`): x 16–463 by y 16–119 (chip, compact clock, date line), y 140–275 (large clock)
and y 288–307 (large date), 116,480 pixels. The band at y 16–119 also holds the sound entry point's glyphs and open box (x 392–463; `docs/contracts/sound/`), so it is checked with the clock and the chip. Conformance on small images: `fixtures/pipeline_legible.json` (a light
picture needs K = 30; a dark one passes at K = 60 although one bright pixel exceeds the limit).

### Recipes

| recipe | for | steps | result |
|---|---|---|---|
| `wallpaper(src, crop)` | wallpapers | decode (`Limits::PICTURE`) → crop (or centred square) → scale to 480 x 480 → flatten over black → darken until legible (Home text region) → dither → fmt 0 | 460,812 bytes and its `Legibility` |
| `artwork_cover(src)` | media cover | decode (`PICTURE`) → cover 84 x 84 → flatten → dither → fmt 0 (not darkened; the device rounds its corners) | 14,124 bytes |
| `artwork_background(src)` | media background | decode (`PICTURE`) → cover 480 x 480 → flatten → blur → darken until legible → dither → fmt 0 | 460,812 bytes and its `Legibility` |
| `source_preview(src, longest)` | the app's crop dialog | decode (`PICTURE`) → fit to `longest` → PNG | the probe and the PNG |
| `preview_png(file, size)` | thumbnails and previews in the app | parse a device file → expand to 8 bits → scale to `size` x `size` (a non-square file: its longer side to `size`) → PNG | PNG bytes |

### What serves Quick Actions (deck contract "What Deck needs from `m80-image`")

The deck contract wraps the crate behind its own renderer and composes these functions; it hashes and names its files
itself (the `sha256` in `DeviceImage` is there for every caller and costs nothing to ignore).

| # | Deck's operation | function(s) |
|---|---|---|
| 1 | SVG → N x N alpha mask (N 8–152), viewBox scaled to fit, anti-aliased | `svg_mask(svg, n)` → `Alpha8` |
| 2 | decode PNG, JPEG (EXIF applied), SVG (longer side 448) to straight RGBA8; refuse over 20 MiB or 40 MP; no external resources; never panic | `decode(src, &Limits::ICON)` |
| 3 | cover-resize with a centre crop to W x H | `cover(img, w, h)` |
| 4 | fit: down only, longer side at most 448 | `fit(img, 448)` |
| 5 | encode M80I fmt 0, 1, 2 exactly as the theme contract (snap formula, no dithering, straight alpha, colour 0 where alpha is 0) | `encode_rgba(img, Fmt::Rgb565 \| Fmt::Rgb565A8, Quantize::Nearest)`, `encode_alpha(mask)` (fmt 2); `encode` for planes the caller already has |
| 6 | whether any pixel has alpha below 255 | `has_transparency(img)` |
| 7 | PNG from RGBA8, and from an alpha mask as white with that alpha | `png(img)`, `png_alpha(mask)` |
| 8 | byte-identical output for identical input on the same crate version | every function (above) |

Dithering is a parameter (`Quantize`), not always on: wallpapers and artwork pass `Dither`, icons `Nearest`; both uses
stay possible. The darkening and the contrast check are only in the wallpaper and artwork recipes.

### Public API

`host/crates/m80-image/src/lib.rs` (the crate may split its modules; this is its public surface, re-exported at the
root). Dependencies: `png`, `zune-jpeg`, `resvg` (`usvg`, `tiny-skia` through it), `sha2` and `thiserror` (workspace).

```rust
//! m80-image: the computer-side image pipeline (docs/contracts/imaging/README.md "The image pipeline").
#![forbid(unsafe_code)]

pub const WALLPAPER_SIZE: u32 = 480;
pub const COVER_SIZE: u32 = 84;
pub const HEADER_LEN: usize = 12;
pub const WALLPAPER_DIR: &str = "/cache/wallpapers";
pub const MEDIA_DIR: &str = "/cache/media";

/// What a decode accepts (README "Sources").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: u64,
    pub max_side: u32,
    pub max_pixels: u64,
    /// Some(L): SVG accepted, rendered with its longer side at L px; None: SVG is Unsupported.
    pub svg_longest: Option<u32>,
}
impl Limits {
    /// Wallpapers and media artwork: 64 MiB, 12,000 px, 48,000,000 px, no SVG.
    pub const PICTURE: Limits =
        Limits { max_bytes: 64 << 20, max_side: 12_000, max_pixels: 48_000_000, svg_longest: None };
    /// Quick Actions images (deck contract): 20 MiB, 12,000 px, 40,000,000 px, SVG at 448.
    pub const ICON: Limits =
        Limits { max_bytes: 20 << 20, max_side: 12_000, max_pixels: 40_000_000, svg_longest: Some(448) };
}

/// 8-bit RGBA, straight alpha, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba8 { pub w: u32, pub h: u32, pub px: Vec<[u8; 4]> }
impl Rgba8 {
    /// Err(Param) unless px.len() == w * h and both sides are 1..=12,000.
    pub fn new(w: u32, h: u32, px: Vec<[u8; 4]>) -> Result<Rgba8, ImageError>;
}
/// 8-bit RGB, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb8 { pub w: u32, pub h: u32, pub px: Vec<[u8; 3]> }
/// An alpha mask (coverage), rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alpha8 { pub w: u32, pub h: u32, pub px: Vec<u8> }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFormat { Png, Jpeg, Svg }
/// What a source file is, as displayed (EXIF orientation applied; an SVG at its rendered size).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe { pub format: SourceFormat, pub w: u32, pub h: u32 }
/// A square in displayed source pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop { pub x: u32, pub y: u32, pub size: u32 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect { pub x: u32, pub y: u32, pub w: u32, pub h: u32 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt { Rgb565 = 0, Rgb565A8 = 1, A8 = 2 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantize { Dither, Nearest }

/// The darkening step's outcome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Legibility { pub k: u8, pub y98: f64, pub contrast: f64 }

/// A finished device image file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceImage {
    pub w: u16,
    pub h: u16,
    pub fmt: Fmt,
    /// The whole file: header and pixels.
    pub bytes: Vec<u8>,
    /// SHA-256 of `bytes`.
    pub sha256: [u8; 32],
}
impl DeviceImage {
    /// 64 lowercase hex digits of `sha256`.
    pub fn hex(&self) -> String;
    /// "<dir>/<hex>", e.g. path(WALLPAPER_DIR).
    pub fn path(&self, dir: &str) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageError {
    #[error("not a supported image file")]
    Unsupported,
    #[error("corrupt image: {0}")]
    Corrupt(String),
    #[error("image too large: {0}")]
    TooLarge(String),
    #[error("the crop square leaves the picture")]
    Crop,
    #[error("bad parameter: {0}")]
    Param(String),
}

// sources
pub fn probe(src: &[u8], limits: &Limits) -> Result<Probe, ImageError>;
pub fn decode(src: &[u8], limits: &Limits) -> Result<Rgba8, ImageError>;
/// SVG to an n x n coverage mask (n 1..=480; Deck uses 8..=152). Same SVG rules as decode; ICON byte limit.
pub fn svg_mask(svg: &[u8], n: u32) -> Result<Alpha8, ImageError>;

// steps
pub fn centre_square(w: u32, h: u32) -> Crop;
pub fn crop(img: &Rgba8, c: Crop) -> Result<Rgba8, ImageError>;
pub fn resize(img: &Rgba8, w: u32, h: u32) -> Rgba8;
pub fn cover(img: &Rgba8, w: u32, h: u32) -> Rgba8;
pub fn fit(img: &Rgba8, longest: u32) -> Rgba8;
pub fn has_transparency(img: &Rgba8) -> bool;
pub fn flatten(img: &Rgba8) -> Rgb8;                       // over black
pub fn blur(img: &Rgb8, radius: u32, passes: u32) -> Rgb8;
pub fn darken(img: &Rgb8, k: u8) -> Rgb8;
pub fn quantize(img: &Rgb8, q: Quantize) -> Vec<u16>;
pub fn expand565(word: u16) -> [u8; 3];
pub fn y98(words: &[u16], w: u32, region: &[Rect]) -> f64;
pub fn legible(img: &Rgb8, region: &[Rect]) -> (Vec<u16>, Legibility);
pub fn home_text_region() -> [Rect; 3];

// device files (the theme contract's "Image files")
pub fn encode(w: u32, h: u32, fmt: Fmt, rgb565: &[u16], alpha: &[u8]) -> Result<DeviceImage, ImageError>;
/// fmt 0: the colour plane (alpha ignored); fmt 1: straight colour, 0 where alpha is 0, then alpha; fmt 2: alpha.
pub fn encode_rgba(img: &Rgba8, fmt: Fmt, q: Quantize) -> Result<DeviceImage, ImageError>;
/// fmt 2 from a mask.
pub fn encode_alpha(mask: &Alpha8) -> Result<DeviceImage, ImageError>;
pub fn parse(file: &[u8]) -> Result<(u16, u16, Fmt), ImageError>;
pub fn to_rgba(file: &[u8]) -> Result<Rgba8, ImageError>;
pub fn png(img: &Rgba8) -> Vec<u8>;
/// The mask as a PNG: white, with the mask as alpha.
pub fn png_alpha(mask: &Alpha8) -> Vec<u8>;

// recipes
pub fn wallpaper(src: &[u8], crop: Option<Crop>) -> Result<(DeviceImage, Legibility), ImageError>;
pub fn artwork_cover(src: &[u8]) -> Result<DeviceImage, ImageError>;
pub fn artwork_background(src: &[u8]) -> Result<(DeviceImage, Legibility), ImageError>;
pub fn source_preview(src: &[u8], longest: u32) -> Result<(Probe, Vec<u8>), ImageError>;
pub fn preview_png(file: &[u8], size: u32) -> Result<Vec<u8>, ImageError>;
```

`encode` and `encode_rgba` / `encode_alpha` refuse (`Param`) a side outside 1–480, a plane whose length is not `w·h`,
an alpha plane for fmt 0, a missing one for fmt 1/2, `Quantize::Dither` with fmt 2. `parse` applies exactly the
device's header rules (magic, sides 1–480, fmt 0–2, exact length); `to_rgba` expands words with the bit replication,
alpha 255 for fmt 0, colour black for fmt 2. `png` writes RGB when every alpha is 255, else RGBA; `png_alpha` writes
grey + alpha (white).

## Wallpapers on the computer

### The model

* **Starters**: the six pictures of `design/assets/wallpapers/` (`wallpapers.json`: ids `contour`, `phase`, `orbit`,
  `tide`, `fold`, `lanes`, their names), embedded in m80d at build time with `include_bytes!` from that directory
  (as the theme feature embeds `design/tokens/themes/`). They cannot be deleted. At start the service processes each
  with `wallpaper(png, None)` and keeps the result in `<data dir>/wallpapers/starter-<id>.m80i`, rewritten when its
  bytes differ.
* **Pictures**: what a person adds (`imaging.add`). Each is processed once, at add time, and stored as its device
  file `<data dir>/wallpapers/<id>.m80i`; the source file is not kept. Its **id** is the first 16 hex digits of the
  file's SHA-256 (no starter id consists of 16 hex digits). Its **name** is the source file name without its
  extension, control characters removed, surrounding whitespace trimmed, cut to 48 bytes of UTF-8 at a character
  boundary, `"Picture"` when nothing is left; names are kept in `<data dir>/wallpapers/library.json`
  (`{"format": 1, "names": {"<id>": "<name>"}}`, written atomically).
* **Slots**: global and this computer, kept in `[imaging]` of `config.toml` through the service's one config writer
  (`crate::config::edit_section`), keyed per computer like the theme's (`[imaging.computers.<host_key>]`, `host_key`
  = `[link] host_id` in lower case, `"local"` when empty):

  ```toml
  [imaging.global]
  wallpapers = ["contour", "3f9c2a7e5b8d1046"]   # rotation order; the first is shown when rotate_s is 0
  rotate_s = 3600                                # 0 (no rotation) or 60..604800
  [imaging.computers.000102030405060708090a0b0c0d0e0f]
  wallpapers = []
  rotate_s = 0
  ```

  A slot table that is absent has **never been written** (the theme's default wallpaper applies, below); an empty
  list written explicitly means "no wallpaper". The this-computer slot, while absent, reads as a copy of the global
  slot (as the theme's and power's do); the first write to it starts from that copy.
* A list holds 0–64 ids (the theme section's `wp` limit), no id twice, each a starter or a stored picture. A picture
  is deleted from `<data dir>/wallpapers/` when no slot lists it any more (after `imaging.remove` or `imaging.set`).
  A stored picture whose file has gone missing is left out of the section (logged) and reported with
  `"missing": true` (`ipc.md`).

### Scope

Wallpapers have no scope of their own: **the active scope is the theme's** (`theme.get` `active.scope`), one value
for theme and wallpaper, as the Appearance page's single scope pill shows (`design/patterns/scope.md` "What has
scope": "same, travels with the theme"). The effective slot is the active scope's.

* Reading: `ThemeFeature::active().scope` (built), through `h.feature::<ThemeFeature>()`. Without a theme feature the
  scope is global.
* An `imaging.*` call with `"scope"` makes that scope active **for theme and wallpaper** and then edits that slot,
  exactly as the first edit in the "<Computer> only" view does for the theme. The imaging feature switches it by
  calling the theme feature's own IPC path in process (`Feature::call(h, "theme.set", {"scope": …})`), after its own
  slot is written; if that call fails, the slot write is undone and the call fails with the theme's error.
  `imaging.set {"scope"}` alone switches the scope and changes no list.
* **`slot`** (the gaps1 contract's row 7 rules for `theme.get` / `theme.set` and power): `imaging.get {"slot"}` reads
  that slot (the this-computer slot as the copy of the global one while never written) without changing anything;
  `imaging.add` / `remove` / `set` with `slot` edit that slot **without switching the scope**. Editing the active slot
  is the same as editing without `slot`; editing the inactive one changes no section and sends no notification.
  `slot` with `scope` is refused.
* A scope switch made anywhere (`theme.set {"scope"}`, the Computers page) changes the effective wallpapers too: the
  imaging feature watches `ThemeFeature::subscribe_notes()` and calls `ProfileSections::changed("theme")` on every
  `active` notification.

### The theme's default wallpaper

The resolved theme carries `default-wallpaper` (theme contract "Theme source": a starter's id, or null). While the
effective slot has **never been written**, its list is `[default-wallpaper]` with `rotate_s` 0 if that id is a
starter, else empty (`imaging.get` `default` true). Every built-in theme names its paired starter (request D1, landed
in design-system c2d689f: `graphite` `contour`, `slate` `phase`, `midnight` `orbit`, `ember` `tide`, `paper` `fold`),
so a fresh install shows the theme's starter, and changing the theme changes the wallpaper until the person picks
one. A user theme without `default-wallpaper` (or naming no starter) starts with no wallpaper. The first write to the
slot (`add`, `remove`, `set`) starts from that list and stores it.

### The theme section keys

The wallpapers reach the keyboard inside `theme.cbor` (theme contract "Wallpaper keys"), whose provider is the
theme feature's. For the active scope:

* `wp` = the SHA-256 of each listed picture's device file, in list order, missing files left out, at most 64;
  written only when at least one entry remains.
* `wp_rotate_s` = the slot's `rotate_s`; written only when `wp` is written and it is not 0.
* `SectionContent.assets` gains one `SectionAsset` per distinct `wp` entry: `remote` `/cache/wallpapers/<hex>`,
  `sha256`, `size` 460,812, `local` the stored file. The profile engine uploads those the device lacks before the
  COMMIT that refers to them (built).
* With no wallpaper the section is byte-identical to today's (no `wp`, no `wp_rotate_s`), so every existing theme
  fixture and profile rev stays valid. Byte-exact examples: `fixtures/section_theme_wp.json` (graphite with two
  wallpapers, rotation 3600), `fixtures/section_theme_wp_single.json` (one wallpaper, no rotation).
* The imaging feature calls `ProfileSections::changed("theme")` whenever the keys of the active scope may have
  changed: after every `imaging.add`, `remove` or `set` that changed a slot, on every theme `active` notification
  (scope or theme changed: the default may differ), and once when its starters are processed at start.

The seam that carries the keys from the imaging feature into the theme provider is "Seams" S2.

### Profile export

Not in v1 (decision I10): `profile.export` writes no wallpaper part (the imaging feature registers no section
provider; the theme's part is unchanged), and `profile.import` leaves the wallpaper slots and pictures as they are.

## On the device: the Home background (imaging-fw)

### What is drawn

Only Home shows an image (SPEC §6.7). Home's owner (home-fw, `docs/contracts/home/`) decides **which background**
Home wants: `NONE` (no computer linked, decision I9, or the user has no wallpaper), `WALLPAPER` (the selection
theme-fw keeps for the active profile) or `ARTWORK` with a file hash (the media widget's full form,
`docs/contracts/media/`). imaging-fw loads that image and draws it; it never decides between them.

* The background is one LVGL image object, 480 x 480 at (0, 0), the first child of the Home page, so pixel shift
  moves it with the page and the revealed margin is the screen's `bg` (theme contract). It is drawn from an
  `lv_image_dsc_t` (`LV_COLOR_FORMAT_RGB565`, stride 960) whose data is a PSRAM buffer: no LVGL decoder, no LVGL
  image-cache entry (`lv_image_cache_drop` on a buffer before it is reused).
* **Memory**: two PSRAM buffers of 460,800 bytes (front: drawn; back: being loaded), allocated with
  `heap_caps_malloc(…, MALLOC_CAP_SPIRAM)` on the first request and never freed (921,600 bytes of the 32 MB PSRAM).
  If the allocation fails, every request ends `FAILED` (no image) and `dbg.imaging` reports `alloc_failed`.
* **Loading** runs on imaging-fw's own FreeRTOS task (priority below the LVGL and link tasks, stack 4 KB): stat the
  file, check the 12-byte header with the theme contract's rules (magic, 480 x 480, fmt 0, exact length 460,812),
  read the pixels straight into the back buffer. A missing file, a header or length that fails, or a read error ends
  the request `FAILED`; nothing partial is ever drawn. Paths: `/cache/wallpapers/<hex>`, `/cache/media/<hex>` (under
  the SD mount point).
* **Committing** (LVGL task) swaps the buffers, points the image at the new front buffer (or hides it for `NONE` /
  `FAILED`) and invalidates the whole page once. A change of background is therefore **one full repaint**, and
  home-fw commits it together with its own layout change in the same LVGL call, so a track change that changes
  background and widget is still one repaint (`docs/contracts/home/` "Repaint").
* **Wallpaper rotation and selection**: while the mode is `WALLPAPER`, imaging-fw polls theme-fw's selection
  (`theme_wallpaper_gen()`, every 250 ms on an `lv_timer`) and, when it changes, loads the new file and commits it by
  itself when loaded: one full repaint per rotation step, none while nothing changed. A selection of none, or a file
  that fails, shows no image (theme `bg`); theme-fw skips unusable entries at its next step anyway.
* **Over an image** the on-image set applies: text and controls use the fixed `UI_IMAGE_*` colours of `ui_tokens.h`
  (`image.text`, `image.text-2`, `image.muted`, `image.panel` at 46 %, `image.line`, `image.control`, `image.track`,
  `image.hue-<n>`), and only `accent`, `on-accent`, `ok` and the bar style come from the theme
  (`design/components/keyboard/image-background.md`). `imaging_bg_on_image()` tells Home's widgets which set to use;
  the drawing itself is theirs. Panels are drawn by the keyboard (decision I8).

### Interplay

| situation | what imaging-fw does |
|---|---|
| display OFF or AMBIENT (`ui_display_pause`) | keeps loading and committing; nothing is flushed; waking redraws the whole screen with the current image (power contract). It does not wait for the wake, so the first frame after it is already complete |
| display DIM | no change (the image is dimmed with the backlight) |
| pixel shift (`protect`) | the image moves with the page; the revealed edge is the theme's `bg` |
| static watchdog (`protect`) | unchanged: a still wallpaper counts as static content; a rotation step or a new artwork is a change |
| refresh pass, ambient clock | overlays on `lv_layer_top()` over Home; untouched |
| theme change | no reload; the image is not a theme colour. The theme seam's one repaint redraws it |
| profile activation (KVM switch, sync) | home-fw asks again; a new selection loads and commits (one repaint for the background; the theme's own change may cost another) |
| no SD card, card removed | every request `FAILED`: no image |
| **safe mode** | never runs: safe mode starts no SD card, no link and no feature (`components/safemode`), so no image is ever shown there |
| link lost (15 s) | home-fw asks for `NONE` (decision I9): no image |

### Diagnostics and test hook

Control GET **`dbg.imaging`** →
`{"mode": "none" | "wallpaper" | "artwork", "sha": hex | null, "status": "idle" | "pending" | "ready" | "failed", "shown": hex | null, "on_image": bool, "loads": uint, "failures": uint, "commits": uint, "alloc_failed": bool, "load_ms": uint | null}`
(`sha` the requested file, `shown` the file drawn now, `commits` full-page commits since boot, `load_ms` the last
load's duration). Control SET `dbg.imaging {"mode": text, "sha"?: hex}` requests that background and commits it as
soon as it is loaded, outside home-fw (imaging-fw's own emulator tests; ERR 2 naming the key for anything else).

## Seams

Each seam has one owning lane, a signature fixed here and a stub the maintainer commits with the scaffold, before
the lanes branch (`docs/contracts/README.md` "Seams between lanes"). The owner replaces the stub's bodies and keeps
the signatures.

### S1. `m80-image` (owner **imaging-host**; consumers media-host and deck-host, the Deck wave)

The crate and API above. **Stub**: `host/crates/m80-image/` with the full public API; the trivial functions are real
(`encode`, `encode_rgba` with `Nearest`, `encode_alpha`, `parse`, `to_rgba`, `expand565`, `quantize(Nearest)`,
`centre_square`, `home_text_region`, `darken`, `has_transparency`, `flatten`, `DeviceImage::hex` / `path`,
`Rgba8::new`, the `Limits` constants); `resize`, `cover` and `fit` are nearest-neighbour and `blur` returns a copy;
`png` and `png_alpha` return an empty `Vec`, `y98` returns 0.0, `legible` returns `quantize(Dither)` of the K = 60
darkening with that K; `probe`, `decode`, `svg_mask`, every recipe, `source_preview` and `preview_png` return
`Err(ImageError::Unsupported)`. Consumers test with images they build through `Rgba8::new` and with their own fakes
(deck-host wraps the crate behind its own renderer).

### S2. Wallpaper keys for the theme section (owner **imaging-host**; consumer the theme feature's provider)

`host/crates/m80d/src/features/imaging/keys.rs`, re-exported from the feature module:

```rust
use m80_ipc::api::theme::Scope;
use crate::features::profile::SectionAsset;

/// The wallpaper keys of `theme.cbor` for one scope (README "The theme section keys").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WallpaperKeys {
    /// `wp`: SHA-256 of each device file, rotation order, at most 64. Empty: no `wp` key.
    pub wp: Vec<[u8; 32]>,
    /// `wp_rotate_s`; 0 (or an empty `wp`): no key.
    pub rotate_s: u32,
    /// One asset per distinct `wp` entry (`/cache/wallpapers/<hex>`, 460,812 bytes, the stored file).
    pub assets: Vec<SectionAsset>,
}

pub trait WallpaperSource: Send + Sync + 'static {
    /// The keys of `scope`, given the effective theme's `default-wallpaper`. In memory: never blocks, never fails.
    fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys;
}

/// The imaging feature's registry; exists from the feature's build on, filled at its start.
pub struct Wallpapers { /* OnceLock<Arc<dyn WallpaperSource>> */ }

impl Wallpapers {
    /// Sets the source (once; Err if already set).
    pub fn set(&self, source: std::sync::Arc<dyn WallpaperSource>) -> Result<(), String>;
    /// The keys, or the empty keys while no source is set.
    pub fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys;
}

/// The imaging feature's registry, or None if the imaging feature is not part of this service.
pub fn wallpapers(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<Wallpapers>>;
```

**Consumer wiring (maintainer, with the scaffold; theme amendment T1 below)**: the theme feature takes
`imaging::wallpapers(&h)` in its `start` and keeps it; its `SectionProvider::build` returns the theme's map plus the
keys of `Wallpapers::keys(active scope, effective theme's default_wallpaper)` (canonical CBOR, as "The theme section
keys" says) and their assets. **Stub**: the types above; `Wallpapers::set` stores, `keys` returns the source's keys
or empty; the scaffolded `ImagingFeature` holds an `Arc<Wallpapers>` and `wallpapers(h)` returns it. With the stub
every theme section stays byte-identical to today's, so the built theme tests stay green.

### S3. The Home background on the device (owner **imaging-fw**; consumers home-fw, media-fw)

`firmware/components/imaging/include/imaging.h` (the consumer component `REQUIRES imaging`):

```c
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"

typedef enum { IMAGING_BG_NONE = 0, IMAGING_BG_WALLPAPER, IMAGING_BG_ARTWORK } imaging_bg_mode_t;
typedef enum { IMAGING_IDLE = 0, IMAGING_PENDING, IMAGING_READY, IMAGING_FAILED } imaging_status_t;

/** Create the background object as the first child of the Home page (480 x 480 at 0, 0; hidden until an image is
 *  committed). Once, from the Home screen's create(). LVGL task. */
lv_obj_t *imaging_bg_create(lv_obj_t *page);

/** Ask for a background. WALLPAPER: theme-fw's current selection (sha ignored); ARTWORK: /cache/media/<sha>; NONE.
 *  The same request again is a no-op. Starts loading at once (imaging-fw's task) and returns. LVGL task. */
void imaging_bg_request(imaging_bg_mode_t mode, const uint8_t sha[32]);

/** The last request: PENDING while loading; READY when loaded and not yet committed, or committed; FAILED when there is
 *  nothing to draw (NONE, no selection, missing or invalid file, read error, no PSRAM). LVGL task. */
imaging_status_t imaging_bg_status(void);

/** Make the last request the drawn background if it is READY or FAILED (FAILED and NONE hide the image) and
 *  invalidate the page once; nothing if it is PENDING or already drawn. Returns true if the drawn background
 *  changed. LVGL task; home-fw calls it in the same LVGL call as its own layout change. */
bool imaging_bg_commit(void);

/** The drawn background is an image (the on-image set applies). LVGL task. */
bool imaging_bg_on_image(void);

/* ---- image files for other components (the media cover) ---------------------------------------------------- */

typedef struct {
    lv_image_dsc_t dsc;  /* header.w, h, cf (RGB565, RGB565A8 or A8), stride; data -> buf */
    uint8_t *buf;        /* PSRAM, owned by the image; NULL until the first load */
    size_t cap;          /* bytes allocated in buf */
} imaging_img_t;

/** Read the image file at path (absolute, under the SD mount point) into img, reusing img->buf when large enough.
 *  Applies the header rules (theme contract "Image files") and w <= max_w, h <= max_h. false: missing or invalid,
 *  img unchanged. Blocking SD read: any task but the LVGL task for files above 64 KiB. */
bool imaging_file_load(const char *path, uint16_t max_w, uint16_t max_h, imaging_img_t *img);
/** Header and length only: the file is a valid image of exactly w x h in fmt. Any task. */
bool imaging_file_check(const char *path, uint16_t w, uint16_t h, uint8_t fmt);
void imaging_img_free(imaging_img_t *img);
```

Rules: rotation of a `WALLPAPER` background commits on its own (above); every other change is committed only by
`imaging_bg_commit`. A request made while another is loading replaces it (the older load is discarded when it
ends). **Stub**: `imaging_bg_create` returns a hidden, empty `ui_box` at (0, 0, 480, 480); `request` records the
mode; `status` returns `FAILED` for every request; `commit` returns false; `on_image` false; `imaging_file_load` and
`imaging_file_check` return false; `dbg.imaging` reports the recorded mode. So home-fw lays out over the plain
theme `bg`, and media-fw shows its placeholder tile, until imaging-fw merges.

## Seams this contract uses

| lane | calls | owned by | until that lane merges |
|---|---|---|---|
| imaging-fw | `theme_wallpaper_selected(sha)`, `theme_wallpaper_gen()` (`theme_wallpaper.h`, below) | **maintainer** (theme amendment T2, implemented in the theme component with the scaffold) | if theme-fw is not merged when the scaffold is committed, the stub returns false / 0; imaging-fw tests wallpapers through `SET dbg.imaging` |
| imaging-fw | `ui_screen.h`, `UI_IMAGE_*` (`ui_tokens.h`), `appstate` | built | — |
| imaging-host | `ThemeFeature::active()`, `subscribe_notes()`, `Feature::call(h, "theme.set", …)` | theme (built) | — |
| imaging-host | `profile::sections(h)` → `ProfileSections::changed("theme")`; `SectionAsset` | profiles (built) | — |
| imaging-host | `crate::config::edit_section` | core (built) | — |
| imaging-ui | the UI panel slot (`Feature.panels`, `<PanelSlot slot="appearance">`), below | **maintainer** (core UI, with the scaffold) | in place before the lanes branch |
| imaging-ui | its own client method `imagingThemeScope()` → `theme.get` → `active.scope`, and `profile.get` → `name` | — (IPC only) | — |

**`theme_wallpaper.h`** (in `firmware/components/theme/include/`, added by the maintainer, theme amendment T2):

```c
/** The active profile's selected wallpaper (theme contract "Wallpaper keys"): true and its SHA-256, or false when
 *  none is selected (dbg.theme "wp" null). Any task. */
bool theme_wallpaper_selected(uint8_t sha[32]);
/** Changes whenever the selection changes (activation, rotation step, an entry skipped). Any task. */
uint32_t theme_wallpaper_gen(void);
```

**The UI panel slot** (built by the maintainer in the core UI files with the scaffold; shared by imaging-ui,
home-ui and media-ui): `host/ui/src/features/feature.ts` gains an optional manifest field
`panels?: PanelDef[]` with `PanelDef = { slot: string; order: number; component: ComponentType<PanelProps> }` and
`PanelProps = { view: "global" | "this_computer"; computer: string | null }`; `host/ui/src/features/PanelSlot.tsx`
renders every feature's panels for one slot in ascending `order` (ties by feature id); the Appearance page
(`features/theme/ThemeScreen.tsx`) renders `<PanelSlot slot="appearance" view={view} computer={computer} />` after
its Theme panel, passing the page's scope view. Slot orders: imaging 100 (Wallpaper), home 200 (Home screen), media
300 (Media). The registry test checks that no two panels share a slot and order.

## Lanes and ownership

| lane | branch | may touch |
|---|---|---|
| firmware | `imaging-fw` | `firmware/components/imaging/**` (the background object, buffers, loader task, commit, wallpaper polling, `imaging_file_load` / `_check`, `dbg.imaging`, its `test_host/` — the header check and the request/status state machine are portable and host-tested), `tests/test_m80fw_imaging*.py` |
| service | `imaging-host` | `host/crates/m80-image/**` (the crate), `host/crates/m80d/src/features/imaging/**` (starters, store, slots, scope, `WallpaperKeys` source, IPC), `host/crates/m80-ipc/src/api/imaging.rs`, `host/crates/m80ctl/src/cmd/imaging.rs`, `host/tests/imaging*.rs`, `host/docs/ipc/imaging.md`. No channel, so no m80-proto or m80-sim module |
| ui | `imaging-ui` | `host/ui/src/features/imaging/**` (client + mock slice, the Wallpaper panel contributed to the `appearance` slot: thumbnails, Add picture with the crop dialog, the thumbnail menu, Rotate) |
| integration | maintainer | this contract, the stubs S1–S3, the theme amendments T1 and T2, the UI panel slot, `host/Cargo.toml` (workspace dependencies `m80-image`, `png`, `zune-jpeg`, `resvg`; `host/Cargo.lock`) and `host/crates/m80d/Cargo.toml` (`m80-image`, one line shared with the deck contract's request 14), `tests/crossstack/test_imaging.py`, the registry lines (`features/mod.rs`, `api/mod.rs`, `cmd/mod.rs`: `imaging,`) |

Registry lines and stubs: `tools/new-feature.sh imaging --lanes firmware,service,ui,crossstack` (no `--chan`; this
directory exists), then S1–S3, T1, T2 and the panel slot, before the lanes branch. Paths do not overlap with the
media and home lanes (`docs/contracts/media/`, `docs/contracts/home/`) or with the Deck wave
(`firmware/components/deck/**`, `host/**/deck*`).

### The Home wave's scaffold (imaging, media and home together)

What the maintainer commits before the nine lanes branch, so all of them can start the same day:

| # | what | files |
|---|---|---|
| W1 | the three scaffolds: `tools/new-feature.sh imaging --lanes firmware,service,ui,crossstack`, `media --chan 8 --lanes firmware,service,ui,crossstack`, `home --lanes firmware,service,ui,crossstack` | registry lines: `host/crates/m80d/src/features/mod.rs`, `host/crates/m80-ipc/src/api/mod.rs`, `host/crates/m80ctl/src/cmd/mod.rs` (`imaging,`, `media,`, `home,`); `host/crates/m80-proto/src/chan/mod.rs` and `host/crates/m80-sim/src/chan/mod.rs` (`media,`) |
| W2 | the stubs | `host/crates/m80-image/**` (S1), `features/imaging/keys.rs` (S2), `firmware/components/imaging/include/imaging.h` + stub (S3), `firmware/components/home/include/home_widget.h` + stub with `dbg.home` (home H1), `features/home/layout.rs` (home H2), `host/crates/m80-np-helper/**` (media) |
| W3 | the theme amendments T1 (the provider adds the wallpaper keys from S2) and T2 (`theme_wallpaper.h`) | `host/crates/m80d/src/features/theme/{mod.rs,provider.rs,section.rs}`, `firmware/components/theme/include/theme_wallpaper.h`, `theme_core.c` |
| W4 | Home out of the `ui` component, **in one commit with the gaps1 contract's pre-commit S3** (the Stats screen to `firmware/components/stats/`), with the `stats_layout.h` accessor stub of request G1 (home contract) | `git mv firmware/components/ui/screen_home.c firmware/components/home/screen_home.c`; `firmware/components/ui/CMakeLists.txt` (`SRCS` without `screen_home.c`); `firmware/components/home/CMakeLists.txt`; `firmware/components/stats/include/stats_layout.h` |
| W5 | the UI panel slot | `host/ui/src/features/feature.ts` (`panels`), `host/ui/src/features/PanelSlot.tsx`, `host/ui/src/features/theme/ThemeScreen.tsx` (one `<PanelSlot>`), `host/ui/src/features/registry.test.ts` (slot and order unique) |
| W6 | dependencies | `host/Cargo.toml` (workspace `m80-image`, `png`, `zune-jpeg`, `resvg`), `host/Cargo.lock`, `host/crates/m80d/Cargo.toml` (`m80-image` — the same line the deck contract asks for —, `m80-np-helper`, the `windows` features `Foundation`, `Media_Control`, `Storage_Streams`, the lint comment naming `features/media/macos_sys.rs`) |
| W7 | documents | `docs/contracts/profiles/README.md` "Sections" (row `home`), `docs/protocol/README.md` (row 8 `media`), at integration `host/docs/IPC.md` (rows `imaging`, `media`, `home`) and `docs/contracts/GAPS.md` (rows 5, 27, 38) |
| W8 | before `home` registers its section provider | `host/tests/seams.rs` exact lists as subset checks (the gaps1 contract's pre-commit S6; nothing more if that is in) |

Of the files the gaps1 contract lists as touched by more than one wave, the Home wave needs lines only in the five Rust
registries (W1), `firmware/components/ui/CMakeLists.txt` (W4), the profiles "Sections" table (W7) and, at integration,
`host/docs/IPC.md`. It needs nothing in `host/ui/src/service/types.ts`, `host/crates/m80-ipc/src/api/status.rs` /
`host/docs/ipc/status.md`, the core m80d files, `host/ui/src-tauri/src/lib.rs` (the Wallpaper panel's file chooser uses
`@tauri-apps/plugin-dialog` `open` from the feature's own client, as the files and profile features do), the UI's
core client files or `host/ui/src/features/overview/**` (the live Home preview is a later pass).

## Acceptance tests

Firmware (host tests under ASan/UBSan; emulator with an SD image; assert on `dbg.imaging` and the panel model's
frame output; files `tests/test_m80fw_imaging*.py`):
* Header check host tests: `docs/contracts/theme/fixtures/image_fmt0.json`, `image_fmt1.json`, `image_fmt2.json`
  pass `imaging_file_check` with their `w`, `h`, `fmt`; wrong magic, one byte short or long, `w` 0 and 481, fmt 3,
  and a valid 4 x 4 file checked as 480 x 480 fail.
* Request state machine host tests (fake loader and clock): request → PENDING → READY → commit (true, one
  invalidation); the same request again is a no-op; a second request while loading discards the first; FAILED
  commits as no image; NONE commits as no image; commit while PENDING does nothing; rotation (fake `theme_wallpaper_gen`
  change) loads and commits by itself only in `WALLPAPER` mode.
* Emulator: a 480 x 480 fmt 0 file written to `/cache/wallpapers/<hex>`, a theme section naming it in `wp` activated
  with theme-fw's `SET dbg.theme_act` (once theme-fw and T2 are in; before that `{"mode": "artwork", "sha"}` with the
  file at `/cache/media/<hex>`), then `SET dbg.imaging {"mode": "wallpaper"}` shows the image: frame pixels at 16
  sample points away from text equal the file's words expanded with the bit replication; exactly one full-frame
  flush for the commit; `commits` + 1. A second `wp` entry and `wp_rotate_s` 60 → after 60 s of virtual time with the
  display ON, the second image with exactly one more full-frame flush.
* Emulator: a missing file, a 460,811-byte file and a fmt 1 file each end `failed`, show the theme `bg` and cause no
  partial frame; a valid file replaced by the next request shows the second image only.
* Emulator: with rendering paused (`dbg.power` driving OFF), a request loads and commits with no flush; the wake's
  first frame shows the new image.
* Emulator: pixel shift at (3, 3): the revealed edge pixels are the theme `bg`, the image moved by (3, 3).
* PSRAM: `dbg.imaging` after ten requests shows one allocation (heap check: PSRAM free drops by 921,600 bytes once).
* Safe mode: a restart into safe mode with a wallpaper selected and on the card shows the safe-mode screen, pixel
  for pixel the same as with no SD card.

Service (`cargo test`; m80-image unit tests in its crate):
* `fixtures/pipeline_dither.json`: `quantize(Dither)` and `quantize(Nearest)` of `rgb888` equal `dither` and
  `nearest` word for word, and `encode(…, Fmt::Rgb565, dither)` equals `m80i_dither_hex`.
* `fixtures/pipeline_legible.json`: `legible(rgb888, region)` gives `k`, the words, and `y98` / `contrast` within
  1e-9 / 1e-6.
* `encode` / `parse` / `to_rgba` against `docs/contracts/theme/fixtures/image_fmt0.json`, `_fmt1`, `_fmt2`: encoding
  their decoded pixels (fmt 0 and 1 through `quantize(Nearest)` of the expanded colours) gives `hex`; `parse` refuses
  every case the firmware's header test refuses.
* Decoding: PNG grey, grey + alpha, palette + `tRNS`, RGB 16-bit, RGBA, interlaced; JPEG baseline, progressive,
  grey and CMYK — generated in the test with the `png` crate and small checked-in JPEGs (`host/crates/m80-image/
  tests/data/`, owned by the lane); a 2 x 3 JPEG with each EXIF orientation 1–8 decodes to the same displayed
  pixels; a truncated file → `Corrupt`; a GIF → `Unsupported`; under `Limits::PICTURE` 12,001 px, 48,000,001 px and
  a 64 MiB + 1 file → `TooLarge` and an SVG → `Unsupported`; under `Limits::ICON` a 20 MiB + 1 file and 40,000,001 px
  → `TooLarge`; random byte strings (proptest, 500) never panic.
* For Quick Actions (deck contract): an SVG decodes under `Limits::ICON` with its longer side at 448; an SVG naming an
  external image (`href="file:///etc/hosts"`, `href="https://…"`) decodes without it and opens no file or socket (the
  resolver is called with nothing to resolve); `svg_mask` of a Lucide icon (`design/assets/icons/lucide/`) at 8, 36 and
  152 gives n x n masks, twice the same bytes; `cover` of a 300 x 100 picture to 48 x 48 keeps the centre third;
  `fit(…, 448)` leaves a 300 x 200 picture unchanged and makes 4000 x 3000 448 x 336; `has_transparency` is false for an
  opaque PNG and true with one pixel of alpha 254; `encode_rgba` fmt 1 of `docs/contracts/theme/fixtures/image_fmt1.json`'s
  pixels equals its `hex` except the first pixel's colour word, which is 0 (that pixel's alpha is 0; `encode` with the
  fixture's own planes gives `hex` exactly); `encode_rgba(…, Fmt::A8, Quantize::Dither)` →
  `Param`; `png_alpha` decodes back (with the `png` crate) to white with the mask as alpha.
* Recipes: sizes and file lengths as the table says; `wallpaper` of a white picture gives `contrast ≥ 7.0` over
  `home_text_region()` and K < 60; of a dark picture K = 60; property test (proptest, 50 random 64 x 48 pictures
  scaled up): every `wallpaper` and `artwork_background` result passes `contrast ≥ 7.0` (or K = 5), and the same input
  gives the same bytes twice.
* Starters: all six process at start; their files exist in the store; `imaging.get` lists them in the
  `wallpapers.json` order with its names.
* Slots and scope: every `fixtures/ipc_imaging_*.json` call against a service holding that story returns its
  `result` or `error` (sha256 values of starters and pictures compared for shape only: they depend on the pipeline);
  `imaging.set {"scope": "this_computer"}` makes `theme.get` `active.scope` `this_computer` and copies the global
  list; `slot` edits the named slot without switching the scope, and an edit of the inactive slot calls no `changed`
  and sends no notification; a failing theme write undoes the slot; a scope switch made with `theme.set` is followed by
  `changed("theme")`; a restart keeps slots and pictures; removing the last reference deletes the stored file; a
  failed config write → `-32004`, nothing changed.
* Default wallpaper: with a theme whose `default-wallpaper` is `orbit` and a never-written slot, `imaging.get` gives
  `fixtures/ipc_imaging_get_default.json`; with `"dunes"` (not a starter) the list is empty; the first `imaging.add`
  stores `[orbit, <new>]`.
* Section keys: with the theme feature, the stub replaced by the real source, the slot `[A, B]` / 3600 makes the theme
  provider's `build()` return exactly `fixtures/section_theme_wp.json` `cbor_hex` (the two example hashes standing for
  A and B through a test source) and two assets; one entry and rotation 0 gives `section_theme_wp_single.json`; no
  entry gives `docs/contracts/theme/fixtures/section_graphite.json` byte for byte.
* IPC limits: `imaging.image {"size": 480}` of a noise picture and `imaging.inspect` of a 12,000 x 4,000 noise PNG
  each fit in one IPC line (< 1 MiB).

UI (vitest, mock client answering with `fixtures/ipc_imaging_*.json`; `design/screens/desktop/appearance.md`):
* The Wallpaper panel renders in the `appearance` slot after the Theme panel: thumbnails in list order from
  `imaging.get` (each image from `imaging.image {"id", "size": 128}`), the first marked current, the Processing fill
  while an `imaging.add` is in flight; with `default` true the list reads as the theme's default.
* Add picture: the native chooser (PNG, JPEG), `imaging.inspect`, the crop dialog (270 x 270 square over the preview,
  drag to move, wheel and pinch to zoom, never outside the picture), the 106 preview of Home; "Add picture" sends
  `imaging.add {"path", "crop"}` in source pixels (preview coordinates scaled by `w / preview.w`); errors show as
  the design says (`-32602` `reason` `unsupported` → "This file is not a PNG or JPEG picture.").
* Thumbnail menu (right-click and the Menu key): "Use as wallpaper" → `imaging.set` with that id first; "Move left" /
  "Move right" → `imaging.set` with the swapped order; "Remove" → `imaging.remove` and the toast "Removed <name>".
* Rotate select: Off / Every 10 minutes / Every hour / Every day → `imaging.set {"rotate_s": 0 | 600 | 3600 | 86400}`.
* Scope: in the "<Computer> only" view while the computer uses the shared value, the first edit sends `"scope":
  "this_computer"`; "Use all computers" sends `imaging.set {"scope": "global"}`; the "All computers" view while the
  computer uses its own reads and edits with `"slot": "global"` (only when the result carries `slot`); the panel head
  notes follow `design/patterns/scope.md`; `imaging` notifications update the panel without a reload.
* No colour literal in `src/features/imaging/**` outside test fixtures.

## Cross-stack scenario (integration)

`tests/crossstack/test_imaging.py`, with theme, profiles and home merged: `m80ctl imaging add <a JPEG> --crop …`
then `m80ctl imaging set <id>` → after the profile sync the emulated card holds `/cache/wallpapers/<hex>` (460,812
bytes, the hash of the stored file), `dbg.theme` `wp` is 0, `dbg.imaging` shows `wallpaper` with that hash and Home's
frame shows the picture behind the clock in the on-image set; `m80ctl imaging set --rotate 60` with two pictures →
after 60 s of virtual time the background changes with exactly one full-frame flush; `m80ctl imaging set --ids ''`
→ the next sync drops `wp`, the next COMMIT's clean-up removes the file, Home shows `bg`; `m80ctl theme set --scope
this_computer` then `imaging set` on the global slot leaves the device's wallpaper unchanged; the link dropped for
15 s → no image; HELLO again → the image returns.

## Requests to other contracts

**Theme (`docs/contracts/theme/`)**, applied by the maintainer with the scaffold:
* **T1** — in "Wallpaper keys", replace the sentence beginning "`wp` and `wp_rotate_s` are specified here as the
  device sees them; the service writes them only once that contract exists" and the bullet "**Until the imaging
  contract exists (wave 2)**: …" (service half) with:
  > The service writes `wp` and `wp_rotate_s` from the imaging contract (`docs/contracts/imaging/` "The theme section
  > keys"): the theme feature's `SectionProvider::build` adds the keys of `imaging::wallpapers(h)` for the active
  > scope and the effective theme's `default-wallpaper`, and their files as `SectionContent.assets`. With no wallpaper
  > the section is unchanged (no `wp`, no `wp_rotate_s`). The imaging feature calls `changed("theme")` when its keys
  > change; `theme.set`, `theme.import` and `theme.delete` keep calling it when the theme's own bytes change.

  and in "Acceptance tests", Service, "Section provider": add "with the imaging seam's stub, every `build()` result is
  unchanged; with a test `WallpaperSource`, `build()` adds its keys and assets (imaging fixtures
  `section_theme_wp*.json`)". The device half ("Home shows the theme's plain `bg` … whatever `wp` says") is replaced
  by: "Home shows the selected image (imaging contract, 'On the device')".
* **T2** — "Lanes and ownership": the theme component gains the public header `include/theme_wallpaper.h` (above),
  implemented in `theme_core.c` from its selection state (`S.wp_sel`, `S.cur.s.wp`, a counter bumped in `adopt()` and
  in `rotate()` when `wp_sel` changes), added by the maintainer; acceptance: "`theme_wallpaper_selected` reports the
  entry `dbg.theme` `wp` names, and `theme_wallpaper_gen` changes exactly when `wp` changes".
* **T3** — "Device behaviour", the bullet "Text and controls over an image use the fixed on-image set": add "which
  Home draws through `imaging_bg_on_image()` (imaging contract)". And in the seam's audit
  (`check_all_filled_areas_are_tokens`, `tests/test_m80fw_theme_seam.py`, maintainer): Home is audited only while
  `dbg.imaging` `on_image` is false (an image is not a token colour).

**Design system (`design/`)**, for the design:
* **D1** — set `default-wallpaper` in each built-in theme source to its paired starter (`graphite` `contour`, `slate`
  `phase`, `midnight` `orbit`, `ember` `tide`, `paper` `fold`; `wallpapers.json` "suits"), so a fresh install shows a
  wallpaper (decision I6). This regenerates `source_*.json` and `resolved_*.json` (and the IPC theme fixtures that
  embed them), not `section_*.json`. **Landed** (design-system c2d689f, 2026-11-14; merged on the branch
  `contracts-amend2`): it regenerated `source_*.json`, `resolved_*.json` and the `invalid_*.json` theme fixtures, and
  the same branch updated the hand-written IPC fixtures that embed a built-in theme
  (`theme/fixtures/ipc_theme_list.json`, `ipc_theme_notification.json`, `ipc_theme_set.json`,
  `ipc_theme_set_scope_only.json`, `gaps1/fixtures/ipc_theme_get_slot.json`); `section_*.json` are unchanged.
* **D2** — `appearance.md` "Add image": the chooser accepts PNG and JPEG (HEIC and WebP are not decoded in v1,
  decision I3), and the Add flow offers the six starters too (`imaging.add {"starter"}`), since a starter removed from
  the list has no other way back.
* **D3** — the Home screen and Media panels on Appearance (home and media contracts) have no design yet; their
  author's layout is in `docs/contracts/home/README.md` and `docs/contracts/media/README.md`.

**Profiles (`docs/contracts/profiles/`)**: in "Scope", replace "Brightness and wallpaper scope have no contract yet"
by "Wallpaper scope is the theme's (`docs/contracts/imaging/` "Scope"); brightness scope has no contract yet". The
Computers page's wallpaper row (profiles-ui, "What is shared") then reads "Same as the theme" instead of "Not
available yet" (a profiles-ui follow-up, not part of this wave's lanes).

**Deck (`docs/contracts/deck/`)**: none; its eight operations are served as "What serves Quick Actions" lists (its
request 13), with dithering a parameter it leaves at `Nearest`. Its `/cache/icons/<hh>/<hex>` layout and naming are its
own; `m80-image` has no icon path constant.

**gaps1 (`docs/contracts/gaps1/`)**: none. Its row 7 gives `theme.get` / `theme.set` and `power.get` /
`power.set_policy` a `slot` member for the shared value; `imaging.get` / `add` / `remove` / `set` take the same member
with the same rules (`ipc.md`), so the Appearance page's "All computers" view can show and edit the shared wallpapers
as it does the shared theme.

**GAPS (`docs/contracts/GAPS.md`)**: rows 27 and 38 are answered by this contract, row 5 by this contract with media
and home (the data the Overview preview needs: `imaging.image`, `media.get`, `media.artwork`, `home.get`; drawing
the preview is the desktop redesign's).

## Open points

1. **Which picture the keyboard shows now with rotation on.** The design marks it on the current thumbnail; the
   device rotates locally and reports its index only in `dbg.theme` (diagnostics). v1 marks the first entry (where
   rotation starts). A device report (e.g. a settings-device style key) is a later contract.
2. **Upload and read times** on the real card and link (above): to measure on hardware; a 64-picture rotation is
   about 29.5 MB to upload once.
3. **HEIC and WebP** (decision I3): would need OS decoders or more crates.
4. **Wallpapers in a profile export** (decision I10).
5. **The live Home preview** (Overview 280 px, Appearance 270 px, `design/components/desktop/device-preview.md`)
   with wallpaper and media is the desktop redesign's; this contract supplies its data only.
6. **Pressed controls on an image** borrow `image.track` (design open point); unchanged here.
7. **A flat `/cache/wallpapers/`** (decision I12): with many computers each rotating many pictures the directory can
   reach 1,024 long names, scanned on every open. If that is measured to matter on the real card, fan it out as the deck
   contract does for icons (`/cache/wallpapers/<hh>/<hex>`); that changes the theme contract's path and theme-fw's
   clean-up, so it is a theme amendment, not this contract's.
