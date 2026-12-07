//! The image and its manifest (README "Image acceptance rules" I1–I8; `ipc.md` §4), checked on the bytes read **once**
//! into memory: the job writes exactly those bytes ([`CheckedImage`]). The port of `tools/hw/hw_espimage.py`
//! (`parse_app_image(require_hash=True)`) and of the manifest acceptance of `tools/hw/hw_store.py` (`accept`), which
//! agree with it on every case of `fixtures/image_cases.json` (`tests/image_rules.rs`). Pure: no device, no process.
use super::{hex, Refusal, APP_MAX, CHIP_ID_ESP32P4, FLASH_SIZE};
use md5::Md5;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashHeader {
    pub size: u32,
    pub mode: String,
    pub freq_mhz: u32,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDesc {
    pub project: String,
    pub version: String,
    pub idf: String,
    pub date: String,
    pub time: String,
    pub elf_sha256: [u8; 32],
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppImage {
    pub size: u32,
    pub chip_id: u16,
    pub min_rev: u16,
    pub max_rev: u16,
    pub flash: FlashHeader,
    pub desc: Option<AppDesc>,
}

/// The only project this guard writes.
pub const PROJECT: &str = "m80fw";
/// The vendor's project name (K13: the stock firmware).
pub const STOCK_PROJECT: &str = "smartKeyboard";
/// The build profile of the keyboard's firmware (I7).
pub const PROFILE: &str = "hw";
/// I6: the crash-injection `test` build's log text (`tools/hw/hw_preflight.py` `TEST_HOOK_MARK`).
pub const TEST_HOOK_MARK: &[u8] = b"debug hook: ";
/// I4: the header's flash settings of an image for this keyboard.
pub const FLASH_MODE: &str = "dio";
pub const FLASH_FREQ_MHZ: u32 = 40;
/// A manifest is a few hundred bytes; a larger file is not read (`hw_store.MANIFEST_MAX`).
pub const MANIFEST_MAX: u64 = 64 * 1024;

/// ipc.md §4: the image's papers (`tools/hw/preflight.sh --manifest`), **as read from its file**: any JSON, so
/// that `check_image` judges I7 itself (a missing required key, a value of the wrong type or one that differs, a
/// file that is not a JSON object: one `manifest_mismatch` naming them, `fixtures/image_cases.json`). Unknown
/// keys are kept and ignored. The getters read the keys of a well-formed manifest (None when absent or of
/// another type); a [`CheckedImage`]'s manifest has every required key.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Manifest(pub serde_json::Value);

/// The keys ipc.md §4 requires, in the order a `manifest_mismatch` names them.
pub const MANIFEST_REQUIRED: [&str; 11] = [
    "v", "project", "version", "build", "sha256", "size", "chip_id", "rev_min", "rev_max", "flash",
    "proto",
];

impl Manifest {
    /// The manifest file's text; text that is not JSON gives a manifest that is not an object (`json`).
    pub fn from_text(text: &str) -> Manifest {
        Manifest(serde_json::from_str(text).unwrap_or(serde_json::Value::Null))
    }
    fn str(&self, k: &str) -> Option<&str> {
        self.0.get(k).and_then(|v| v.as_str())
    }
    pub fn version(&self) -> Option<&str> {
        self.str("version")
    }
    /// `"<16 hex>-<profile>"`.
    pub fn build(&self) -> Option<&str> {
        self.str("build")
    }
    pub fn sha256(&self) -> Option<&str> {
        self.str("sha256")
    }
    pub fn size(&self) -> Option<u64> {
        self.0.get("size").and_then(|v| v.as_u64())
    }
    pub fn proto(&self) -> Option<u64> {
        self.0.get("proto").and_then(|v| v.as_u64())
    }
    pub fn idf(&self) -> Option<&str> {
        self.str("idf")
    }
    pub fn built(&self) -> Option<&str> {
        self.str("built")
    }
}

pub(crate) const HEADER_LEN: usize = 24;
pub(crate) const SEGMENT_HEADER_LEN: usize = 8;
const APP_DESC_MAGIC: u32 = 0xABCD_5432;
pub(crate) const APP_DESC_LEN: usize = 256;
/// Shorter than this is not an image at all (a header and one segment header).
const MIN_IMAGE_LEN: usize = HEADER_LEN + SEGMENT_HEADER_LEN;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

/// The header's flash size nibble, mode byte and frequency nibble (`tools/hw/hw_espimage.py`).
pub(crate) fn flash_header(mode: u8, size_freq: u8) -> FlashHeader {
    let size = match size_freq >> 4 {
        n @ 0..=7 => (1u32 << 20) << n,
        _ => 0,
    };
    let mode = match mode {
        0 => "qio",
        1 => "qout",
        2 => "dio",
        3 => "dout",
        _ => "",
    };
    let freq_mhz = match size_freq & 0xF {
        0x0 => 40,
        0x1 => 26,
        0x2 => 20,
        0xF => 80,
        _ => 0,
    };
    FlashHeader {
        size,
        mode: mode.to_string(),
        freq_mhz,
    }
}

/// `esp_app_desc_t` at the start of the first segment's data; None without its magic.
pub(crate) fn parse_desc(seg0: &[u8]) -> Option<AppDesc> {
    if seg0.len() < APP_DESC_LEN || u32_at(seg0, 0) != APP_DESC_MAGIC {
        return None;
    }
    let mut elf_sha256 = [0u8; 32];
    elf_sha256.copy_from_slice(&seg0[144..176]);
    Some(AppDesc {
        version: cstr(&seg0[16..48]),
        project: cstr(&seg0[48..80]),
        time: cstr(&seg0[80..96]),
        date: cstr(&seg0[96..112]),
        idf: cstr(&seg0[112..144]),
        elf_sha256,
    })
}

/// The header fields of an image whose first `bytes` are given (at least 24); None without the 0xE9 magic. The
/// segment count comes first.
pub(crate) fn header(bytes: &[u8]) -> Option<(u8, AppImage)> {
    if bytes.len() < HEADER_LEN || bytes[0] != 0xE9 {
        return None;
    }
    let image = AppImage {
        size: 0,
        chip_id: u16_at(bytes, 12),
        min_rev: u16_at(bytes, 15),
        max_rev: u16_at(bytes, 17),
        flash: flash_header(bytes[2], bytes[3]),
        desc: None,
    };
    Some((bytes[1], image))
}

/// The offset of the checksum byte after segments that end at `end` (the last byte of the 16-byte block that
/// follows them), as `hw_espimage.parse_app_image` computes it.
pub(crate) fn checksum_at(end: usize) -> usize {
    ((end + 16) & !0xF) - 1
}

/// I2: a valid app image (the port of hw_espimage.parse_app_image(require_hash=True)): magic 0xE9, 1–16 segments
/// that stay inside the file, the segment checksum, `hash_appended` 1 with the appended SHA-256 equal to the
/// contents, no trailing bytes. The details are `hw_espimage`'s (`fixtures/image_cases.json` `details`).
pub fn parse_app_image(bytes: &[u8]) -> Result<AppImage, Refusal> {
    let bad = |d: String| Refusal::new("image_invalid", d);
    if bytes.len() < MIN_IMAGE_LEN {
        return Err(bad("file too short to be an ESP image".into()));
    }
    if bytes[0] != 0xE9 {
        return Err(bad(format!(
            "bad image magic 0x{:02x} (expected 0xe9)",
            bytes[0]
        )));
    }
    let (nseg, mut image) = header(bytes).ok_or_else(|| bad("not an ESP app image".into()))?;
    if !(1..=16).contains(&nseg) {
        return Err(bad(format!("implausible segment count {nseg}")));
    }
    let mut off = HEADER_LEN;
    let mut sum: u8 = 0xEF;
    let mut first: Option<&[u8]> = None;
    for i in 0..nseg {
        if off + SEGMENT_HEADER_LEN > bytes.len() {
            return Err(bad(format!(
                "segment {i} header runs past the end of the file"
            )));
        }
        let len = u32_at(bytes, off + 4) as usize;
        off += SEGMENT_HEADER_LEN;
        if len > bytes.len() - off {
            return Err(bad(format!(
                "segment {i} ({len} bytes) runs past the end of the file"
            )));
        }
        let seg = &bytes[off..off + len];
        first.get_or_insert(seg);
        sum = seg.iter().fold(sum, |a, b| a ^ b);
        off += len;
    }
    let ck = checksum_at(off);
    if ck >= bytes.len() {
        return Err(bad("file truncated before the checksum byte".into()));
    }
    if bytes[ck] != sum {
        return Err(bad(format!(
            "segment checksum mismatch (file 0x{:02x}, computed 0x{sum:02x})",
            bytes[ck]
        )));
    }
    let mut end = ck + 1;
    match bytes[23] {
        1 => {
            if end + 32 > bytes.len() {
                return Err(bad("file truncated before the appended SHA-256".into()));
            }
            if Sha256::digest(&bytes[..end]).as_slice() != &bytes[end..end + 32] {
                return Err(bad(
                    "appended SHA-256 does not match the image contents".into()
                ));
            }
            end += 32;
        }
        0 => return Err(bad("image has no appended SHA-256 (hash_appended=0)".into())),
        n => return Err(bad(format!("bad hash_appended field {n}"))),
    }
    if end != bytes.len() {
        return Err(bad(format!(
            "{} unexpected trailing bytes after the image",
            bytes.len() - end
        )));
    }
    image.size = bytes.len() as u32;
    image.desc = first.and_then(parse_desc);
    Ok(image)
}

/// "<16 hex>" of the descriptor's ELF SHA-256; None when it is all zeros.
pub fn build_id(desc: &AppDesc) -> Option<String> {
    if desc.elf_sha256.iter().all(|&b| b == 0) {
        return None;
    }
    Some(super::hex(&desc.elf_sha256[..8]))
}

/// A version of three dot-separated numbers in ASCII digits without leading zeros (`0.3.0`, `0.10.2`; not `0.3`,
/// `0.3.0-dev`, `00.1.0`), as `tools/hw/hw_store.version_key`; None otherwise. Compared as numbers (README I5, I11).
pub fn version_key(v: &str) -> Option<(u64, u64, u64)> {
    let mut parts = v.split('.');
    let mut num = || -> Option<u64> {
        let p = parts.next()?;
        let ok = !p.is_empty()
            && p.bytes().all(|b| b.is_ascii_digit())
            && (p == "0" || !p.starts_with('0'))
            && p.len() <= 18;
        ok.then(|| p.parse().ok()).flatten()
    };
    let key = (num()?, num()?, num()?);
    parts.next().is_none().then_some(key)
}

/// A firmware build string `"<16 hex>-<profile>"` (lower-case hex, a profile of `[a-z0-9]+`) split in two; None
/// for anything else (`hw_store.BUILD_RE`, matched in full).
pub fn split_build(build: &str) -> Option<(&str, &str)> {
    let (id, profile) = build.split_once('-')?;
    let id_ok = id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let profile_ok = !profile.is_empty()
        && profile
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    (id_ok && profile_ok).then_some((id, profile))
}

/// An image that passed I1–I8. The only way to get one is `check_image`; `Session::write` takes nothing else.
#[derive(Debug, Clone)]
pub struct CheckedImage {
    bytes: Arc<[u8]>,
    sha256: [u8; 32],
    pub(crate) md5: [u8; 16],
    image: AppImage,
    manifest: Manifest,
}
impl CheckedImage {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }
    pub fn image(&self) -> &AppImage {
        &self.image
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    /// The MD5 the verify compares with the chip's (`SPI_FLASH_MD5`).
    pub fn md5(&self) -> [u8; 16] {
        self.md5
    }
    /// The same papers over other bytes (what a memory fault would make of a checked image), for the guard's tests.
    #[cfg(test)]
    pub(crate) fn with_bytes(&self, bytes: Vec<u8>) -> CheckedImage {
        CheckedImage {
            bytes: bytes.into(),
            ..self.clone()
        }
    }
}

fn int(v: &serde_json::Value) -> Option<i128> {
    v.as_u64()
        .map(i128::from)
        .or_else(|| v.as_i64().map(i128::from))
}

fn too_large(len: u64) -> Refusal {
    Refusal::new("image_too_large", format!("{len} bytes; at most {APP_MAX}"))
}

/// I7: the keys of `m` that are missing or differ from the image (in [`MANIFEST_REQUIRED`]'s order; `json` alone
/// when it is not an object), and the build profile when the build is well formed. Strict types, as
/// `hw_store.accept`: integers are JSON integers (not `true`, not `1.0`), strings are strings, `sha256` lower case.
fn manifest_fields(
    m: &Manifest,
    bytes: &[u8],
    sha256: &[u8; 32],
    img: &AppImage,
) -> (Vec<&'static str>, Option<String>) {
    let Some(obj) = m.0.as_object() else {
        return (vec!["json"], None);
    };
    let desc = img.desc.as_ref();
    let desc_build = desc.map(|d| hex(&d.elf_sha256[..8]));
    let mut fields = vec![];
    let mut profile = None;
    for k in MANIFEST_REQUIRED {
        let Some(v) = obj.get(k) else {
            fields.push(k);
            continue;
        };
        let ok = match k {
            "v" => int(v) == Some(1),
            "project" => v.as_str() == Some(PROJECT),
            "version" => v
                .as_str()
                .is_some_and(|s| desc.is_none_or(|d| s == d.version)),
            "build" => match v.as_str().and_then(split_build) {
                Some((id, p)) => {
                    profile = Some(p.to_string());
                    desc_build.as_deref().is_none_or(|b| b == id)
                }
                None => false,
            },
            "sha256" => v.as_str() == Some(hex(sha256).as_str()),
            "size" => int(v) == Some(bytes.len() as i128),
            "chip_id" => int(v) == Some(i128::from(img.chip_id)),
            "rev_min" => int(v) == Some(i128::from(img.min_rev)),
            "rev_max" => int(v) == Some(i128::from(img.max_rev)),
            "flash" => v.as_object().is_some_and(|f| {
                f.get("size_mb").and_then(int) == Some(i128::from(img.flash.size >> 20))
                    && f.get("mode").and_then(|x| x.as_str()) == Some(img.flash.mode.as_str())
                    && f.get("freq_mhz").and_then(int) == Some(i128::from(img.flash.freq_mhz))
            }),
            "proto" => int(v).is_some(),
            _ => true,
        };
        if !ok {
            fields.push(k);
        }
    }
    (fields, profile)
}

/// I1–I8, all of them (every failure listed, in table order). I1 or I2 failing ends the check (the others need the
/// parsed image); otherwise each failing rule of I3–I8 adds one refusal: I3 `image_chip`, I4 one
/// `image_flash_header` naming every header field that is off, I5 `image_project`, `image_version`, `image_invalid`
/// (no descriptor, or no build id), I6 `image_test_build`, I7 `manifest_missing` or one `manifest_mismatch` naming
/// every key that is missing or differs (`differs: k1, k2`), then `image_profile`, I8 `image_proto` (skipped without
/// a manifest or without an integer `proto`).
pub fn check_image(
    bytes: Vec<u8>,
    manifest: Option<&Manifest>,
    proto_major: u32,
) -> Result<CheckedImage, Vec<Refusal>> {
    // I1 (the file reader refuses a larger file before reading it: read_image_file)
    if bytes.len() > APP_MAX as usize {
        return Err(vec![too_large(bytes.len() as u64)]);
    }
    // I2
    let img = parse_app_image(&bytes).map_err(|r| vec![r])?;
    let sha256: [u8; 32] = Sha256::digest(&bytes).into();
    let mut out = vec![];
    // I3
    if img.chip_id != CHIP_ID_ESP32P4 {
        out.push(Refusal::new(
            "image_chip",
            format!("chip id 0x{:x}, not ESP32-P4 (0x12)", img.chip_id),
        ));
    }
    // I4
    let fl = &img.flash;
    let mut off = vec![];
    if fl.size != FLASH_SIZE {
        off.push(format!("size_mb {}", fl.size >> 20));
    }
    if fl.mode != FLASH_MODE {
        off.push(format!("mode {}", fl.mode));
    }
    if fl.freq_mhz != FLASH_FREQ_MHZ {
        off.push(format!("freq_mhz {}", fl.freq_mhz));
    }
    if !off.is_empty() {
        out.push(Refusal::new(
            "image_flash_header",
            format!("header {}; expected 8 MB, dio, 40 MHz", off.join(", ")),
        ));
    }
    // I5
    match &img.desc {
        None => out.push(Refusal::new("image_invalid", "no app descriptor")),
        Some(d) => {
            if d.project != PROJECT {
                out.push(Refusal::new(
                    "image_project",
                    format!("project '{}'", d.project),
                ));
            }
            if version_key(&d.version).is_none() {
                out.push(Refusal::new(
                    "image_version",
                    format!("version '{}'", d.version),
                ));
            }
            if build_id(d).is_none() {
                out.push(Refusal::new(
                    "image_invalid",
                    "no build id (the ELF SHA-256 is all zeros)",
                ));
            }
        }
    }
    // I6
    if bytes
        .windows(TEST_HOOK_MARK.len())
        .any(|w| w == TEST_HOOK_MARK)
    {
        out.push(Refusal::new(
            "image_test_build",
            "the image contains the crash-injection hook's log text",
        ));
    }
    // I7, I8
    match manifest {
        None => out.push(Refusal::new("manifest_missing", "no manifest")),
        Some(m) => {
            let (fields, profile) = manifest_fields(m, &bytes, &sha256, &img);
            if !fields.is_empty() {
                out.push(Refusal::new(
                    "manifest_mismatch",
                    format!("differs: {}", fields.join(", ")),
                ));
            }
            if let Some(p) = profile.filter(|p| p != PROFILE) {
                out.push(Refusal::new(
                    "image_profile",
                    format!("build profile '{p}'"),
                ));
            }
            if let Some(p) = m.0.get("proto").and_then(int) {
                if p != i128::from(proto_major) {
                    out.push(Refusal::new("image_proto", format!("manifest proto {p}")));
                }
            }
        }
    }
    if !out.is_empty() {
        return Err(out);
    }
    let md5: [u8; 16] = <Md5 as md5::Digest>::digest(&bytes).into();
    Ok(CheckedImage {
        bytes: bytes.into(),
        sha256,
        md5,
        image: img,
        manifest: manifest
            .cloned()
            .unwrap_or(Manifest(serde_json::Value::Null)),
    })
}

/// I1 for a file: readable, a regular file (a FIFO or a device is never opened), at most [`APP_MAX`] bytes — a
/// larger file is refused (`image_too_large`) before it is read, and never more than `APP_MAX + 1` bytes are read
/// whatever it has become since; anything else unreadable is `image_unreadable` with the OS error.
pub fn read_image_file(path: &Path) -> Result<Vec<u8>, Refusal> {
    let unreadable = |d: String| Refusal::new("image_unreadable", d);
    let meta = std::fs::metadata(path).map_err(|e| unreadable(e.to_string()))?;
    if !meta.is_file() {
        return Err(unreadable("not a regular file".into()));
    }
    if meta.len() > u64::from(APP_MAX) {
        return Err(too_large(meta.len()));
    }
    let f = std::fs::File::open(path).map_err(|e| unreadable(e.to_string()))?;
    let mut data = Vec::with_capacity(meta.len() as usize);
    f.take(u64::from(APP_MAX) + 1)
        .read_to_end(&mut data)
        .map_err(|e| unreadable(e.to_string()))?;
    if data.len() > APP_MAX as usize {
        return Err(too_large(data.len() as u64));
    }
    Ok(data)
}

/// The manifest file next to an image (`<image>.json`): None when there is none (`manifest_missing`); a file that is
/// not a small regular JSON file gives a manifest that is not an object (`manifest_mismatch` naming `json`).
pub fn read_manifest_file(path: &Path) -> Option<Manifest> {
    let not_json = || Some(Manifest(serde_json::Value::Null));
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return not_json(),
    };
    if !meta.is_file() || meta.len() > MANIFEST_MAX {
        return not_json();
    }
    match std::fs::read_to_string(path) {
        Ok(text) => Some(Manifest::from_text(&text)),
        Err(_) => not_json(),
    }
}

/// The path of an image's manifest: `<image>.json` (ipc.md `Source` `file`).
pub fn manifest_path(image: &Path) -> std::path::PathBuf {
    let mut p = image.as_os_str().to_owned();
    p.push(".json");
    p.into()
}

/// I1–I8 for an image file and its manifest (`<image>.json`): the image is read once ([`read_image_file`]; I1
/// failing ends the check), then [`check_image`].
pub fn check_image_file(path: &Path, proto_major: u32) -> Result<CheckedImage, Vec<Refusal>> {
    let bytes = read_image_file(path).map_err(|r| vec![r])?;
    let manifest = read_manifest_file(&manifest_path(path));
    check_image(bytes, manifest.as_ref(), proto_major)
}

/// ipc.md §4 "The previous image's manifest" (README A4): for an image read back from the keyboard
/// ([`super::Session::read_installed`]), the manifest the service keeps beside it — the header's and descriptor's
/// values, `build` the build the keyboard reported for itself (INFO `build` while linked, else the keyboard
/// record's), `proto` the protocol its HELLO spoke, `made_by` `"m80d: read back from the keyboard"`. None (the
/// read-back image is not kept) unless the bytes parse as an m80fw image whose build id is `reported_build`'s 16 hex
/// digits (`fixtures/manifest_previous_020.json`).
pub fn read_back_manifest(bytes: &[u8], reported_build: &str, proto: u32) -> Option<Manifest> {
    let img = parse_app_image(bytes).ok()?;
    let d = img.desc.as_ref()?;
    let (id, _) = split_build(reported_build)?;
    if d.project != PROJECT || build_id(d).as_deref() != Some(id) {
        return None;
    }
    Some(Manifest(serde_json::json!({
        "v": 1,
        "project": d.project,
        "version": d.version,
        "build": reported_build,
        "sha256": hex(&Sha256::digest(bytes)),
        "size": bytes.len(),
        "chip_id": img.chip_id,
        "rev_min": img.min_rev,
        "rev_max": img.max_rev,
        "flash": {"size_mb": img.flash.size >> 20, "mode": img.flash.mode, "freq_mhz": img.flash.freq_mhz},
        "proto": proto,
        "idf": d.idf,
        "built": format!("{} {}", d.date, d.time),
        "made_by": "m80d: read back from the keyboard",
    })))
}
