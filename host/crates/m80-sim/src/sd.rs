//! The simulated SD card: the files channel, backed by a host directory.
//!
//! Uploads are staged in `<root>/m80tmp/` (the firmware's staging directory,
//! [`STAGING_DIR`](m80_proto::chan::files::STAGING_DIR)) and
//! atomically renamed into place by WRITE_END after the SHA-256 matches, as PROTOCOL.md requires.
//! As on the device, the staging directory is hidden from LIST of `/` and any path in it is
//! refused with ERR 5; every other invalid path is ERR 2 (the device's rules, [`validate_path`]).
//!
//! v1 clarifications implemented here: MKDIR creates missing parents and succeeds if the directory
//! exists; WRITE_CHUNK with an unexpected `off` → ERR 2 (the transfer stays open, the next valid
//! chunk's response reports `next`); WRITE_END with a hash mismatch, or before every byte arrived
//! (how a host cancels an upload), → ERR 7 `"hash mismatch"` and the partial file is deleted; an unfinished transfer is discarded after 60 s of inactivity
//! ([`XFER_IDLE_TIMEOUT`]) or on HELLO ([`SdCard::abort_all`]). Sizes are bytes.
//!
//! RENAME (`docs/contracts/gaps1/README.md` "Row 24") runs the device's checks in its order
//! ([`plan_rename`]); names compare as FAT compares them, case-insensitively (Unicode lower case),
//! by reading the directories rather than asking the host file system, so a case-sensitive host
//! file system answers as a case-insensitive one does; a change of case only renames.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use m80_proto::chan::files::{
    components, is_staging_name, parent, rename as rn, validate_path, Delete, Entry, List, ListRsp,
    Mkdir, PathError, Read as ReadReq, ReadRsp, Rename as RenameReq, Stat, StatRsp, WriteBegin,
    WriteBeginRsp, WriteChunk, WriteChunkRsp, WriteEnd,
};
use m80_proto::msg::{Ack, Bytes, ErrorCode, Message};
use m80_proto::{Frame, Value};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

/// A device-side error reply: code, message and extra unsigned keys of the ERR payload (e.g.
/// `next` of a WRITE_CHUNK at a wrong offset).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevErr(pub ErrorCode, pub String, pub Vec<(&'static str, u64)>);

impl DevErr {
    pub(crate) fn new(code: ErrorCode, msg: impl Into<String>) -> Self {
        DevErr(code, msg.into(), Vec::new())
    }

    /// Adds `key: v` to the ERR payload.
    pub(crate) fn with(mut self, key: &'static str, v: u64) -> Self {
        self.2.push((key, v));
        self
    }

    /// The ERR payload `{code, msg, ...extra}`.
    pub fn encode(&self) -> Vec<u8> {
        let mut m = vec![
            (Value::text("code"), Value::from(u64::from(self.0.code()))),
            (Value::text("msg"), Value::text(&self.1)),
        ];
        m.extend(
            self.2
                .iter()
                .map(|(k, v)| (Value::text(*k), Value::from(*v))),
        );
        Value::Map(m).to_canonical()
    }
}

/// Encoded RSP payload or ERR.
pub type Reply = Result<Vec<u8>, DevErr>;

/// The staging directory's name under the card root (`/m80tmp`, as on the device).
const STAGING: &str = "m80tmp";
/// Maximum concurrent uploads.
pub const MAX_XFERS: usize = 4;
/// An upload without any WRITE_* request for this long is discarded.
pub const XFER_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// Modification time in Unix seconds, 0 if unknown (the device's "no timestamp").
fn mtime_of(m: &fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn io_err(e: io::Error) -> DevErr {
    let code = match e.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        io::ErrorKind::PermissionDenied => ErrorCode::Denied,
        io::ErrorKind::StorageFull => ErrorCode::NoSpace,
        _ => ErrorCode::Internal,
    };
    DevErr::new(code, e.to_string())
}

struct Xfer {
    path: String,
    size: u64,
    sha256: [u8; 32],
    written: u64,
    chunk: u32,
    file: File,
    staged: PathBuf,
    hasher: Sha256,
    last_activity: Instant,
}

/// The SD card model.
pub struct SdCard {
    root: PathBuf,
    xfers: HashMap<u32, Xfer>,
    next_xfer: u32,
    /// Entries per LIST page.
    pub list_page: usize,
    /// Nominal capacity reported by INFO.
    pub total_bytes: u64,
    /// Forced chunk size (otherwise derived from the negotiated frame size).
    pub chunk_override: Option<u32>,
    /// Card missing / unmounted: every files request gets ERR 4.
    pub absent: bool,
    /// Keep unfinished uploads across HELLO (a device predating the v1 clarifications), so the
    /// host's resume-after-reconnect path can be exercised. Reboots still discard them.
    pub keep_xfers_on_hello: bool,
}

impl std::fmt::Debug for SdCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdCard")
            .field("root", &self.root)
            .field("open_xfers", &self.xfers.len())
            .finish()
    }
}

impl SdCard {
    /// Uses `root` as the card's root directory (created if missing).
    pub fn new(root: PathBuf, total_bytes: u64) -> io::Result<SdCard> {
        fs::create_dir_all(&root)?;
        let sd = SdCard {
            root,
            xfers: HashMap::new(),
            next_xfer: 1,
            list_page: 32,
            total_bytes,
            chunk_override: None,
            absent: false,
            keep_xfers_on_hello: false,
        };
        sd.clear_staging();
        Ok(sd)
    }

    /// Host directory backing the card.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Aborts all uploads (device restart / new session).
    pub fn abort_all(&mut self) {
        self.xfers.clear();
        self.clear_staging();
    }

    fn clear_staging(&self) {
        let _ = fs::remove_dir_all(self.root.join(STAGING));
    }

    /// Number of uploads in progress.
    pub fn open_xfers(&self) -> usize {
        self.xfers.len()
    }

    /// Uploads in progress as `(xfer, path, bytes written)`, by transfer id.
    pub fn xfer_offsets(&self) -> Vec<(u32, String, u64)> {
        let mut v: Vec<_> = self
            .xfers
            .iter()
            .map(|(id, x)| (*id, x.path.clone(), x.written))
            .collect();
        v.sort();
        v
    }

    /// Files in the upload staging area (the device's temporary files).
    pub fn staged_files(&self) -> usize {
        fs::read_dir(self.root.join(STAGING))
            .map(|rd| rd.flatten().count())
            .unwrap_or(0)
    }

    /// Discards uploads idle for longer than [`XFER_IDLE_TIMEOUT`] (and their staged data).
    /// Called before every files request, so expiry is observable exactly as on the device.
    pub fn expire_idle(&mut self) {
        let now = Instant::now();
        self.xfers.retain(|id, x| {
            let keep = now.duration_since(x.last_activity) < XFER_IDLE_TIMEOUT;
            if !keep {
                tracing::debug!(xfer = id, path = %x.path, "sim: idle upload discarded");
                let _ = fs::remove_file(&x.staged);
            }
            keep
        });
    }

    /// Maps a validated device path to the host path.
    pub fn host_path(&self, dev: &str) -> PathBuf {
        let mut p = self.root.clone();
        for c in m80_proto::chan::files::components(dev) {
            p.push(c);
        }
        p
    }

    fn checked(&self, dev: &str) -> Result<PathBuf, DevErr> {
        validate_path(dev).map_err(|e| match e {
            PathError::Reserved => DevErr::new(ErrorCode::Denied, e.to_string()),
            _ => DevErr::new(ErrorCode::BadPayload, e.to_string()),
        })?;
        Ok(self.host_path(dev))
    }

    /// Bytes used by files on the card (walks the tree).
    pub fn used_bytes(&self) -> u64 {
        fn walk(p: &Path) -> u64 {
            let Ok(rd) = fs::read_dir(p) else { return 0 };
            rd.flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => walk(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        }
        walk(&self.root)
    }

    /// Free bytes reported by INFO.
    pub fn free_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.used_bytes())
    }

    /// STAT.
    pub fn stat(&self, req: &Stat) -> Reply {
        let p = self.checked(&req.path)?;
        let m = fs::metadata(&p).map_err(io_err)?;
        Ok(StatRsp {
            size: if m.is_dir() { 0 } else { m.len() },
            dir: m.is_dir(),
            mtime: mtime_of(&m),
        }
        .encode())
    }

    /// LIST (sorted by name, paged).
    pub fn list(&self, req: &List) -> Reply {
        let p = self.checked(&req.path)?;
        let m = fs::metadata(&p).map_err(io_err)?;
        if !m.is_dir() {
            return Err(DevErr::new(ErrorCode::BadPayload, "not a directory"));
        }
        let mut entries: Vec<Entry> = fs::read_dir(&p)
            .map_err(io_err)?
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                if req.path == "/" && is_staging_name(&name) {
                    return None;
                }
                let m = e.metadata().ok()?;
                // like the device: LIST carries mtime when there is one
                Some(Entry {
                    name,
                    size: if m.is_dir() { 0 } else { m.len() },
                    dir: m.is_dir(),
                    mtime: Some(mtime_of(&m)).filter(|&t| t != 0),
                })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        if let Some(after) = &req.after {
            entries.retain(|e| e.name.as_str() > after.as_str());
        }
        let more = entries.len() > self.list_page;
        entries.truncate(self.list_page);
        Ok(ListRsp { entries, more }.encode())
    }

    /// WRITE_BEGIN. `max_frame` is the negotiated frame size (bounds the chunk size).
    pub fn write_begin(&mut self, req: &WriteBegin, max_frame: usize) -> Reply {
        let p = self.checked(&req.path)?;
        if req.path == "/" {
            return Err(DevErr::new(ErrorCode::BadPayload, "cannot write the root"));
        }
        let parent = p.parent().unwrap_or(&self.root);
        if !parent.is_dir() {
            return Err(DevErr::new(
                ErrorCode::NotFound,
                "parent directory does not exist",
            ));
        }
        if p.is_dir() {
            return Err(DevErr::new(ErrorCode::BadPayload, "path is a directory"));
        }
        if req.size > self.free_bytes() {
            return Err(DevErr::new(ErrorCode::NoSpace, "not enough space"));
        }
        if self.xfers.len() >= MAX_XFERS {
            return Err(DevErr::new(
                ErrorCode::Busy,
                "too many transfers in progress",
            ));
        }
        let xfer = self.next_xfer;
        self.next_xfer = self.next_xfer.wrapping_add(1).max(1);
        let staging = self.root.join(STAGING);
        fs::create_dir_all(&staging).map_err(io_err)?;
        let staged = staging.join(format!("xfer-{xfer}.part"));
        let file = File::create(&staged).map_err(io_err)?;
        // Leave room for the WRITE_CHUNK envelope (header, CRC, map keys, ints, bytes header).
        let room = Frame::max_payload(max_frame).saturating_sub(48) as u32;
        let chunk = self
            .chunk_override
            .unwrap_or(((room / 256) * 256).max(64))
            .min(room.max(1));
        self.xfers.insert(
            xfer,
            Xfer {
                path: req.path.clone(),
                size: req.size,
                sha256: req.sha256,
                written: 0,
                chunk,
                file,
                staged,
                hasher: Sha256::new(),
                last_activity: Instant::now(),
            },
        );
        Ok(WriteBeginRsp { xfer, chunk }.encode())
    }

    /// WRITE_CHUNK. Chunks must arrive in order: an unexpected `off` is answered with ERR 2 and
    /// the transfer stays open, so the host can resume from the last `next` it received (a retry
    /// with the same `seq` is answered from the link's duplicate cache before it gets here).
    pub fn write_chunk(&mut self, req: &WriteChunk, corrupt: bool) -> Reply {
        let x = self
            .xfers
            .get_mut(&req.xfer)
            .ok_or_else(|| DevErr::new(ErrorCode::NotFound, "unknown transfer"))?;
        x.last_activity = Instant::now();
        if req.data.len() as u64 > x.chunk as u64 {
            return Err(DevErr::new(
                ErrorCode::BadPayload,
                "chunk larger than negotiated",
            ));
        }
        if req.off != x.written {
            // v1 clarifications: the ERR 2 payload carries `next`, the offset expected.
            return Err(DevErr::new(
                ErrorCode::BadPayload,
                format!("unexpected offset {}, next is {}", req.off, x.written),
            )
            .with("next", x.written));
        }
        if x.written + req.data.len() as u64 > x.size {
            return Err(DevErr::new(
                ErrorCode::BadPayload,
                "data beyond declared size",
            ));
        }
        let mut data = req.data.0.clone();
        if corrupt && !data.is_empty() {
            data[0] ^= 0x01;
        }
        x.file.write_all(&data).map_err(io_err)?;
        x.hasher.update(&data);
        x.written += data.len() as u64;
        Ok(WriteChunkRsp { next: x.written }.encode())
    }

    /// WRITE_END: verify size + sha256, then atomically rename into place.
    pub fn write_end(&mut self, req: &WriteEnd) -> Reply {
        let x = self
            .xfers
            .remove(&req.xfer)
            .ok_or_else(|| DevErr::new(ErrorCode::NotFound, "unknown transfer"))?;
        let Xfer {
            path,
            size,
            sha256,
            written,
            file,
            staged,
            hasher,
            ..
        } = x;
        if written != size {
            // as the device: the hash cannot match (a host cancels an upload this way)
            tracing::debug!(written, size, "sim: WRITE_END of an incomplete upload");
            let _ = fs::remove_file(&staged);
            return Err(DevErr::new(ErrorCode::Internal, "hash mismatch"));
        }
        let digest: [u8; 32] = hasher.finalize().into();
        if digest != sha256 {
            drop(file);
            let _ = fs::remove_file(&staged);
            return Err(DevErr::new(ErrorCode::Internal, "hash mismatch"));
        }
        file.sync_all().map_err(io_err)?;
        drop(file);
        fs::rename(&staged, self.host_path(&path)).map_err(io_err)?;
        Ok(Ack {}.encode())
    }

    /// READ (bounded by the negotiated frame size).
    pub fn read(&self, req: &ReadReq, max_frame: usize) -> Reply {
        let p = self.checked(&req.path)?;
        let m = fs::metadata(&p).map_err(io_err)?;
        if m.is_dir() {
            return Err(DevErr::new(ErrorCode::BadPayload, "is a directory"));
        }
        let room = Frame::max_payload(max_frame).saturating_sub(32) as u64;
        let len = (req.len as u64).min(room);
        let mut f = File::open(&p).map_err(io_err)?;
        f.seek(SeekFrom::Start(req.off)).map_err(io_err)?;
        let mut data = Vec::new();
        f.take(len).read_to_end(&mut data).map_err(io_err)?;
        let eof = req.off + data.len() as u64 >= m.len();
        Ok(ReadRsp {
            data: Bytes(data),
            eof,
        }
        .encode())
    }

    /// DELETE.
    pub fn delete(&self, req: &Delete) -> Reply {
        let p = self.checked(&req.path)?;
        if req.path == "/" {
            return Err(DevErr::new(ErrorCode::Denied, "cannot delete the root"));
        }
        let m = fs::symlink_metadata(&p).map_err(io_err)?;
        if m.is_dir() {
            if req.recursive.unwrap_or(false) {
                fs::remove_dir_all(&p).map_err(io_err)?;
            } else if fs::read_dir(&p).map_err(io_err)?.next().is_some() {
                return Err(DevErr::new(ErrorCode::Denied, "directory not empty"));
            } else {
                fs::remove_dir(&p).map_err(io_err)?;
            }
        } else {
            fs::remove_file(&p).map_err(io_err)?;
        }
        Ok(Ack {}.encode())
    }

    /// MKDIR (creates parents; succeeds if the directory exists).
    pub fn mkdir(&self, req: &Mkdir) -> Reply {
        let p = self.checked(&req.path)?;
        if p.exists() && !p.is_dir() {
            return Err(DevErr::new(
                ErrorCode::BadPayload,
                "a file exists at that path",
            ));
        }
        fs::create_dir_all(&p).map_err(io_err)?;
        Ok(Ack {}.encode())
    }

    /// RENAME, from the raw payload (the device checks `from` and `to` are text itself): the checks
    /// of [`plan_rename`], then the move (which keeps the timestamp).
    pub fn rename(&self, payload: &[u8]) -> Reply {
        let v = match Value::decode_exact(payload) {
            Ok(v) if v.as_map().is_some() => v,
            // not a map: answered as every files method answers it (the typed decoder's message)
            _ => {
                let msg = RenameReq::decode(payload)
                    .err()
                    .map_or_else(|| "payload must be a map".to_owned(), |e| e.to_string());
                return Err(DevErr::new(ErrorCode::BadPayload, msg));
            }
        };
        let text = |k: &str, missing: &str| {
            v.get(k)
                .and_then(Value::as_text)
                .map(str::to_owned)
                .ok_or_else(|| DevErr::new(ErrorCode::BadPayload, missing))
        };
        let from = text("from", rn::FROM_REQUIRED)?;
        let to = text("to", rn::TO_REQUIRED)?;
        match plan_rename(&FsTree, &self.root, &from, &to)? {
            RenamePlan::Nothing => {}
            RenamePlan::Move { src, dst } => fs::rename(&src, &dst).map_err(io_err)?,
        }
        Ok(Ack {}.encode())
    }
}

// ---------------------------------------------------------------------------------------------
// RENAME

/// What [`plan_rename`] decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenamePlan {
    /// `to` names `from` itself, exactly: answered `{}`, nothing changes.
    Nothing,
    /// Move the host entry `src` to `dst`.
    Move {
        /// The entry `from` names.
        src: PathBuf,
        /// Where it goes.
        dst: PathBuf,
    },
}

/// The directories of a card, as RENAME reads them.
pub trait CardTree {
    /// The names in the host directory `dir` and whether each is a directory; `None` when `dir` is
    /// not a directory.
    fn entries(&self, dir: &Path) -> Option<Vec<(String, bool)>>;
}

/// The host file system.
#[derive(Debug, Clone, Copy)]
pub struct FsTree;

impl CardTree for FsTree {
    fn entries(&self, dir: &Path) -> Option<Vec<(String, bool)>> {
        let rd = fs::read_dir(dir).ok()?;
        Some(
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    Some((name, e.file_type().ok()?.is_dir()))
                })
                .collect(),
        )
    }
}

/// Names compare as FAT compares them: case-insensitively (Unicode lower case).
pub fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// The host entry a device path names, components matched as FAT matches them (an exact match
/// first); `Some((host path, is_dir))`, or `None` when it does not exist (a component missing, or
/// a file where a directory is needed).
pub fn resolve(tree: &dyn CardTree, root: &Path, dev: &str) -> Option<(PathBuf, bool)> {
    let mut at = (root.to_path_buf(), true);
    for c in components(dev) {
        if !at.1 {
            return None;
        }
        let list = tree.entries(&at.0)?;
        let hit = list
            .iter()
            .find(|(n, _)| n == c)
            .or_else(|| list.iter().find(|(n, _)| same_name(n, c)))?;
        at = (at.0.join(&hit.0), hit.1);
    }
    Some(at)
}

fn rule_err(key: &str, e: PathError) -> DevErr {
    match e {
        PathError::Reserved => DevErr::new(ErrorCode::Denied, e.to_string()),
        _ => DevErr::new(ErrorCode::BadPayload, format!("{key}: {e}")),
    }
}

/// RENAME's checks, in the contract's order (the first that fails is answered), against the card
/// at `root`:
///
/// 1. (`from` and `to` are text: checked by the caller);
/// 2. the path rules, `from` first: ERR 2 `<key>: <rule's text>`, ERR 5 `reserved path`;
/// 3. neither is `/`: ERR 5 `cannot rename the root`;
/// 4. `to` is not inside `from`: ERR 2 `to: inside from`;
/// 5. `from` exists: ERR 4 `not found`;
/// 6. `to` names `from` itself: equal → nothing; equal but for case → renamed;
/// 7. `to`'s parent exists (ERR 4 `parent directory does not exist`) and is a directory (ERR 2
///    `to: parent is not a directory`);
/// 8. nothing exists at `to`: ERR 2 `to: already exists`.
pub fn plan_rename(
    tree: &dyn CardTree,
    root: &Path,
    from: &str,
    to: &str,
) -> Result<RenamePlan, DevErr> {
    validate_path(from).map_err(|e| rule_err("from", e))?;
    validate_path(to).map_err(|e| rule_err("to", e))?;
    if from == "/" || to == "/" {
        return Err(DevErr::new(ErrorCode::Denied, rn::ROOT));
    }
    if to
        .to_lowercase()
        .starts_with(&format!("{}/", from.to_lowercase()))
    {
        return Err(DevErr::new(ErrorCode::BadPayload, rn::INSIDE));
    }
    let (src, _) =
        resolve(tree, root, from).ok_or_else(|| DevErr::new(ErrorCode::NotFound, rn::NOT_FOUND))?;
    let leaf = components(to).last().unwrap_or_default();
    if to == from {
        return Ok(RenamePlan::Nothing);
    }
    if same_name(to, from) {
        // a change of case only: the entry keeps its directory, the name takes `to`'s case
        let dst = src.with_file_name(leaf);
        return Ok(RenamePlan::Move { src, dst });
    }
    let to_parent = parent(to).unwrap_or("/");
    let parent_dir = match resolve(tree, root, to_parent) {
        None => return Err(DevErr::new(ErrorCode::NotFound, rn::NO_PARENT)),
        Some((_, false)) => return Err(DevErr::new(ErrorCode::BadPayload, rn::PARENT_NOT_DIR)),
        Some((p, true)) => p,
    };
    let taken = tree
        .entries(&parent_dir)
        .unwrap_or_default()
        .iter()
        .any(|(n, _)| same_name(n, leaf));
    if taken {
        return Err(DevErr::new(ErrorCode::BadPayload, rn::EXISTS));
    }
    Ok(RenamePlan::Move {
        src,
        dst: parent_dir.join(leaf),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use m80_proto::chan::files::ListRsp;

    fn sd() -> (tempfile::TempDir, SdCard) {
        let t = tempfile::tempdir().unwrap();
        let s = SdCard::new(t.path().to_path_buf(), 1 << 30).unwrap();
        (t, s)
    }

    fn sha(d: &[u8]) -> [u8; 32] {
        Sha256::digest(d).into()
    }

    fn upload(sd: &mut SdCard, path: &str, data: &[u8], corrupt: bool) -> Reply {
        let rsp = WriteBeginRsp::decode(&sd.write_begin(
            &WriteBegin {
                path: path.into(),
                size: data.len() as u64,
                sha256: sha(data),
            },
            4096,
        )?)
        .unwrap();
        let mut off = 0;
        for c in data.chunks(rsp.chunk as usize) {
            sd.write_chunk(
                &WriteChunk {
                    xfer: rsp.xfer,
                    off,
                    data: Bytes(c.to_vec()),
                },
                corrupt,
            )?;
            off += c.len() as u64;
        }
        sd.write_end(&WriteEnd { xfer: rsp.xfer })
    }

    #[test]
    fn upload_verifies_and_renames() {
        let (_t, mut sd) = sd();
        let data: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        upload(&mut sd, "/a.bin", &data, false).unwrap();
        assert_eq!(fs::read(sd.host_path("/a.bin")).unwrap(), data);
        assert_eq!(sd.open_xfers(), 0);
        let err = upload(&mut sd, "/b.bin", &data, true).unwrap_err();
        // v1 clarifications: hash mismatch is ERR 7 "hash mismatch" (was ERR 2 before).
        assert_eq!(err, DevErr::new(ErrorCode::Internal, "hash mismatch"));
        assert!(
            !sd.host_path("/b.bin").exists(),
            "no partial file after mismatch"
        );
    }

    #[test]
    fn chunk_resync_and_bounds() {
        let (_t, mut sd) = sd();
        let rsp = WriteBeginRsp::decode(
            &sd.write_begin(
                &WriteBegin {
                    path: "/x".into(),
                    size: 4,
                    sha256: sha(b"abcd"),
                },
                4096,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(rsp.chunk >= 1024 && rsp.chunk < 4096 - 9);
        let c = |off, d: &[u8]| WriteChunk {
            xfer: rsp.xfer,
            off,
            data: Bytes(d.to_vec()),
        };
        let next = |r: Reply| WriteChunkRsp::decode(&r.unwrap()).unwrap().next;
        let code = |r: Reply| r.unwrap_err().0;
        assert_eq!(next(sd.write_chunk(&c(0, b"ab"), false)), 2);
        // v1 clarifications: an unexpected offset is ERR 2 (it used to be answered with `next`);
        // the transfer survives and the next valid chunk reports `next` again.
        assert_eq!(
            code(sd.write_chunk(&c(0, b"ab"), false)),
            ErrorCode::BadPayload,
            "stale offset"
        );
        assert_eq!(
            code(sd.write_chunk(&c(3, b"d"), false)),
            ErrorCode::BadPayload,
            "gap"
        );
        // ... and its payload carries `next`
        let e = sd.write_chunk(&c(0, b"ab"), false).unwrap_err();
        let p = m80_proto::chan::files::WriteChunkErr::decode(&e.encode()).unwrap();
        assert_eq!((p.code, p.next), (2, Some(2)));
        assert!(sd.write_chunk(&c(2, b"cde"), false).is_err(), "beyond size");
        assert_eq!(next(sd.write_chunk(&c(2, b"cd"), false)), 4);
        sd.write_end(&WriteEnd { xfer: rsp.xfer }).unwrap();
        assert_eq!(fs::read(sd.host_path("/x")).unwrap(), b"abcd");
    }

    #[tokio::test(start_paused = true)]
    async fn idle_upload_is_discarded_after_60_s() {
        let (_t, mut sd) = sd();
        let begin = |sd: &mut SdCard, p: &str| {
            WriteBeginRsp::decode(
                &sd.write_begin(
                    &WriteBegin {
                        path: p.into(),
                        size: 4,
                        sha256: sha(b"abcd"),
                    },
                    4096,
                )
                .unwrap(),
            )
            .unwrap()
            .xfer
        };
        let a = begin(&mut sd, "/a");
        let b = begin(&mut sd, "/b");
        let chunk = |xfer, off, d: &[u8]| WriteChunk {
            xfer,
            off,
            data: Bytes(d.to_vec()),
        };
        tokio::time::sleep(Duration::from_secs(40)).await;
        sd.expire_idle();
        sd.write_chunk(&chunk(b, 0, b"ab"), false).unwrap(); // keeps /b alive
        tokio::time::sleep(Duration::from_secs(25)).await;
        sd.expire_idle();
        assert_eq!(sd.open_xfers(), 1, "only the idle transfer is gone");
        assert_eq!(
            sd.write_chunk(&chunk(a, 0, b"ab"), false).unwrap_err().0,
            ErrorCode::NotFound
        );
        sd.write_chunk(&chunk(b, 2, b"cd"), false).unwrap();
        sd.write_end(&WriteEnd { xfer: b }).unwrap();
        assert_eq!(fs::read(sd.host_path("/b")).unwrap(), b"abcd");
        assert!(!sd.host_path("/a").exists());
    }

    #[test]
    fn staging_is_the_firmware_directory() {
        assert_eq!(format!("/{STAGING}"), m80_proto::chan::files::STAGING_DIR);
    }

    #[test]
    fn incomplete_upload_fails() {
        let (_t, mut sd) = sd();
        let rsp = WriteBeginRsp::decode(
            &sd.write_begin(
                &WriteBegin {
                    path: "/x".into(),
                    size: 10,
                    sha256: [0; 32],
                },
                4096,
            )
            .unwrap(),
        )
        .unwrap();
        // the firmware's answer: ERR 7 "hash mismatch" (the transfer is gone, nothing staged)
        assert_eq!(
            sd.write_end(&WriteEnd { xfer: rsp.xfer }).unwrap_err(),
            DevErr::new(ErrorCode::Internal, "hash mismatch")
        );
        assert_eq!(sd.staged_files(), 0);
        assert!(!sd.host_path("/x").exists());
        assert_eq!(
            sd.write_end(&WriteEnd { xfer: rsp.xfer }).unwrap_err().0,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn mkdir_list_stat_read_delete() {
        let (_t, mut sd) = sd();
        sd.mkdir(&Mkdir {
            path: "/d/e".into(),
        })
        .unwrap();
        sd.mkdir(&Mkdir {
            path: "/d/e".into(),
        })
        .unwrap();
        upload(&mut sd, "/d/f.txt", b"hello world", false).unwrap();
        let l = ListRsp::decode(
            &sd.list(&List {
                path: "/d".into(),
                after: None,
            })
            .unwrap(),
        )
        .unwrap();
        let names: Vec<_> = l.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["e", "f.txt"]);
        assert!(!l.more);
        let root = ListRsp::decode(
            &sd.list(&List {
                path: "/".into(),
                after: None,
            })
            .unwrap(),
        )
        .unwrap();
        assert!(root.entries.iter().all(|e| e.name != STAGING));
        let st = StatRsp::decode(
            &sd.stat(&Stat {
                path: "/d/f.txt".into(),
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!((st.size, st.dir), (11, false));
        let r = ReadRsp::decode(
            &sd.read(
                &ReadReq {
                    path: "/d/f.txt".into(),
                    off: 6,
                    len: 100,
                },
                4096,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!((&r.data.0[..], r.eof), (&b"world"[..], true));
        assert_eq!(
            sd.delete(&Delete {
                path: "/d".into(),
                recursive: None
            })
            .unwrap_err()
            .0,
            ErrorCode::Denied
        );
        sd.delete(&Delete {
            path: "/d".into(),
            recursive: Some(true),
        })
        .unwrap();
        assert_eq!(
            sd.stat(&Stat { path: "/d".into() }).unwrap_err().0,
            ErrorCode::NotFound
        );
        assert_eq!(
            sd.stat(&Stat {
                path: "/../etc".into()
            })
            .unwrap_err()
            .0,
            ErrorCode::BadPayload
        );
        for reserved in ["/m80tmp", "/M80TMP", "/m80tmp/xfer1.part"] {
            assert_eq!(
                sd.stat(&Stat {
                    path: reserved.into()
                })
                .unwrap_err()
                .0,
                ErrorCode::Denied,
                "{reserved}"
            );
        }
        // not reserved on the device either: an ordinary (missing) name
        assert_eq!(
            sd.stat(&Stat {
                path: "/.m80tmp".into()
            })
            .unwrap_err()
            .0,
            ErrorCode::NotFound
        );
        for bad in ["/a:b", "/a.", "/a\u{1}", "/a?"] {
            assert_eq!(
                sd.stat(&Stat { path: bad.into() }).unwrap_err().0,
                ErrorCode::BadPayload,
                "{bad}"
            );
        }
    }

    #[test]
    fn list_pages() {
        let (_t, mut sd) = sd();
        sd.list_page = 2;
        for n in ["a", "b", "c", "d", "e"] {
            upload(&mut sd, &format!("/{n}"), b"x", false).unwrap();
        }
        let mut after = None;
        let mut all = vec![];
        loop {
            let l = ListRsp::decode(
                &sd.list(&List {
                    path: "/".into(),
                    after: after.clone(),
                })
                .unwrap(),
            )
            .unwrap();
            all.extend(l.entries.iter().map(|e| e.name.clone()));
            if !l.more {
                break;
            }
            after = l.entries.last().map(|e| e.name.clone());
        }
        assert_eq!(all, vec!["a", "b", "c", "d", "e"]);
    }

    fn rename_req(from: &str, to: &str) -> Vec<u8> {
        RenameReq {
            from: from.into(),
            to: to.into(),
        }
        .encode()
    }

    #[test]
    fn rename_moves_keeps_content_and_mtime_and_never_replaces() {
        let (_t, mut sd) = sd();
        sd.mkdir(&Mkdir { path: "/d".into() }).unwrap();
        upload(&mut sd, "/d/a.txt", b"hello", false).unwrap();
        upload(&mut sd, "/b.txt", b"other", false).unwrap();
        let old = fs::metadata(sd.host_path("/d/a.txt"))
            .unwrap()
            .modified()
            .unwrap();
        sd.rename(&rename_req("/d/a.txt", "/c.txt")).unwrap();
        assert!(!sd.host_path("/d/a.txt").exists());
        assert_eq!(fs::read(sd.host_path("/c.txt")).unwrap(), b"hello");
        let new = fs::metadata(sd.host_path("/c.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(old, new, "the timestamp stays");
        // never replaces, also when the names differ only in case
        let e = sd.rename(&rename_req("/c.txt", "/B.TXT")).unwrap_err();
        assert_eq!(e, DevErr::new(ErrorCode::BadPayload, rn::EXISTS));
        assert_eq!(fs::read(sd.host_path("/b.txt")).unwrap(), b"other");
        // a directory moves with its content
        upload(&mut sd, "/d/x.bin", b"x", false).unwrap();
        sd.mkdir(&Mkdir { path: "/e".into() }).unwrap();
        sd.rename(&rename_req("/d", "/e/d")).unwrap();
        assert_eq!(fs::read(sd.host_path("/e/d/x.bin")).unwrap(), b"x");
        // a change of case only renames
        sd.rename(&rename_req("/e/d", "/e/D")).unwrap();
        let names: Vec<String> = fs::read_dir(sd.host_path("/e"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["D"]);
        // the same path: nothing
        sd.rename(&rename_req("/b.txt", "/b.txt")).unwrap();
        assert_eq!(fs::read(sd.host_path("/b.txt")).unwrap(), b"other");
    }

    #[test]
    fn rename_payload_errors() {
        let (_t, sd) = sd();
        let only_to = Value::Map(vec![(Value::text("to"), Value::text("/x"))]).to_canonical();
        assert_eq!(
            sd.rename(&only_to).unwrap_err(),
            DevErr::new(ErrorCode::BadPayload, rn::FROM_REQUIRED)
        );
        let bad_to = Value::Map(vec![
            (Value::text("from"), Value::text("/x")),
            (Value::text("to"), Value::from(1u64)),
        ])
        .to_canonical();
        assert_eq!(
            sd.rename(&bad_to).unwrap_err(),
            DevErr::new(ErrorCode::BadPayload, rn::TO_REQUIRED)
        );
        let not_a_map = Value::text("x").to_canonical();
        assert_eq!(sd.rename(&not_a_map).unwrap_err().0, ErrorCode::BadPayload);
    }

    #[test]
    fn write_needs_parent_and_space() {
        let (_t, mut sd) = sd();
        let wb = |p: &str, size| WriteBegin {
            path: p.into(),
            size,
            sha256: [0; 32],
        };
        assert_eq!(
            sd.write_begin(&wb("/no/x", 1), 4096).unwrap_err().0,
            ErrorCode::NotFound
        );
        assert_eq!(
            sd.write_begin(&wb("/x", 1 << 40), 4096).unwrap_err().0,
            ErrorCode::NoSpace
        );
        for _ in 0..MAX_XFERS {
            sd.write_begin(&wb("/x", 1), 4096).unwrap();
        }
        assert_eq!(
            sd.write_begin(&wb("/x", 1), 4096).unwrap_err().0,
            ErrorCode::Busy
        );
        sd.abort_all();
        assert_eq!(sd.open_xfers(), 0);
    }
}
