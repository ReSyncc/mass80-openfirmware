//! The feature's files under `<data dir>/fw/` (`docs/contracts/fw-update/ipc.md` §4): the journal (`journal.json`),
//! the keyboard records (`keyboards/<device_id>.json`) and the image store (`images/<sha256>.bin` and `.json`).
//! Every write is atomic: a temporary file, `fsync`, rename, `fsync` of the directory. Blocking; the feature calls
//! it on the blocking pool. Nothing outside `fw/` is read or written here.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use m80_flash::image::{self, CheckedImage, Manifest};
use m80_ipc::api::fw::{Installed, Outcome, Route, SourceKind};
use serde::{Deserialize, Serialize};

/// The journal's stages (README "The job"; `fixtures/constants.json` `journal_stages`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JStage {
    Preparing,
    Entering,
    Catch,
    Connecting,
    Checked,
    Writing,
    Verifying,
    Written,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JTarget {
    pub sha256: String,
    pub version: String,
    pub build: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JPrevious {
    pub sha256: String,
    pub version: String,
    pub build: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JStageAt {
    pub stage: JStage,
    pub at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JResult {
    pub outcome: Outcome,
    pub code: u8,
    pub kind: String,
    pub at_ms: u64,
}

/// `fw/journal.json`: the latest job (ipc.md §4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    pub v: u32,
    pub job_id: u64,
    pub dry_run: bool,
    pub device_id: String,
    pub from: Option<Installed>,
    pub source: SourceKind,
    pub target: JTarget,
    pub previous: Option<JPrevious>,
    pub route: Option<Route>,
    pub stage: JStage,
    pub stages: Vec<JStageAt>,
    pub result: Option<JResult>,
    pub resolved: bool,
}

impl Journal {
    /// Moves to `stage` at `at_ms` (and lists it among the stages passed).
    pub fn enter(&mut self, stage: JStage, at_ms: u64) {
        self.stage = stage;
        self.stages.push(JStageAt { stage, at_ms });
    }

    /// When the job started (its first stage).
    pub fn started_ms(&self) -> u64 {
        self.stages.first().map_or(0, |s| s.at_ms)
    }

    /// Something is pending: no result, or a result that is not resolved (README "When a journal is resolved").
    pub fn pending(&self) -> bool {
        !self.resolved
    }
}

/// The chip facts of a keyboard record (after a session with its ROM downloader).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChipRecord {
    pub revision: u16,
    pub flash_size: u32,
    pub security_flags: u32,
    pub boot_region_sha256: String,
    pub recorded_ms: u64,
}

/// `fw/keyboards/<device_id>.json` (ipc.md §4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardRecord {
    pub v: u32,
    pub device_id: String,
    pub first_seen_ms: u64,
    pub last_linked_ms: u64,
    pub fw_ver: Option<String>,
    pub build: Option<String>,
    pub chip: Option<ChipRecord>,
    pub previous_sha256: Option<String>,
    pub target_sha256: Option<String>,
}

impl KeyboardRecord {
    pub fn new(device_id: &str, now_ms: u64) -> KeyboardRecord {
        KeyboardRecord {
            v: 1,
            device_id: device_id.to_string(),
            first_seen_ms: now_ms,
            last_linked_ms: now_ms,
            fw_ver: None,
            build: None,
            chip: None,
            previous_sha256: None,
            target_sha256: None,
        }
    }
}

/// What reading the journal found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalRead {
    None,
    Ok(Box<Journal>),
    /// Unreadable: kept as this file (`journal.bad-<ms>.json`), counts as none.
    Bad(PathBuf),
}

/// `<data dir>/fw/`.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

static TMP: AtomicU64 = AtomicU64::new(0);

/// Writes `bytes` to `path` atomically: a temporary file next to it, `fsync`, rename, `fsync` of the directory.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent directory"))?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        TMP.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        // the rename itself is durable once the directory is synced (not possible on Windows: a no-op there)
        #[cfg(unix)]
        std::fs::File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn json<T: Serialize>(v: &T) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(v).unwrap_or_default();
    b.push(b'\n');
    b
}

/// A device id or SHA-256 used in a file name: lower-case hex only (nothing else names a file here).
fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store { dir }
    }

    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn journal_path(&self) -> PathBuf {
        self.dir.join("journal.json")
    }

    fn keyboards_dir(&self) -> PathBuf {
        self.dir.join("keyboards")
    }

    fn images_dir(&self) -> PathBuf {
        self.dir.join("images")
    }

    /// `images/<sha256>.bin` and `.json`.
    pub fn image_paths(&self, sha256: &str) -> (PathBuf, PathBuf) {
        let d = self.images_dir();
        (d.join(format!("{sha256}.bin")), d.join(format!("{sha256}.json")))
    }

    /// The journal; an unreadable one is renamed `journal.bad-<now_ms>.json` (logged; no recovery is guessed).
    pub fn read_journal(&self, now_ms: u64) -> JournalRead {
        let p = self.journal_path();
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return JournalRead::None,
            Err(e) => {
                tracing::warn!(path = %p.display(), error = %e, "fw: the journal cannot be read");
                return self.set_aside(&p, now_ms);
            }
        };
        match serde_json::from_str::<Journal>(&text) {
            Ok(j) if j.v == 1 => JournalRead::Ok(Box::new(j)),
            Ok(j) => {
                tracing::warn!(v = j.v, "fw: a journal of another version");
                self.set_aside(&p, now_ms)
            }
            Err(e) => {
                tracing::warn!(path = %p.display(), error = %e, "fw: the journal is not readable; kept aside");
                self.set_aside(&p, now_ms)
            }
        }
    }

    fn set_aside(&self, p: &Path, now_ms: u64) -> JournalRead {
        let bad = self.dir.join(format!("journal.bad-{now_ms}.json"));
        match std::fs::rename(p, &bad) {
            Ok(()) => {
                tracing::warn!(kept = %bad.display(), "fw: the unreadable journal was set aside");
                JournalRead::Bad(bad)
            }
            Err(e) => {
                tracing::warn!(error = %e, "fw: the unreadable journal could not be set aside");
                JournalRead::None
            }
        }
    }

    pub fn write_journal(&self, j: &Journal) -> std::io::Result<()> {
        write_atomic(&self.journal_path(), &json(j))
    }

    /// Every readable keyboard record (one that does not read is logged and skipped).
    pub fn read_records(&self) -> BTreeMap<String, KeyboardRecord> {
        let mut out = BTreeMap::new();
        let Ok(rd) = std::fs::read_dir(self.keyboards_dir()) else {
            return out;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "json") {
                continue;
            }
            match std::fs::read_to_string(&p).map(|t| serde_json::from_str::<KeyboardRecord>(&t)) {
                Ok(Ok(r)) if safe_name(&r.device_id) => {
                    out.insert(r.device_id.clone(), r);
                }
                Ok(Ok(_)) | Ok(Err(_)) | Err(_) => {
                    tracing::warn!(path = %p.display(), "fw: a keyboard record that cannot be read is ignored")
                }
            }
        }
        out
    }

    pub fn write_record(&self, r: &KeyboardRecord) -> std::io::Result<()> {
        if !safe_name(&r.device_id) {
            return Err(std::io::Error::other("not a device id"));
        }
        write_atomic(&self.keyboards_dir().join(format!("{}.json", r.device_id)), &json(r))
    }

    /// Copies an accepted image and its manifest into the store (README "Where images come from": before the
    /// keyboard is touched). Returns its SHA-256.
    pub fn put(&self, img: &CheckedImage) -> std::io::Result<String> {
        let sha = hex(&img.sha256());
        let (bin, man) = self.image_paths(&sha);
        let fresh = std::fs::read(&bin).ok().is_none_or(|b| b != img.bytes());
        if fresh {
            write_atomic(&bin, img.bytes())?;
        }
        write_atomic(&man, &json(img.manifest()))?;
        Ok(sha)
    }

    /// Every stored manifest, by SHA-256.
    pub fn manifests(&self) -> BTreeMap<String, Manifest> {
        let mut out = BTreeMap::new();
        let Ok(rd) = std::fs::read_dir(self.images_dir()) else {
            return out;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if p.extension().is_some_and(|x| x == "json") && safe_name(stem) {
                if let Some(m) = image::read_manifest_file(&p) {
                    out.insert(stem.to_string(), m);
                }
            }
        }
        out
    }

    /// A stored image, checked again (I1–I8) before use (ipc.md §4); `Ok(None)` when it is not in the store.
    #[cfg(test)]
    pub fn load(
        &self,
        sha256: &str,
        proto: u32,
    ) -> Result<Option<CheckedImage>, Vec<m80_flash::Refusal>> {
        if !safe_name(sha256) {
            return Ok(None);
        }
        let (bin, man) = self.image_paths(sha256);
        if !bin.exists() {
            return Ok(None);
        }
        let bytes = image::read_image_file(&bin).map_err(|r| vec![r])?;
        image::check_image(bytes, image::read_manifest_file(&man).as_ref(), proto).map(Some)
    }

    /// Removes every stored image but `keep` (README: "the store keeps, per keyboard, its last target and previous
    /// image and nothing else", and the journal's target while it is not resolved).
    pub fn retain(&self, keep: &BTreeSet<String>) {
        let Ok(rd) = std::fs::read_dir(self.images_dir()) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let ours = p.extension().is_some_and(|x| x == "bin" || x == "json") && safe_name(stem);
            if ours && !keep.contains(stem) {
                if let Err(err) = std::fs::remove_file(&p) {
                    tracing::warn!(path = %p.display(), error = %err, "fw: a stored image could not be removed");
                } else {
                    tracing::debug!(path = %p.display(), "fw: removed a stored image no record keeps");
                }
            }
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture(name: &str) -> Value {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/fw-update/fixtures")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
    }

    /// Every `journal_*.json` and `keyboard_record.json` reads into these types and writes back the same.
    #[test]
    fn the_contracts_files_round_trip() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/fw-update/fixtures");
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("journal_") {
                let v = fixture(&name);
                let j: Journal = serde_json::from_value(v.clone()).unwrap();
                assert_eq!(serde_json::to_value(&j).unwrap(), v, "{name}");
                n += 1;
            }
        }
        assert_eq!(n, 12);
        let v = fixture("keyboard_record.json");
        let r: KeyboardRecord = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(serde_json::to_value(&r).unwrap(), v);
    }

    #[test]
    fn writes_are_atomic_and_reads_survive_a_bad_journal() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::new(d.path().join("fw"));
        assert_eq!(s.read_journal(1), JournalRead::None);
        let j: Journal = serde_json::from_value(fixture("journal_writing.json")).unwrap();
        s.write_journal(&j).unwrap();
        assert_eq!(s.read_journal(1), JournalRead::Ok(Box::new(j)));
        // no temporary file is left behind
        let names: Vec<String> = std::fs::read_dir(s.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["journal.json"]);
        std::fs::write(s.journal_path(), "{\"v\": 1, \"job_id\": 7, \"stage\": \"wri").unwrap();
        match s.read_journal(1794737400000) {
            JournalRead::Bad(p) => {
                assert!(p.ends_with("journal.bad-1794737400000.json"), "{}", p.display());
                assert!(p.exists());
            }
            other => panic!("{other:?}"),
        }
        assert!(!s.journal_path().exists());
        assert_eq!(s.read_journal(2), JournalRead::None);
    }

    #[test]
    fn records_and_retention() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::new(d.path().join("fw"));
        let mut r = KeyboardRecord::new("a1b2c3d4e5f6", 5);
        r.fw_ver = Some("0.2.0".into());
        s.write_record(&r).unwrap();
        assert!(s.write_record(&KeyboardRecord::new("../x", 1)).is_err());
        assert_eq!(s.read_records().get("a1b2c3d4e5f6"), Some(&r));
        let img = m80_flash::fake::app_image("m80fw", "0.3.0", [0x1a; 32]);
        let m = m80_flash::fake::manifest(&img);
        let checked = image::check_image(img, Some(&m), 1).unwrap();
        let sha = s.put(&checked).unwrap();
        assert!(s.load(&sha, 1).unwrap().is_some());
        assert_eq!(s.manifests().len(), 1);
        s.retain(&BTreeSet::from([sha.clone()]));
        assert!(s.load(&sha, 1).unwrap().is_some());
        s.retain(&BTreeSet::new());
        assert!(s.load(&sha, 1).unwrap().is_none());
        assert!(s.manifests().is_empty());
    }
}
