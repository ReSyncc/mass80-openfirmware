//! Persistence (README "Wallpapers on the computer"): the `[imaging]` config section (the two slots,
//! keyed per computer as the theme's) and the wallpaper store `<data dir>/wallpapers/`:
//!
//! * `<id>.m80i` — a picture's device file (480 x 480 fmt 0, 460,812 bytes); `id` = the first 16 hex
//!   digits of its SHA-256;
//! * `starter-<id>.m80i` — a starter's device file, rewritten at start when its bytes differ;
//! * `library.json` — `{"format": 1, "names": {"<id>": "<name>"}}`, the pictures' names.
//!
//! ```toml
//! [imaging.global]
//! wallpapers = ["contour", "3f9c2a7e5b8d1046"]   # rotation order; the first is shown when rotate_s is 0
//! rotate_s = 3600                                # 0 (no rotation) or 60..604800
//! [imaging.computers.000102030405060708090a0b0c0d0e0f]
//! wallpapers = []
//! rotate_s = 0
//! ```
//!
//! A slot table that is absent has never been written. Files are written to a temporary file next to
//! the target and renamed into place, so no partial file is ever left.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The size of a wallpaper's device file (480 x 480 fmt 0).
pub const FILE_BYTES: u64 = 12 + 480 * 480 * 2;
/// At most this many wallpapers in a slot (the theme section's `wp` limit).
pub const MAX_LIST: usize = 64;
/// The rotation interval's range (0 = no rotation).
pub const ROTATE_MIN: u32 = 60;
pub const ROTATE_MAX: u32 = 604_800;
/// `library.json`'s format.
const LIBRARY_FORMAT: u32 = 1;
const LIBRARY: &str = "library.json";

/// One slot: its list and rotation interval.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotConfig {
    /// Rotation order; the first is shown when `rotate_s` is 0.
    #[serde(default)]
    pub wallpapers: Vec<String>,
    /// 0 or 60..=604800.
    #[serde(default)]
    pub rotate_s: u32,
}

/// `[imaging]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImagingSection {
    /// The global slot (absent: never written).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global: Option<SlotConfig>,
    /// "This computer"'s slot per host key (other installs' entries are kept as they are).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub computers: BTreeMap<String, SlotConfig>,
}

impl ImagingSection {
    /// Every slot's list (every install's).
    pub fn lists(&self) -> impl Iterator<Item = &Vec<String>> {
        self.global
            .iter()
            .chain(self.computers.values())
            .map(|s| &s.wallpapers)
    }
}

/// Whether `rotate_s` is a valid interval.
pub fn valid_rotate(rotate_s: u32) -> bool {
    rotate_s == 0 || (ROTATE_MIN..=ROTATE_MAX).contains(&rotate_s)
}

/// Whether `id` has a picture's shape: 16 lowercase hex digits.
pub fn picture_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Validator for [`crate::feature::ConfigSection`]: types, the interval's range and at most 64
/// wallpapers a slot (ids are not checked: one naming nothing known is left out of the slot).
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: ImagingSection = v.clone().try_into().map_err(|e| e.to_string())?;
    let slots = s
        .global
        .iter()
        .map(|g| ("imaging.global".to_string(), g))
        .chain(
            s.computers
                .iter()
                .map(|(k, c)| (format!("imaging.computers.{k}"), c)),
        );
    for (name, slot) in slots {
        if !valid_rotate(slot.rotate_s) {
            return Err(format!(
                "{name}.rotate_s must be 0 or {ROTATE_MIN}..={ROTATE_MAX}"
            ));
        }
        if slot.wallpapers.len() > MAX_LIST {
            return Err(format!(
                "{name}.wallpapers holds more than {MAX_LIST} entries"
            ));
        }
    }
    Ok(())
}

/// Writes `[imaging]` through the service's one config writer: `edit` gets the section as the file
/// holds it now (so other installs' entries written meanwhile are kept) and returns the new one.
/// Returns the new section and the previous value (for [`restore`]).
pub fn write_section(
    path: &Path,
    edit: impl FnOnce(ImagingSection) -> ImagingSection,
) -> Result<(ImagingSection, Option<toml::Value>), String> {
    let mut written = None;
    let previous = crate::config::edit_section(path, "imaging", |cur| {
        let now: ImagingSection = match cur {
            Some(v) => v.clone().try_into().map_err(|e| format!("[imaging]: {e}"))?,
            None => ImagingSection::default(),
        };
        let new = edit(now);
        written = Some(new.clone());
        Ok(Some(new))
    })?;
    Ok((written.unwrap_or_default(), previous))
}

/// Puts back the `[imaging]` value [`write_section`] replaced (best effort).
pub fn restore(path: &Path, previous: Option<toml::Value>) {
    if let Err(e) = crate::config::edit_section(path, "imaging", |_| Ok(previous)) {
        tracing::warn!(path = %path.display(), error = %e, "could not restore [imaging] in the config file");
    }
}

// ---- files ---------------------------------------------------------------------------------

/// Writes `data` to a temporary file next to `path` and renames it into place; on failure no
/// temporary file is left and `path` is unchanged.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{name}.m80d-tmp"));
    let r = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// A picture's device file.
pub fn picture_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.m80i"))
}

/// A starter's device file.
pub fn starter_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("starter-{id}.m80i"))
}

/// The SHA-256 of `bytes` if they are a wallpaper's device file (480 x 480, fmt 0, exact length).
pub fn wallpaper_sha(bytes: &[u8]) -> Option<[u8; 32]> {
    match m80_image::parse(bytes) {
        Ok((480, 480, m80_image::Fmt::Rgb565)) => Some(Sha256::digest(bytes).into()),
        _ => None,
    }
}

/// Lowercase hex.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The stored pictures: every `<16 hex>.m80i` that is a wallpaper's device file whose hash starts with
/// its name (others are left out, logged), as id → SHA-256.
pub fn read_pictures(dir: &Path) -> BTreeMap<String, [u8; 32]> {
    let mut out = BTreeMap::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                tracing::warn!(error = %e, "wallpaper store unreadable");
            }
            return out;
        }
    };
    for e in entries.flatten() {
        let p = e.path();
        let Some(id) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".m80i"))
            .filter(|id| picture_id(id))
        else {
            continue;
        };
        let ok = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() == FILE_BYTES);
        match std::fs::read(&p).ok().filter(|_| ok).and_then(|b| wallpaper_sha(&b)) {
            Some(sha) if hex(&sha[..8]) == id => {
                out.insert(id.to_owned(), sha);
            }
            _ => tracing::warn!(id, "wallpaper store: a file that is not this picture's is left out"),
        }
    }
    out
}

/// A starter's stored file, if it is a wallpaper's device file: its SHA-256.
pub fn read_starter(dir: &Path, id: &str) -> Option<[u8; 32]> {
    let p = starter_file(dir, id);
    if !std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() == FILE_BYTES) {
        return None;
    }
    std::fs::read(&p).ok().and_then(|b| wallpaper_sha(&b))
}

#[derive(Debug, Serialize, Deserialize)]
struct Library {
    format: u32,
    #[serde(default)]
    names: BTreeMap<String, String>,
}

/// `library.json`'s names (none if it is missing or unreadable, logged).
pub fn read_names(dir: &Path) -> BTreeMap<String, String> {
    let p = dir.join(LIBRARY);
    match std::fs::read(&p) {
        Ok(b) => match serde_json::from_slice::<Library>(&b) {
            Ok(l) if l.format == LIBRARY_FORMAT => l.names,
            Ok(l) => {
                tracing::warn!(format = l.format, "library.json: unknown format; names not read");
                BTreeMap::new()
            }
            Err(e) => {
                tracing::warn!(error = %e, "library.json unreadable; names not read");
                BTreeMap::new()
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => {
            tracing::warn!(error = %e, "library.json unreadable; names not read");
            BTreeMap::new()
        }
    }
}

/// The bytes of `library.json` for `names`.
pub fn library_bytes(names: &BTreeMap<String, String>) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(&Library {
        format: LIBRARY_FORMAT,
        names: names.clone(),
    })
    .unwrap_or_default();
    b.push(b'\n');
    b
}

/// Writes `library.json` atomically.
pub fn write_names(dir: &Path, names: &BTreeMap<String, String>) -> io::Result<()> {
    write_atomic(&dir.join(LIBRARY), &library_bytes(names))
}

/// The current bytes of `library.json` (None: absent), for an undo.
pub fn names_bytes(dir: &Path) -> Option<Vec<u8>> {
    std::fs::read(dir.join(LIBRARY)).ok()
}

/// Puts `library.json` back as `prev` was (best effort).
pub fn restore_names(dir: &Path, prev: Option<Vec<u8>>) {
    let p = dir.join(LIBRARY);
    let r = match prev {
        Some(b) => write_atomic(&p, &b),
        None => std::fs::remove_file(&p).or_else(|e| match e.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        }),
    };
    if let Err(e) = r {
        tracing::warn!(error = %e, "library.json: could not undo");
    }
}

/// A picture's name from its source path (README "Pictures"): the file name without its extension,
/// control characters removed, surrounding whitespace trimmed, cut to 48 bytes of UTF-8 at a character
/// boundary; `Picture` when nothing is left.
pub fn picture_name(path: &str) -> String {
    let file = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clean: String = file.chars().filter(|c| !c.is_control()).collect();
    let mut name = clean.trim().to_owned();
    if name.len() > 48 {
        let mut end = 48;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name = name.trim_end().to_owned();
    }
    if name.is_empty() {
        "Picture".into()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn section_round_trips_and_validates() {
        let text = "[imaging.global]\nwallpapers = [\"contour\", \"3f9c2a7e5b8d1046\"]\nrotate_s = 3600\n\
                    [imaging.computers.000102030405060708090a0b0c0d0e0f]\nwallpapers = []\nrotate_s = 0\n";
        let c = Config::parse(text, "test").unwrap();
        let s: ImagingSection = c.section("imaging").unwrap();
        assert_eq!(
            s.global,
            Some(SlotConfig {
                wallpapers: vec!["contour".into(), "3f9c2a7e5b8d1046".into()],
                rotate_s: 3600
            })
        );
        assert_eq!(s.computers["000102030405060708090a0b0c0d0e0f"], SlotConfig::default());
        assert_eq!(s.lists().count(), 2);
        for bad in [
            "[imaging.global]\nrotate_s = 59\n",
            "[imaging.global]\nrotate_s = 604801\n",
            "[imaging.global]\nwallpapers = \"contour\"\n",
            "[imaging.global]\ncolour = 1\n",
            "[imaging]\nscope = \"global\"\n",
        ] {
            assert!(Config::parse(bad, "test").is_err(), "{bad:?}");
        }
        let many: Vec<String> = (0..65).map(|i| format!("\"{i:016x}\"")).collect();
        let full = format!("[imaging.global]\nwallpapers = [{}]\n", many.join(", "));
        assert!(Config::parse(&full, "test").is_err());
        assert!(Config::parse("[imaging.global]\nrotate_s = 604800\n", "test").is_ok());
    }

    #[test]
    fn writing_keeps_the_rest_and_other_installs() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.toml");
        std::fs::write(
            &p,
            "# mine\n[time]\nsync_interval_secs = 600\n\n[imaging.computers.other]\nwallpapers = [\"tide\"]\nrotate_s = 60\n",
        )
        .unwrap();
        let (new, prev) = write_section(&p, |mut s| {
            s.global = Some(SlotConfig {
                wallpapers: vec!["fold".into()],
                rotate_s: 0,
            });
            s
        })
        .unwrap();
        assert!(prev.is_some());
        assert_eq!(new.computers["other"].wallpapers, ["tide"]);
        let back: ImagingSection = Config::load(&p).unwrap().section("imaging").unwrap();
        assert_eq!(back, new);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.starts_with("# mine\n[time]\n"), "{text}");
        restore(&p, prev);
        let back: ImagingSection = Config::load(&p).unwrap().section("imaging").unwrap();
        assert_eq!(back.global, None);
        assert_eq!(back.computers["other"].rotate_s, 60);
    }

    #[test]
    fn names_follow_the_rules() {
        assert_eq!(picture_name("/Users/me/Pictures/Lake at dusk.jpg"), "Lake at dusk");
        assert_eq!(picture_name("/a/  spaced \t name .png"), "spaced  name");
        assert_eq!(picture_name("/a/.png"), ".png", "a dot file has no extension");
        assert_eq!(picture_name("/a/ .jpg"), "Picture");
        assert_eq!(picture_name("/a/\u{7}\u{1b}.jpg"), "Picture");
        let long = "é".repeat(30); // 60 bytes
        let n = picture_name(&format!("/a/{long}.jpg"));
        assert_eq!(n.len(), 48);
        assert!(n.chars().all(|c| c == 'é'));
        let odd = format!("/a/{}x.jpg", "a".repeat(47)); // 48 bytes then one more
        assert_eq!(picture_name(&odd).len(), 48);
        let three = format!("/a/{}€.jpg", "a".repeat(46)); // a 3-byte char across the 48th byte
        assert_eq!(picture_name(&three), "a".repeat(46));
        assert!(picture_id("0123456789abcdef") && !picture_id("0123456789ABCDEF") && !picture_id("contour"));
    }

    #[test]
    fn the_store_reads_only_valid_picture_files() {
        let t = tempfile::tempdir().unwrap();
        let file = m80_image::encode(480, 480, m80_image::Fmt::Rgb565, &vec![0x1234; 480 * 480], &[]).unwrap();
        let id = &file.hex()[..16];
        write_atomic(&picture_file(t.path(), id), &file.bytes).unwrap();
        // misnamed, too short, a starter file, not an id
        write_atomic(&picture_file(t.path(), "0000000000000000"), &file.bytes).unwrap();
        write_atomic(&picture_file(t.path(), "1111111111111111"), &file.bytes[..100]).unwrap();
        write_atomic(&starter_file(t.path(), "orbit"), &file.bytes).unwrap();
        write_atomic(&t.path().join("notes.m80i"), &file.bytes).unwrap();
        let got = read_pictures(t.path());
        assert_eq!(got.keys().collect::<Vec<_>>(), [id]);
        assert_eq!(got[id], file.sha256);
        assert_eq!(read_starter(t.path(), "orbit"), Some(file.sha256));
        assert_eq!(read_starter(t.path(), "tide"), None);
        assert!(read_pictures(&t.path().join("missing")).is_empty());
        // library.json
        assert!(read_names(t.path()).is_empty());
        let names = BTreeMap::from([(id.to_owned(), "Lake".to_owned())]);
        write_names(t.path(), &names).unwrap();
        assert_eq!(read_names(t.path()), names);
        let text = std::fs::read_to_string(t.path().join(LIBRARY)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["format"], 1);
        assert_eq!(v["names"][id], "Lake");
        std::fs::write(t.path().join(LIBRARY), b"{\"format\": 2}").unwrap();
        assert!(read_names(t.path()).is_empty());
        let prev = names_bytes(t.path());
        write_names(t.path(), &BTreeMap::new()).unwrap();
        restore_names(t.path(), prev);
        assert_eq!(std::fs::read(t.path().join(LIBRARY)).unwrap(), b"{\"format\": 2}");
    }
}
