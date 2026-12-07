//! Artwork (`docs/contracts/media/README.md` "Artwork"): the system's picture processed with the
//! imaging contract's recipes into the 84 x 84 cover and the 480 x 480 background ([`process`], off
//! the controller), the last 8 results kept by artwork id ([`Cache`]), and the two files put on the
//! card through the files channel directly ([`ensure_on_card`]: STAT, MKDIR once per session, the
//! cover first, WRITE_BEGIN retried every 1 s for up to 10 s while the device is busy). The raw
//! artwork never leaves the computer; only the two processed files do.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use m80_image::{DeviceImage, ImageError, MEDIA_DIR};
use m80_link::{LinkError, SessionHandle};
use m80_proto::chan::files::{
    self, method as fm, Mkdir, Stat, WriteBegin, WriteBeginRsp, WriteChunk, WriteChunkErr,
    WriteChunkRsp, WriteEnd,
};
use m80_proto::msg::{Bytes, ErrorCode, Message};
use m80_proto::{Frame, Kind};
use tokio::time::Instant;

/// The cover file's size (12-byte header + 84 x 84 x 2).
pub const COVER_BYTES: u64 = 14_124;
/// The background file's size (12-byte header + 480 x 480 x 2).
pub const BG_BYTES: u64 = 460_812;
/// Processed artworks kept in memory.
pub const CACHE_LEN: usize = 8;
/// While the device answers WRITE_BEGIN with ERR 3, it is retried this often...
pub const BUSY_EVERY: Duration = Duration::from_secs(1);
/// ...for up to this long; then the upload gives up for this track (`artwork_failed`).
pub const BUSY_FOR: Duration = Duration::from_secs(10);
/// Budget for requests the device may take long to answer (rename into place, MKDIR).
const SLOW: Duration = Duration::from_secs(30);
/// Bytes reserved in each WRITE_CHUNK frame for the map envelope.
const CHUNK_ENVELOPE: usize = 48;
/// Max consecutive resynchronisations of one upload.
const MAX_RESYNC: u32 = 16;

/// The two device files of one artwork.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processed {
    /// 84 x 84, fmt 0.
    pub cover: DeviceImage,
    /// 480 x 480, fmt 0.
    pub bg: DeviceImage,
}

impl Processed {
    /// Both files: (SHA-256, bytes), the cover first.
    pub fn files(&self) -> [([u8; 32], &[u8]); 2] {
        [
            (self.cover.sha256, &self.cover.bytes),
            (self.bg.sha256, &self.bg.bytes),
        ]
    }
}

/// The imaging contract's recipes (blocking: run it through `spawn_blocking`).
pub fn process(src: &[u8]) -> Result<Processed, ImageError> {
    let cover = m80_image::artwork_cover(src)?;
    let (bg, _) = m80_image::artwork_background(src)?;
    Ok(Processed { cover, bg })
}

/// The last [`CACHE_LEN`] results by artwork id (None: it could not be decoded).
#[derive(Debug, Default)]
pub struct Cache {
    entries: VecDeque<(String, Option<Arc<Processed>>)>,
}

impl Cache {
    /// The result for `id`, if processed.
    pub fn get(&self, id: &str) -> Option<Option<Arc<Processed>>> {
        self.entries
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| v.clone())
    }

    /// Keeps a result (the oldest goes beyond [`CACHE_LEN`]).
    pub fn put(&mut self, id: String, v: Option<Arc<Processed>>) {
        self.entries.retain(|(k, _)| *k != id);
        self.entries.push_back((id, v));
        while self.entries.len() > CACHE_LEN {
            self.entries.pop_front();
        }
    }
}

/// `/cache/media/<64 lowercase hex>`.
pub fn device_path(sha256: &[u8; 32]) -> String {
    let hex: String = sha256.iter().map(|b| format!("{b:02x}")).collect();
    format!("{MEDIA_DIR}/{hex}")
}

/// How putting the files on the card ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadEnd {
    /// Both files are on the card.
    Done,
    /// The device stayed busy for 10 s: given up for this track.
    Busy,
    /// No space (ERR 6): artwork stays off until the next handshake.
    NoSpace,
    /// The link went away: abandoned.
    Lost,
    /// Anything else the device refused.
    Failed(String),
}

fn link_end(what: &str, e: LinkError) -> UploadEnd {
    match e {
        LinkError::Remote {
            code: ErrorCode::NoSpace,
            ..
        } => UploadEnd::NoSpace,
        LinkError::Remote { code, msg } => UploadEnd::Failed(format!("{what}: {msg} ({code})")),
        LinkError::NotLinked | LinkError::Closed | LinkError::Io(_) | LinkError::Timeout { .. } => {
            UploadEnd::Lost
        }
        other => UploadEnd::Failed(format!("{what}: {other}")),
    }
}

/// Whether the device has a file of exactly `size` bytes at `path`.
async fn present(session: &SessionHandle, path: &str, size: u64) -> Result<bool, UploadEnd> {
    match session.call(&Stat { path: path.into() }).await {
        Ok(st) => Ok(!st.dir && st.size == size),
        Err(LinkError::Remote { .. }) => Ok(false),
        Err(e) => Err(link_end("STAT", e)),
    }
}

async fn mkdir_p(session: &SessionHandle, dir: &str) -> Result<(), UploadEnd> {
    let mut acc = String::new();
    for c in files::components(dir) {
        acc.push('/');
        acc.push_str(c);
        if let Err(e) = session.call_within(&Mkdir { path: acc.clone() }, SLOW).await {
            match session.call(&Stat { path: acc.clone() }).await {
                Ok(st) if st.dir => {}
                Ok(_) => return Err(link_end("MKDIR", e)),
                Err(e2) => return Err(link_end("MKDIR", e2)),
            }
        }
    }
    Ok(())
}

/// One upload of `data` to `remote` (WRITE_BEGIN, retried while busy → WRITE_CHUNK* → WRITE_END).
async fn upload(session: &SessionHandle, remote: &str, data: &[u8], sha256: [u8; 32]) -> UploadEnd {
    let req = WriteBegin {
        path: remote.to_string(),
        size: data.len() as u64,
        sha256,
    };
    let mut first_busy: Option<Instant> = None;
    let begin: WriteBeginRsp = loop {
        match session.call(&req).await {
            Ok(b) => break b,
            Err(LinkError::Remote {
                code: ErrorCode::Busy,
                ..
            }) => {
                let since = *first_busy.get_or_insert_with(Instant::now);
                if since.elapsed() + BUSY_EVERY > BUSY_FOR {
                    return UploadEnd::Busy;
                }
                tokio::time::sleep(BUSY_EVERY).await;
            }
            Err(e) => return link_end("WRITE_BEGIN", e),
        }
    };
    let room = Frame::max_payload(session.max_frame_tx()).saturating_sub(CHUNK_ENVELOPE);
    let chunk = (begin.chunk as usize).min(room).max(1);
    let size = data.len() as u64;
    let mut off = 0u64;
    let mut resyncs = 0u32;
    while off < size {
        let end = (off as usize + chunk).min(data.len());
        let payload = WriteChunk {
            xfer: begin.xfer,
            off,
            data: Bytes(data[off as usize..end].to_vec()),
        }
        .encode();
        let f = match session
            .request_reply(files::ID, fm::WRITE_CHUNK, payload)
            .await
        {
            Ok(f) => f,
            Err(e) => return link_end("WRITE_CHUNK", e),
        };
        let next = if f.kind == Kind::Rsp {
            match WriteChunkRsp::decode(&f.payload) {
                Ok(r) => r.next,
                Err(e) => return UploadEnd::Failed(format!("WRITE_CHUNK: {e}")),
            }
        } else {
            let e = WriteChunkErr::decode(&f.payload).unwrap_or(WriteChunkErr {
                code: ErrorCode::Internal.code(),
                msg: None,
                next: None,
            });
            match (ErrorCode::from_code(e.code), e.next) {
                (ErrorCode::BadPayload, Some(n)) => {
                    resyncs += 1;
                    n
                }
                (code, _) => {
                    return link_end(
                        "WRITE_CHUNK",
                        LinkError::Remote {
                            code,
                            msg: e.msg.unwrap_or_default(),
                        },
                    )
                }
            }
        };
        if resyncs > MAX_RESYNC || next > size {
            return UploadEnd::Failed(format!("WRITE_CHUNK: the keyboard keeps asking for {next}"));
        }
        off = next;
    }
    match session.call_within(&WriteEnd { xfer: begin.xfer }, SLOW).await {
        Ok(_) => UploadEnd::Done,
        Err(e) => link_end("WRITE_END", e),
    }
}

/// Puts both files of `p` on the card, the cover first, skipping those in `known` and those a STAT
/// shows present (exact size); `mkdir` creates `/cache/media` before the first upload (once per
/// session: the caller passes false once it was done). `on_card` is called with each file's hash as
/// soon as it is known to be there. Returns how it ended and whether the MKDIR was done.
pub async fn ensure_on_card(
    session: &SessionHandle,
    p: &Processed,
    known: &[[u8; 32]],
    mut mkdir: bool,
    mut on_card: impl FnMut([u8; 32]),
) -> (UploadEnd, bool) {
    let mut made = false;
    for ((sha, bytes), size) in p.files().into_iter().zip([COVER_BYTES, BG_BYTES]) {
        if known.contains(&sha) {
            continue;
        }
        let path = device_path(&sha);
        match present(session, &path, size).await {
            Ok(true) => {
                on_card(sha);
                continue;
            }
            Ok(false) => {}
            Err(e) => return (e, made),
        }
        if mkdir {
            if let Err(e) = mkdir_p(session, MEDIA_DIR).await {
                return (e, made);
            }
            mkdir = false;
            made = true;
        }
        match upload(session, &path, bytes, sha).await {
            UploadEnd::Done => on_card(sha),
            other => return (other, made),
        }
    }
    (UploadEnd::Done, made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_keeps_the_last_eight() {
        let mut c = Cache::default();
        for i in 0..10 {
            c.put(format!("a{i}"), None);
        }
        assert!(c.get("a0").is_none() && c.get("a1").is_none());
        assert_eq!(c.get("a9"), Some(None));
        c.put("a2".into(), None);
        c.put("b".into(), None);
        assert!(c.get("a2").is_some(), "re-put moves it to the back");
        assert!(c.get("a3").is_none());
    }

    #[test]
    fn processing_gives_the_documented_sizes() {
        let mut px = Vec::new();
        for y in 0..20u32 {
            for x in 0..30u32 {
                px.push([(x * 8) as u8, (y * 12) as u8, 90, 255]);
            }
        }
        let png = m80_image::png(&m80_image::Rgba8::new(30, 20, px).unwrap());
        let p = process(&png).unwrap();
        assert_eq!(p.cover.bytes.len() as u64, COVER_BYTES);
        assert_eq!(p.bg.bytes.len() as u64, BG_BYTES);
        assert_eq!((p.cover.w, p.bg.w), (84, 480));
        assert!(process(b"not an image").is_err());
        assert!(device_path(&p.cover.sha256).starts_with("/cache/media/"));
        assert_eq!(device_path(&p.cover.sha256).len(), "/cache/media/".len() + 64);
    }
}
