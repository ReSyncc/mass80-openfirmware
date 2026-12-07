//! m80-image: the computer-side image pipeline (docs/contracts/imaging/README.md "The image pipeline").
//!
//! A library with no I/O, no threads and no `unsafe`: bytes in, bytes out. Callers run it off the
//! controller task (`tokio::task::spawn_blocking`). Identical input and parameters give byte-identical
//! output on every run of the same crate version (SVG rasterisation, floating point in `tiny-skia`: on
//! every computer of the same CPU architecture). Consumers: the imaging feature (wallpapers), the media
//! feature (artwork) and the deck feature (Quick Actions icons, behind its own renderer).
//!
//! * **Sources** ([`probe`], [`decode`], [`svg_mask`]; `source.rs`, `svg.rs`): PNG (every colour type
//!   and depth the `png` crate reads, 16 bits reduced to the high byte, interlaced), JPEG (`zune-jpeg`:
//!   baseline, progressive, grey, YCbCr, CMYK; EXIF orientation applied) and, under limits that allow it,
//!   SVG (`resvg`, with no external resources and no fonts). Detected by content. Bounded by [`Limits`]
//!   before any pixel is allocated; a malformed file is an error, never a panic.
//! * **Steps** (`scale.rs`, `tone.rs`): crop, scale (area averaging down, bilinear up, in premultiplied
//!   alpha, exact integer arithmetic), cover, fit, flatten, blur, darken, quantise (nearest or the 4 x 4
//!   ordered dither), the 98th-percentile luminance and the darkening until legible.
//! * **Device files and PNG** (`file.rs`): the theme contract's `M80I` fmt 0 / 1 / 2, and PNG.
//! * **Recipes** (`recipe.rs`): [`wallpaper`], [`artwork_cover`], [`artwork_background`],
//!   [`source_preview`], [`preview_png`].
//!
//! Input limits (README "Sources", [`Limits`]): a file of at most `max_bytes`; each side 1 to `max_side`
//! (never above 12,000) and at most `max_pixels` pixels, checked from the header before decoding, so a
//! decoded picture holds at most `4 · max_pixels` bytes (192,000,000 for [`Limits::PICTURE`],
//! 160,000,000 for [`Limits::ICON`]). An SVG is at most [`Limits::ICON`]'s 20 MiB, rendered at most 480 px
//! a side; its embedded images count against the icon limits together; its rendering cost is capped
//! (`svg.rs`: at most 50,000 nodes and about 1,024 canvases of drawn pixels, small pattern tiles, bounded
//! filter primitives).
#![forbid(unsafe_code)]

mod file;
mod recipe;
mod scale;
mod source;
mod svg;
mod tone;

pub const WALLPAPER_SIZE: u32 = 480;
pub const COVER_SIZE: u32 = 84;
pub const HEADER_LEN: usize = 12;
pub const WALLPAPER_DIR: &str = "/cache/wallpapers";
pub const MEDIA_DIR: &str = "/cache/media";

/// Sides of a device image file.
pub(crate) const FILE_SIDE_MAX: u32 = 480;
/// Sides of a decoded image ([`Rgba8::new`]).
pub(crate) const IMAGE_SIDE_MAX: u32 = 12_000;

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
    pub const PICTURE: Limits = Limits {
        max_bytes: 64 << 20,
        max_side: 12_000,
        max_pixels: 48_000_000,
        svg_longest: None,
    };
    /// Quick Actions images (deck contract): 20 MiB, 12,000 px, 40,000,000 px, SVG at 448.
    pub const ICON: Limits = Limits {
        max_bytes: 20 << 20,
        max_side: 12_000,
        max_pixels: 40_000_000,
        svg_longest: Some(448),
    };
}

/// 8-bit RGBA, straight alpha, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba8 {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[u8; 4]>,
}
impl Rgba8 {
    /// Err(Param) unless px.len() == w * h and both sides are 1..=12,000.
    pub fn new(w: u32, h: u32, px: Vec<[u8; 4]>) -> Result<Rgba8, ImageError> {
        if !(1..=IMAGE_SIDE_MAX).contains(&w) || !(1..=IMAGE_SIDE_MAX).contains(&h) {
            return Err(ImageError::Param(format!(
                "{w} x {h}: sides must be 1 to 12000"
            )));
        }
        if px.len() as u64 != u64::from(w) * u64::from(h) {
            return Err(ImageError::Param(format!(
                "{} pixels for {w} x {h}",
                px.len()
            )));
        }
        Ok(Rgba8 { w, h, px })
    }
}
/// 8-bit RGB, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb8 {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[u8; 3]>,
}
/// An alpha mask (coverage), rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alpha8 {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFormat {
    Png,
    Jpeg,
    Svg,
}
/// What a source file is, as displayed (EXIF orientation applied; an SVG at its rendered size).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub format: SourceFormat,
    pub w: u32,
    pub h: u32,
}
/// A square in displayed source pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub size: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    Rgb565 = 0,
    Rgb565A8 = 1,
    A8 = 2,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantize {
    Dither,
    Nearest,
}

/// The darkening step's outcome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Legibility {
    pub k: u8,
    pub y98: f64,
    pub contrast: f64,
}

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
    pub fn hex(&self) -> String {
        self.sha256.iter().map(|b| format!("{b:02x}")).collect()
    }
    /// "<dir>/<hex>", e.g. path(WALLPAPER_DIR).
    pub fn path(&self, dir: &str) -> String {
        format!("{dir}/{}", self.hex())
    }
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

// ---- sources ----------------------------------------------------------------------------------

/// The format (by content) and displayed size of a source file under `limits`, without decoding its
/// pixels (an SVG is parsed: its size rendered with the longer side at `limits.svg_longest`).
/// `TooLarge` above a limit, `Unsupported` for anything but PNG, JPEG and (when allowed) SVG, `Corrupt`
/// for a malformed header.
pub fn probe(src: &[u8], limits: &Limits) -> Result<Probe, ImageError> {
    source::probe(src, limits)
}

/// A source file to straight RGBA8 as displayed (EXIF orientation applied; an SVG rendered with its
/// longer side at `limits.svg_longest`), under `limits` (README "Sources").
pub fn decode(src: &[u8], limits: &Limits) -> Result<Rgba8, ImageError> {
    source::decode(src, limits)
}

/// SVG to an n x n coverage mask (n 1..=480; Deck uses 8..=152). Same SVG rules as decode; ICON byte limit.
pub fn svg_mask(svg: &[u8], n: u32) -> Result<Alpha8, ImageError> {
    svg::mask(svg, n)
}

// ---- steps ------------------------------------------------------------------------------------

/// The centred square: `s = min(w, h)`, `x = (w − s) div 2`, `y = (h − s) div 2`.
pub fn centre_square(w: u32, h: u32) -> Crop {
    scale::centre_square(w, h)
}

/// The square `c`: `size ≥ 1`, `x + size ≤ w`, `y + size ≤ h`, else `Crop`.
pub fn crop(img: &Rgba8, c: Crop) -> Result<Rgba8, ImageError> {
    scale::crop(img, c)
}

/// To exactly `w` x `h`: area averaging down, bilinear up (pixel centres aligned), in premultiplied
/// alpha, rounded half up (README "Steps"; `scale.rs` has the exact weights).
pub fn resize(img: &Rgba8, w: u32, h: u32) -> Rgba8 {
    scale::resize(img, w, h)
}

/// Scaled (as [`resize`]) so it covers `w` x `h` with its aspect kept, then the centred `w` x `h` (the
/// odd pixel at the right / bottom).
pub fn cover(img: &Rgba8, w: u32, h: u32) -> Rgba8 {
    scale::cover(img, w, h)
}

/// Scaled down, never up, so the longer side is at most `longest` (aspect kept, each side rounded half up,
/// at least 1).
pub fn fit(img: &Rgba8, longest: u32) -> Rgba8 {
    scale::fit(img, longest)
}

/// Whether any pixel's alpha is below 255.
pub fn has_transparency(img: &Rgba8) -> bool {
    tone::has_transparency(img)
}

/// Over black `#000000`: `c = (c · a + 127) div 255`.
pub fn flatten(img: &Rgba8) -> Rgb8 {
    tone::flatten(img)
}

/// A separable box blur of `radius` (window `2·radius + 1`), `passes` times, rows then columns each time,
/// edge pixels repeated: `out = (sum + radius) div (2·radius + 1)` (artwork background: radius 16,
/// 3 passes).
pub fn blur(img: &Rgb8, radius: u32, passes: u32) -> Rgb8 {
    tone::blur(img, radius, passes)
}

/// `v' = (v · K + 50) div 100` per 8-bit channel, K in percent.
pub fn darken(img: &Rgb8, k: u8) -> Rgb8 {
    tone::darken(img, k)
}

/// To RGB565 words: `Nearest` is the theme contract's snap, `Dither` the design reference's 4 x 4 ordered
/// dither (README "Quantising"). The word is `(r5 << 11) | (g6 << 5) | b5`.
pub fn quantize(img: &Rgb8, q: Quantize) -> Vec<u16> {
    tone::quantize(img, q)
}

/// A word back to 8 bits with the theme contract's bit replication.
pub fn expand565(word: u16) -> [u8; 3] {
    tone::expand565(word)
}

/// The 98th-percentile luminance of `region` (README "Darkening until legible"): nearest rank
/// `(98 · n + 99) div 100` of the region's pixels (`words` rows of `w`) expanded to 8 bits.
pub fn y98(words: &[u16], w: u32, region: &[Rect]) -> f64 {
    tone::y98(words, w, region)
}

/// Darkened until `image.text` reaches 7:1 over `region`, dithered (README "Darkening until legible"):
/// the dithered words of the first K of 60, 55, …, 5 that passes (or of K = 5), and the outcome.
pub fn legible(img: &Rgb8, region: &[Rect]) -> (Vec<u16>, Legibility) {
    tone::legible(img, region)
}

/// Where on-image text sits outside the widget panels, in both Home layouts: x 16–463 by y 16–119,
/// y 140–275 and y 288–307 (116,480 pixels).
pub fn home_text_region() -> [Rect; 3] {
    tone::home_text_region()
}

// ---- device files (the theme contract's "Image files") ----------------------------------------

/// A device image file from its planes: `rgb565` for fmt 0 and 1, `alpha` for fmt 1 and 2, as given.
/// `Param` for a side outside 1–480, a plane whose length is not `w·h`, an alpha plane for fmt 0 or a
/// missing one for fmt 1 / 2 (and a colour plane for fmt 2).
pub fn encode(
    w: u32,
    h: u32,
    fmt: Fmt,
    rgb565: &[u16],
    alpha: &[u8],
) -> Result<DeviceImage, ImageError> {
    file::encode(w, h, fmt, rgb565, alpha)
}

/// fmt 0: the colour plane (alpha ignored); fmt 1: straight colour, 0 where alpha is 0, then alpha; fmt 2: alpha.
pub fn encode_rgba(img: &Rgba8, fmt: Fmt, q: Quantize) -> Result<DeviceImage, ImageError> {
    file::encode_rgba(img, fmt, q)
}

/// fmt 2 from a mask.
pub fn encode_alpha(mask: &Alpha8) -> Result<DeviceImage, ImageError> {
    file::encode_alpha(mask)
}

/// The device's header rules exactly: magic `M80I`, sides 1–480, fmt 0–2, exact length (the two reserved
/// fields are ignored).
pub fn parse(file: &[u8]) -> Result<(u16, u16, Fmt), ImageError> {
    file::parse(file)
}

/// A device file as RGBA8: words expanded with the bit replication, alpha 255 for fmt 0, colour black for
/// fmt 2.
pub fn to_rgba(file: &[u8]) -> Result<Rgba8, ImageError> {
    file::to_rgba(file)
}

/// PNG of `img`, 8-bit: RGB when every alpha is 255, else RGBA (empty for an image with an empty side).
pub fn png(img: &Rgba8) -> Vec<u8> {
    file::png(img)
}

/// The mask as a PNG: white, with the mask as alpha.
pub fn png_alpha(mask: &Alpha8) -> Vec<u8> {
    file::png_alpha(mask)
}

// ---- recipes ----------------------------------------------------------------------------------

/// Wallpapers: decode, crop (or the centred square), 480 x 480, flatten, darken until legible, dither, fmt 0.
pub fn wallpaper(src: &[u8], crop: Option<Crop>) -> Result<(DeviceImage, Legibility), ImageError> {
    recipe::wallpaper(src, crop)
}

/// The media cover: decode, cover 84 x 84, flatten, dither, fmt 0.
pub fn artwork_cover(src: &[u8]) -> Result<DeviceImage, ImageError> {
    recipe::artwork_cover(src)
}

/// The media background: decode, cover 480 x 480, flatten, blur, darken until legible, dither, fmt 0.
pub fn artwork_background(src: &[u8]) -> Result<(DeviceImage, Legibility), ImageError> {
    recipe::artwork_background(src)
}

/// The app's crop dialog: the probe and a PNG fitted to `longest` (at least 1).
pub fn source_preview(src: &[u8], longest: u32) -> Result<(Probe, Vec<u8>), ImageError> {
    recipe::source_preview(src, longest)
}

/// Thumbnails and previews in the app: a device file as a PNG of `size` (its longer side, 1–480).
pub fn preview_png(file: &[u8], size: u32) -> Result<Vec<u8>, ImageError> {
    recipe::preview_png(file, size)
}
