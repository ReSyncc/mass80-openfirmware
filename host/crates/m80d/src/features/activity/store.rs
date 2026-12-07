//! The history on disk: `<data dir>/activity.json` (`docs/contracts/gaps1/README.md` "Row 4", "Bounds"),
//! `{"v": 1, "next_id": uint, "entries": [Entry, oldest first]}`, replaced atomically (a temporary file in the
//! same directory, renamed into place). A missing, unreadable or malformed file is an empty history (the
//! caller logs it once); it is replaced at the next write.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;

use m80_ipc::api::activity::Entry;
use serde::{Deserialize, Serialize};

use super::seam::{apply_bounds, checked_data, checked_detail, checked_title, History};

/// The file's name in the data directory.
pub const FILE_NAME: &str = "activity.json";
/// The format version.
pub const VERSION: u32 = 1;
/// A larger file is not read (the bounds keep it under 300 KiB).
const MAX_READ: u64 = 1024 * 1024;

#[derive(Serialize)]
struct FileRef<'a> {
    v: u32,
    next_id: u64,
    entries: &'a VecDeque<Entry>,
}

#[derive(Deserialize)]
struct FileOwned {
    v: u32,
    next_id: u64,
    entries: Vec<Entry>,
}

/// The file's content for `next_id` and `entries` (oldest first).
pub fn encode(next_id: u64, entries: &VecDeque<Entry>) -> Vec<u8> {
    serde_json::to_vec(&FileRef {
        v: VERSION,
        next_id,
        entries,
    })
    .unwrap_or_default()
}

/// What [`load`] found.
#[derive(Debug)]
pub(crate) enum Loaded {
    /// The history in the file, within the bounds; `dirty` when the bounds dropped something (the file is
    /// then due).
    Read(History),
    /// No file: an empty history.
    Missing,
    /// The file could not be read or is not a history: an empty history; the reason, for the log.
    Unusable(String),
}

/// Reads the history at `path`, applying the bounds at `now_ms`.
pub(crate) fn load(path: &Path, now_ms: u64) -> Loaded {
    let bytes = match std::fs::File::open(path) {
        Ok(f) => {
            let mut buf = Vec::new();
            match f.take(MAX_READ + 1).read_to_end(&mut buf) {
                Ok(_) if buf.len() as u64 > MAX_READ => {
                    return Loaded::Unusable(format!("larger than {MAX_READ} bytes"))
                }
                Ok(_) => buf,
                Err(e) => return Loaded::Unusable(e.to_string()),
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
        Err(e) => return Loaded::Unusable(e.to_string()),
    };
    match parse(&bytes, now_ms) {
        Ok(h) => Loaded::Read(h),
        Err(e) => Loaded::Unusable(e),
    }
}

/// A file's content as a history: entries in id order (a repeated id keeps its first entry), each within the
/// entry limits, then the bounds at `now_ms`; `next_id` above every id kept.
fn parse(bytes: &[u8], now_ms: u64) -> Result<History, String> {
    let f: FileOwned = serde_json::from_slice(bytes).map_err(|e| format!("not a history: {e}"))?;
    if f.v != VERSION {
        return Err(format!("version {} (this service reads {VERSION})", f.v));
    }
    let mut entries = f.entries;
    entries.sort_by_key(|e| e.id);
    entries.dedup_by_key(|e| e.id);
    let max_id = entries.last().map_or(0, |e| e.id);
    let mut entries: VecDeque<Entry> = entries
        .into_iter()
        .map(|e| Entry {
            title: checked_title(e.title, &e.kind),
            detail: checked_detail(e.detail),
            data: checked_data(e.data),
            ..e
        })
        .collect();
    let dropped = apply_bounds(&mut entries, now_ms);
    Ok(History {
        next_id: f.next_id.max(max_id.saturating_add(1)).max(1),
        entries,
        dirty: dropped,
    })
}

/// Replaces the file at `path` with `data` atomically: a temporary file next to it, renamed into place
/// (nothing is left behind on failure). Creates the directory.
pub fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.m80tmp"));
    std::fs::write(&tmp, data)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DAY: u64 = 24 * 3600 * 1000;

    fn e(id: u64, t_ms: u64) -> Entry {
        Entry {
            id,
            t_ms,
            kind: "link".into(),
            title: format!("e{id}"),
            detail: String::new(),
            data: Some(json!({"event": "linked"})),
        }
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join(FILE_NAME);
        let entries: VecDeque<Entry> = [e(3, 50 * DAY), e(4, 51 * DAY)].into_iter().collect();
        write(&path, &encode(5, &entries)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!((v["v"].clone(), v["next_id"].clone()), (json!(1), json!(5)));
        assert_eq!(v["entries"][0]["id"], json!(3), "oldest first");
        assert!(!dir.path().join("sub").join(".activity.json.m80tmp").exists());
        match load(&path, 52 * DAY) {
            Loaded::Read(h) => {
                assert_eq!(h.next_id, 5);
                assert_eq!(h.entries, entries);
                assert!(!h.dirty);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn missing_unreadable_and_malformed_files_are_empty_histories() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        assert!(matches!(load(&path, 0), Loaded::Missing));
        for bad in [
            &b"not json"[..],
            br#"{"v": 2, "next_id": 1, "entries": []}"#,
            br#"{"v": 1, "entries": []}"#,
            br#"{"v": 1, "next_id": 3, "entries": [{"id": 1}]}"#,
            br#"[]"#,
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(
                matches!(load(&path, 0), Loaded::Unusable(_)),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap(); // a directory where the file should be
        assert!(matches!(load(&path, 0), Loaded::Unusable(_)));
    }

    #[test]
    fn loading_applies_the_bounds_and_keeps_ids_increasing() {
        let now = 100 * DAY;
        // out of order, a repeated id, one too old, next_id lower than the ids
        let mut entries: Vec<Entry> = vec![e(9, now), e(2, now - 31 * DAY), e(5, now), e(5, now)];
        entries[0].title = "t".repeat(100);
        let bytes = serde_json::to_vec(&json!({"v": 1, "next_id": 3, "entries": entries})).unwrap();
        let h = parse(&bytes, now).unwrap();
        assert_eq!(h.entries.iter().map(|e| e.id).collect::<Vec<_>>(), [5, 9]);
        assert_eq!(h.next_id, 10);
        assert!(h.dirty, "the old entry was dropped: the file is due");
        assert_eq!(h.entries[1].title.len(), 64);
        // 250 recent entries: the newest 200
        let many: Vec<Entry> = (1..=250).map(|i| e(i, now)).collect();
        let bytes = serde_json::to_vec(&json!({"v": 1, "next_id": 251, "entries": many})).unwrap();
        let h = parse(&bytes, now).unwrap();
        assert_eq!((h.entries.len(), h.entries[0].id, h.next_id), (200, 51, 251));
    }
}
