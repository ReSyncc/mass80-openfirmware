//! Channel 2 — files: transfer to/from the device SD card.
//!
//! Paths are absolute within the SD root, `/`-separated, UTF-8, at most 255 bytes, and limited to
//! names FAT stores as given ([`validate_path`], the device's rules; both sides use them).

use alloc::string::String;
use alloc::vec::Vec;

use crate::msg::{cbor_map, request, Ack, Bytes};
use crate::chan::FILES;

/// Channel id.
pub const ID: u8 = crate::chan::FILES;

/// Method ids on the files channel.
pub mod method {
    /// Stat a path.
    pub const STAT: u16 = 1;
    /// List a directory (paged).
    pub const LIST: u16 = 2;
    /// Start an upload.
    pub const WRITE_BEGIN: u16 = 3;
    /// Upload one chunk.
    pub const WRITE_CHUNK: u16 = 4;
    /// Finish an upload (device verifies sha256, renames atomically).
    pub const WRITE_END: u16 = 5;
    /// Read a byte range.
    pub const READ: u16 = 6;
    /// Delete a file or directory.
    pub const DELETE: u16 = 7;
    /// Create a directory.
    pub const MKDIR: u16 = 8;
    /// Move a file or directory; never replaces (`docs/contracts/gaps1/README.md` "Row 24").
    pub const RENAME: u16 = 9;
}

/// Why a device path is invalid. The rules are the device's (`docs/protocol/chan-2-files.md`
/// "Paths", firmware `files_path.c`): a path is accepted exactly when FatFs stores it under the very
/// name given. The shared case table is `docs/contracts/files/fixtures/paths.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    /// Empty or does not start with `/`.
    NotAbsolute,
    /// Longer than [`MAX_PATH_LEN`] bytes (or a name longer than 255 UTF-16 units).
    TooLong,
    /// Contains a `..` component.
    DotDot,
    /// An empty (`//`, trailing `/`) or `.` component.
    BadComponent,
    /// NUL or another control character (U+0000–U+001F, U+007F, U+0080–U+009F).
    Control,
    /// A character FAT does not allow in a name: `\ * : < > | " ?`.
    BadChar,
    /// A component ending in `.` or ` ` (FAT would silently drop them).
    Trailing,
    /// The device's upload staging directory ([`STAGING_DIR`]) or anything in it; the device
    /// answers ERR 5 (denied) for these, ERR 2 for every other rule.
    Reserved,
}

impl PathError {
    /// The rule's name in `docs/contracts/files/fixtures/paths.json`.
    pub fn rule(self) -> &'static str {
        match self {
            PathError::NotAbsolute => "not_absolute",
            PathError::TooLong => "too_long",
            PathError::DotDot => "dotdot",
            PathError::BadComponent => "bad_component",
            PathError::Control => "control",
            PathError::BadChar => "bad_char",
            PathError::Trailing => "trailing",
            PathError::Reserved => "reserved",
        }
    }
}

impl core::fmt::Display for PathError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // the device's messages (files_path_strerror)
        f.write_str(match self {
            PathError::NotAbsolute => "path must start with '/'",
            PathError::TooLong => "path longer than 255 bytes",
            PathError::DotDot => "path must not contain '..'",
            PathError::BadComponent => "path contains an empty, '.', or invalid component",
            PathError::Control => "path contains NUL or a control character",
            PathError::BadChar => {
                "path contains a character FAT does not allow (\\ * : < > | \" ?)"
            }
            PathError::Trailing => "path component ends with '.' or ' ' (FAT would drop it)",
            PathError::Reserved => "reserved path",
        })
    }
}

impl core::error::Error for PathError {}

/// Maximum device path length in bytes (UTF-8).
pub const MAX_PATH_LEN: usize = 255;

/// The device's upload staging directory: reserved (first component, ASCII case-insensitive),
/// hidden from LIST of `/`.
pub const STAGING_DIR: &str = "/m80tmp";

/// True if `name` (one component of `/`) is the staging directory's name.
pub fn is_staging_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(&STAGING_DIR[1..])
}

/// Validates a device path with the device's rules (see [`PathError`]). `/` (the root) is valid;
/// a trailing `/` is not. Text that is not UTF-8 never gets here (a `&str`, a CBOR text string).
pub fn validate_path(path: &str) -> Result<(), PathError> {
    if !path.starts_with('/') {
        return Err(PathError::NotAbsolute);
    }
    if path.len() > MAX_PATH_LEN {
        return Err(PathError::TooLong);
    }
    if path == "/" {
        return Ok(());
    }
    // component by component, character by character, in the device's order (same first error)
    for comp in path[1..].split('/') {
        match comp {
            "" | "." => return Err(PathError::BadComponent),
            ".." => return Err(PathError::DotDot),
            _ => {}
        }
        let mut units = 0usize;
        for c in comp.chars() {
            if c < ' ' || ('\u{7f}'..='\u{9f}').contains(&c) {
                return Err(PathError::Control);
            }
            if matches!(c, '\\' | '*' | ':' | '<' | '>' | '|' | '"' | '?') {
                return Err(PathError::BadChar);
            }
            units += c.len_utf16();
        }
        if comp.ends_with(['.', ' ']) {
            return Err(PathError::Trailing);
        }
        if units > 255 {
            return Err(PathError::TooLong);
        }
    }
    if path[1..].split('/').next().is_some_and(is_staging_name) {
        return Err(PathError::Reserved);
    }
    Ok(())
}

/// Splits `/a/b/c` into components `["a", "b", "c"]` (empty for the root). Assumes a valid path.
pub fn components(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|c| !c.is_empty())
}

/// Parent of a valid path (`/a/b` → `/a`, `/a` → `/`, `/` → `None`).
pub fn parent(path: &str) -> Option<&str> {
    if path == "/" {
        return None;
    }
    match path.rfind('/') {
        Some(0) => Some("/"),
        Some(i) => Some(&path[..i]),
        None => None,
    }
}

cbor_map! {
    /// STAT request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Stat {
        /// Device path.
        pub path: String,
    }
}

cbor_map! {
    /// STAT response.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct StatRsp {
        /// Size in bytes (0 for directories).
        pub size: u64,
        /// True for directories.
        pub dir: bool,
        /// Modification time, Unix seconds: the FAT timestamp (local time) read in the device's
        /// time zone (the last TIME_SET's); 0 = no timestamp.
        pub mtime: u64,
    }
}

request!(Stat, FILES, method::STAT, StatRsp);

cbor_map! {
    /// LIST request. `after` continues a previous page after the given name.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct List {
        /// Directory path.
        pub path: String,
        /// Resume after this entry name.
        pub after: Option<String>,
    }
}

cbor_map! {
    /// One LIST entry.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Entry {
        /// File name (no path).
        pub name: String,
        /// Size in bytes.
        pub size: u64,
        /// True for directories.
        pub dir: bool,
        /// Modification time, Unix seconds, as in [`StatRsp::mtime`]; absent when the device has
        /// none (or does not report it).
        pub mtime: Option<u64>,
    }
}

cbor_map! {
    /// LIST response.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ListRsp {
        /// Entries in this page.
        pub entries: Vec<Entry>,
        /// More entries follow; ask again with `after` = last name.
        pub more: bool,
    }
}

request!(List, FILES, method::LIST, ListRsp);

cbor_map! {
    /// WRITE_BEGIN request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct WriteBegin {
        /// Destination path.
        pub path: String,
        /// Total size in bytes.
        pub size: u64,
        /// SHA-256 of the complete file.
        pub sha256: [u8; 32],
    }
}

cbor_map! {
    /// WRITE_BEGIN response.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WriteBeginRsp {
        /// Transfer id for the following chunks.
        pub xfer: u32,
        /// Maximum data bytes per WRITE_CHUNK.
        pub chunk: u32,
    }
}

request!(WriteBegin, FILES, method::WRITE_BEGIN, WriteBeginRsp);

cbor_map! {
    /// WRITE_CHUNK request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct WriteChunk {
        /// Transfer id.
        pub xfer: u32,
        /// Offset of `data` in the file.
        pub off: u64,
        /// Chunk data (≤ `chunk` bytes).
        pub data: Bytes,
    }
}

cbor_map! {
    /// WRITE_CHUNK response.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WriteChunkRsp {
        /// Offset the device expects next (lets the host resynchronise).
        pub next: u64,
    }
}

request!(WriteChunk, FILES, method::WRITE_CHUNK, WriteChunkRsp);

cbor_map! {
    /// ERR payload of a WRITE_CHUNK (v1 clarifications): the usual `{code, msg}`, plus `next`, the
    /// offset the device expects, when the chunk was refused for a wrong offset (ERR 2). Devices
    /// predating the clarification omit `next`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct WriteChunkErr {
        /// Error code.
        pub code: u32,
        /// Message (may be absent).
        pub msg: Option<String>,
        /// Offset the device expects next.
        pub next: Option<u64>,
    }
}

cbor_map! {
    /// WRITE_END request.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WriteEnd {
        /// Transfer id.
        pub xfer: u32,
    }
}

request!(WriteEnd, FILES, method::WRITE_END, Ack);

cbor_map! {
    /// READ request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Read {
        /// File path.
        pub path: String,
        /// Start offset.
        pub off: u64,
        /// Maximum bytes to return.
        pub len: u32,
    }
}

cbor_map! {
    /// READ response.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ReadRsp {
        /// Data read.
        pub data: Bytes,
        /// True if the end of file was reached.
        pub eof: bool,
    }
}

request!(Read, FILES, method::READ, ReadRsp);

cbor_map! {
    /// DELETE request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Delete {
        /// Path to delete.
        pub path: String,
        /// Delete directories recursively.
        pub recursive: Option<bool>,
    }
}

request!(Delete, FILES, method::DELETE, Ack);

cbor_map! {
    /// MKDIR request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Mkdir {
        /// Directory to create.
        pub path: String,
    }
}

request!(Mkdir, FILES, method::MKDIR, Ack);

cbor_map! {
    /// RENAME request: move the file or directory `from` to `to` (any directory, also across
    /// directories), keeping its timestamp; never replaces anything. The device's checks and their
    /// errors, in order: [`rename`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Rename {
        /// The path moved.
        pub from: String,
        /// Its new path.
        pub to: String,
    }
}

request!(Rename, FILES, method::RENAME, Ack);

/// RENAME's error messages (`docs/contracts/gaps1/README.md` "Row 24"; the path rules' own texts
/// follow `from: ` / `to: `, and a reserved path is ERR 5 [`PathError::Reserved`]'s text).
pub mod rename {
    /// ERR 2: `from` is missing or not text.
    pub const FROM_REQUIRED: &str = "from: text required";
    /// ERR 2: `to` is missing or not text.
    pub const TO_REQUIRED: &str = "to: text required";
    /// ERR 5: `from` or `to` is `/`.
    pub const ROOT: &str = "cannot rename the root";
    /// ERR 2: `to` is inside `from`.
    pub const INSIDE: &str = "to: inside from";
    /// ERR 4: `from` does not exist.
    pub const NOT_FOUND: &str = "not found";
    /// ERR 4: `to`'s parent does not exist.
    pub const NO_PARENT: &str = "parent directory does not exist";
    /// ERR 2: `to`'s parent is a file.
    pub const PARENT_NOT_DIR: &str = "to: parent is not a directory";
    /// ERR 2: something exists at `to` (names compare as FAT compares them).
    pub const EXISTS: &str = "to: already exists";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::{Message, PayloadError};
    use crate::Value;
    use alloc::vec;

    #[test]
    fn path_validation() {
        assert!(validate_path("/").is_ok());
        assert!(validate_path("/plugins/clock/manifest.json").is_ok());
        assert_eq!(validate_path("plugins"), Err(PathError::NotAbsolute));
        assert_eq!(validate_path("/a/../b"), Err(PathError::DotDot));
        assert_eq!(validate_path("/a//b"), Err(PathError::BadComponent));
        assert_eq!(validate_path("/a/"), Err(PathError::BadComponent));
        assert_eq!(validate_path("/a/./b"), Err(PathError::BadComponent));
        assert_eq!(validate_path("/a\\b"), Err(PathError::BadChar));
        let long = alloc::format!("/{}", "x".repeat(300));
        assert_eq!(validate_path(&long), Err(PathError::TooLong));
    }

    #[test]
    fn parent_and_components() {
        assert_eq!(parent("/a/b"), Some("/a"));
        assert_eq!(parent("/a"), Some("/"));
        assert_eq!(parent("/"), None);
        assert_eq!(components("/a/b").collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(components("/").count(), 0);
    }

    #[test]
    fn sha256_must_be_32_bytes() {
        let v = Value::Map(vec![
            (Value::text("path"), Value::text("/x")),
            (Value::text("size"), Value::from(1u64)),
            (Value::text("sha256"), Value::Bytes(vec![0; 31])),
        ]);
        assert!(matches!(
            WriteBegin::from_value(&v),
            Err(PayloadError::Invalid { key: "sha256", .. })
        ));
    }

    #[test]
    fn write_chunk_err_next_is_optional() {
        use crate::msg::{ErrPayload, ErrorCode};
        let plain = ErrPayload::new(ErrorCode::BadPayload, "unexpected offset").encode();
        let e = WriteChunkErr::decode(&plain).unwrap();
        assert_eq!((e.code, e.next), (2, None));
        let with_next = WriteChunkErr {
            code: 2,
            msg: Some("unexpected offset 0, next is 4096".into()),
            next: Some(4096),
        };
        let bytes = with_next.encode();
        assert_eq!(WriteChunkErr::decode(&bytes).unwrap(), with_next);
        // still a valid ERR payload for decoders that only know {code, msg}
        let generic = ErrPayload::decode(&bytes).unwrap();
        assert_eq!(generic.code, ErrorCode::BadPayload);
    }

    #[test]
    fn rename_encodes_canonically() {
        let r = Rename {
            from: "/pictures/desk.jpg".into(),
            to: "/wallpapers/desk.jpg".into(),
        };
        let b = r.encode();
        // canonical: "to" (2 bytes) before "from" (4 bytes)
        assert_eq!(&b[..4], &[0xa2, 0x62, b't', b'o']);
        assert_eq!(Rename::decode(&b).unwrap(), r);
        assert!(Rename::decode(&Value::Map(vec![(Value::text("from"), Value::text("/a"))]).to_canonical()).is_err());
    }

    #[test]
    fn list_round_trip() {
        let r = ListRsp {
            entries: vec![Entry {
                name: "a.txt".into(),
                size: 3,
                dir: false,
                mtime: Some(1_794_528_617),
            }],
            more: true,
        };
        assert_eq!(ListRsp::decode(&r.encode()).unwrap(), r);
    }
}
