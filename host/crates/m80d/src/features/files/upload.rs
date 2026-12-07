//! One upload over channel 2 (WRITE_BEGIN → WRITE_CHUNK* → WRITE_END), in steps a caller can
//! resume across sessions: [`Upload::begin`], [`Upload::send_all`], [`Upload::end`], plus
//! [`Upload::probe`] (does the device still have our transfer after a reconnect?) and
//! [`Upload::abort`].
//!
//! * The SHA-256 is computed first, streaming (64 KiB at a time on a blocking thread), and sent in
//!   WRITE_BEGIN; the device verifies it before atomically renaming the upload into place.
//! * Chunks are read from disk one at a time (constant memory for any file size) and sized
//!   `min(device chunk, negotiated frame room)`.
//! * The device's `next` is authoritative: from a WRITE_CHUNK response, or from the ERR 2 payload
//!   of a chunk at a wrong offset (v1 clarifications). An ERR 2 without `next` (older devices)
//!   resumes from the last acknowledged `next`; a timed-out chunk is re-sent at that offset (the
//!   device answers ERR 2 + `next` if it had written it). Bounded by [`MAX_RESYNC`] consecutive
//!   resynchronisations.
//! * Cancellation is checked between requests, never while one is in flight, so the host always
//!   knows how far the device got: [`Upload::abort`] then ends the upload early (WRITE_END while
//!   incomplete), which makes the device fail its verification and delete the staged data.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use m80_link::{LinkError, SessionHandle};
use m80_proto::chan::files::{
    self, method as fm, Mkdir, Stat, WriteBegin, WriteChunk, WriteChunkErr, WriteChunkRsp,
    WriteEnd,
};
use m80_proto::msg::{Bytes, ErrorCode, Message};
use m80_proto::{Frame, Kind};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use super::budget;
use crate::error::ServiceError;

/// Bytes reserved in each WRITE_CHUNK frame for the map envelope.
const CHUNK_ENVELOPE: usize = 48;
/// Max consecutive resynchronisations before giving up.
pub const MAX_RESYNC: u32 = 16;
/// How long WRITE_BEGIN is retried while the device reports ERR 3 (busy).
pub const BUSY_RETRY_FOR: Duration = Duration::from_secs(30);
const BUSY_RETRY_EVERY: Duration = Duration::from_millis(500);
/// Bound on the best-effort WRITE_END of [`Upload::abort`].
const ABORT_TIMEOUT: Duration = Duration::from_secs(3);

/// Why an upload step stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpErr {
    /// The session ended (link lost): reconnect, then [`Upload::probe`] or restart.
    Link(ServiceError),
    /// The device no longer has the transfer (ERR 4 "unknown transfer"): start over.
    Restart(ServiceError),
    /// Give up.
    Fatal(ServiceError),
    /// Cancelled (checked between requests).
    Cancelled,
}

impl UpErr {
    /// The error to report when the caller does not recover.
    pub fn into_service(self) -> ServiceError {
        match self {
            UpErr::Link(e) | UpErr::Restart(e) | UpErr::Fatal(e) => e,
            UpErr::Cancelled => ServiceError::Internal("cancelled".into()),
        }
    }
}

fn is_link_loss(e: &LinkError) -> bool {
    matches!(
        e,
        LinkError::Closed | LinkError::Io(_) | LinkError::NotLinked
    )
}

/// Classifies a failed request outside the chunk loop.
fn classify(e: LinkError) -> UpErr {
    if is_link_loss(&e) {
        UpErr::Link(e.into())
    } else {
        UpErr::Fatal(e.into())
    }
}

/// SHA-256 and size of a file, read 64 KiB at a time on a blocking thread. Stops early (with
/// `Ok(None)`) once `cancel` is cancelled.
pub async fn sha256_file_cancellable(
    path: &Path,
    cancel: &CancellationToken,
) -> Result<Option<(u64, [u8; 32])>, ServiceError> {
    let p = path.to_path_buf();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || -> std::io::Result<Option<(u64, [u8; 32])>> {
        let mut f = File::open(&p)?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut n_total = 0u64;
        loop {
            if cancel.is_cancelled() {
                return Ok(None);
            }
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            n_total += n as u64;
        }
        Ok(Some((n_total, h.finalize().into())))
    })
    .await
    .map_err(|e| ServiceError::Internal(e.to_string()))?
    .map_err(|e| ServiceError::Io(format!("{}: {e}", path.display())))
}

/// Creates `dir` and its ancestors on the device. MKDIR of an existing directory is fine; if a
/// device rejects it, a STAT confirming a directory is accepted too.
pub async fn mkdir_p(session: &SessionHandle, dir: &str) -> Result<(), LinkError> {
    if dir == "/" {
        return Ok(());
    }
    let mut acc = String::new();
    for c in files::components(dir) {
        acc.push('/');
        acc.push_str(c);
        let mkdir = Mkdir { path: acc.clone() };
        if let Err(e) = session.call_within(&mkdir, budget::MKDIR).await {
            match session.call(&Stat { path: acc.clone() }).await {
                Ok(st) if st.dir => {}
                _ => return Err(e),
            }
        }
    }
    Ok(())
}

/// The device side of an upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevXfer {
    /// Device transfer id.
    pub xfer: u32,
    /// Data bytes per WRITE_CHUNK.
    pub chunk: usize,
}

/// An upload of one local file.
#[derive(Debug)]
pub struct Upload {
    local: PathBuf,
    remote: String,
    file: File,
    /// Size in bytes (as hashed).
    pub size: u64,
    /// SHA-256 of the content.
    pub sha256: [u8; 32],
    /// The device's transfer, once begun.
    pub dev: Option<DevXfer>,
    /// The last `next` the device reported (bytes it holds).
    pub acked: u64,
}

impl Upload {
    /// Opens and hashes `local`. `Ok(None)` if cancelled while hashing.
    pub async fn open(
        local: &Path,
        remote: &str,
        cancel: &CancellationToken,
    ) -> Result<Option<Upload>, ServiceError> {
        let io = |e: std::io::Error| ServiceError::Io(format!("{}: {e}", local.display()));
        let meta = std::fs::metadata(local).map_err(io)?;
        if !meta.is_file() {
            return Err(ServiceError::InvalidParams(format!(
                "{} is not a regular file",
                local.display()
            )));
        }
        let file = File::open(local).map_err(io)?;
        let Some((size, sha256)) = sha256_file_cancellable(local, cancel).await? else {
            return Ok(None);
        };
        Ok(Some(Upload {
            local: local.to_path_buf(),
            remote: remote.to_owned(),
            file,
            size,
            sha256,
            dev: None,
            acked: 0,
        }))
    }

    /// Creates the parent directories and starts the device transfer (WRITE_BEGIN; ERR 3 busy is
    /// retried for [`BUSY_RETRY_FOR`]). Resets [`Upload::acked`] to 0.
    pub async fn begin(
        &mut self,
        session: &SessionHandle,
        cancel: &CancellationToken,
    ) -> Result<(), UpErr> {
        self.dev = None;
        self.acked = 0;
        if let Some(parent) = files::parent(&self.remote) {
            mkdir_p(session, parent).await.map_err(classify)?;
        }
        let req = WriteBegin {
            path: self.remote.clone(),
            size: self.size,
            sha256: self.sha256,
        };
        let busy_until = tokio::time::Instant::now() + BUSY_RETRY_FOR;
        let begin = loop {
            if cancel.is_cancelled() {
                return Err(UpErr::Cancelled);
            }
            match session.call_within(&req, budget::WRITE_BEGIN).await {
                Ok(b) => break b,
                Err(LinkError::Remote {
                    code: ErrorCode::Busy,
                    ..
                }) if tokio::time::Instant::now() < busy_until => {
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(UpErr::Cancelled),
                        _ = tokio::time::sleep(BUSY_RETRY_EVERY) => {}
                    }
                }
                Err(e) => return Err(classify(e)),
            }
        };
        let room = Frame::max_payload(session.max_frame_tx()).saturating_sub(CHUNK_ENVELOPE);
        self.dev = Some(DevXfer {
            xfer: begin.xfer,
            chunk: (begin.chunk as usize).min(room).max(1),
        });
        Ok(())
    }

    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<(), UpErr> {
        self.file
            .seek(SeekFrom::Start(off))
            .and_then(|_| self.file.read_exact(buf))
            .map_err(|e| {
                UpErr::Fatal(ServiceError::Io(format!(
                    "{}: {e} (file changed during upload?)",
                    self.local.display()
                )))
            })
    }

    /// One WRITE_CHUNK at `off` (empty `data` probes). `Ok(Ok(next))` on RSP, `Ok(Err(err))`
    /// on a device ERR.
    async fn chunk(
        &self,
        session: &SessionHandle,
        xfer: u32,
        off: u64,
        data: Vec<u8>,
    ) -> Result<Result<u64, WriteChunkErr>, LinkError> {
        let payload = WriteChunk {
            xfer,
            off,
            data: Bytes(data),
        }
        .encode();
        let f = session
            .request_reply(m80_proto::chan::FILES, fm::WRITE_CHUNK, payload)
            .await?;
        if f.kind == Kind::Rsp {
            let r = WriteChunkRsp::decode(&f.payload).map_err(LinkError::Payload)?;
            return Ok(Ok(r.next));
        }
        Ok(Err(WriteChunkErr::decode(&f.payload).unwrap_or(
            WriteChunkErr {
                code: ErrorCode::Internal.code(),
                msg: Some("malformed ERR".into()),
                next: None,
            },
        )))
    }

    /// Sends chunks until the device holds every byte. `progress(acked, size)` after each
    /// answer. Checks `cancel` before each request.
    pub async fn send_all(
        &mut self,
        session: &SessionHandle,
        cancel: &CancellationToken,
        progress: &mut (dyn FnMut(u64, u64) + Send),
    ) -> Result<(), UpErr> {
        let dev = self.dev.ok_or_else(|| {
            UpErr::Fatal(ServiceError::Internal("upload not begun".into()))
        })?;
        let mut buf = vec![0u8; dev.chunk];
        let mut off = self.acked;
        let mut resyncs = 0u32;
        progress(self.acked, self.size);
        while off < self.size {
            if cancel.is_cancelled() {
                return Err(UpErr::Cancelled);
            }
            let want = ((self.size - off) as usize).min(dev.chunk);
            self.read_at(off, &mut buf[..want])?;
            let expected = off + want as u64;
            let next = match self.chunk(session, dev.xfer, off, buf[..want].to_vec()).await {
                Ok(Ok(next)) => {
                    if next == expected {
                        resyncs = 0;
                    } else {
                        resyncs += 1;
                        tracing::debug!(off, next, "upload resync (device next)");
                    }
                    next
                }
                Ok(Err(err)) => {
                    let code = ErrorCode::from_code(err.code);
                    let dev_err = || ServiceError::Device {
                        code,
                        msg: err.msg.clone().unwrap_or_default(),
                    };
                    match code {
                        ErrorCode::BadPayload => {
                            // Wrong offset: resume from the device's `next`, else from the last
                            // one it acknowledged.
                            resyncs += 1;
                            if resyncs > MAX_RESYNC {
                                return Err(UpErr::Fatal(dev_err()));
                            }
                            let next = err.next.unwrap_or(self.acked);
                            tracing::debug!(off, next, has_next = err.next.is_some(), "chunk refused; resuming");
                            next
                        }
                        ErrorCode::NotFound => return Err(UpErr::Restart(dev_err())),
                        _ => return Err(UpErr::Fatal(dev_err())),
                    }
                }
                Err(LinkError::Timeout { .. }) => {
                    // Re-send at the last acknowledged offset; if the device did write it, it
                    // answers ERR 2 with `next`.
                    resyncs += 1;
                    if resyncs > MAX_RESYNC {
                        return Err(UpErr::Fatal(ServiceError::Timeout(
                            "WRITE_CHUNK".into(),
                        )));
                    }
                    self.acked
                }
                Err(e) => return Err(classify(e)),
            };
            if resyncs > MAX_RESYNC || next > self.size {
                return Err(UpErr::Fatal(ServiceError::Internal(format!(
                    "device keeps requesting offset {next} (sent {off}..{expected})"
                ))));
            }
            self.acked = next;
            off = next;
            progress(self.acked, self.size);
        }
        Ok(())
    }

    /// WRITE_END: the device verifies the SHA-256 and renames the upload into place.
    pub async fn end(&mut self, session: &SessionHandle) -> Result<(), UpErr> {
        let dev = self.dev.ok_or_else(|| {
            UpErr::Fatal(ServiceError::Internal("upload not begun".into()))
        })?;
        let end = WriteEnd { xfer: dev.xfer };
        match session.call_within(&end, budget::WRITE_END).await {
            Ok(_) => {
                self.dev = None;
                Ok(())
            }
            Err(LinkError::Remote {
                code: ErrorCode::NotFound,
                msg,
            }) => Err(UpErr::Restart(ServiceError::Device {
                code: ErrorCode::NotFound,
                msg,
            })),
            Err(e @ LinkError::Timeout { .. }) => Err(UpErr::Link(e.into())),
            Err(e @ LinkError::Remote { .. }) => {
                // the device has dropped the transfer (e.g. hash mismatch: staged data deleted)
                self.dev = None;
                Err(UpErr::Fatal(e.into()))
            }
            Err(e) => Err(classify(e)),
        }
    }

    /// After a reconnect to the same device boot: asks (with an empty WRITE_CHUNK at
    /// [`Upload::acked`]) whether the device still has the transfer, and where it stands. True:
    /// [`Upload::acked`] is updated, continue with [`send_all`](Self::send_all). False: the device
    /// does not have it (any more); its transfer is forgotten here.
    pub async fn probe(&mut self, session: &SessionHandle) -> Result<bool, UpErr> {
        let Some(dev) = self.dev else {
            return Ok(false);
        };
        let r = self.chunk(session, dev.xfer, self.acked, Vec::new()).await;
        let next = match r {
            Ok(Ok(next)) => Some(next),
            Ok(Err(WriteChunkErr {
                code: 2,
                next: Some(next),
                ..
            })) => Some(next),
            Ok(Err(e)) if e.code == ErrorCode::NotFound.code() => None,
            Err(e) if is_link_loss(&e) => return Err(UpErr::Link(e.into())),
            Ok(Err(_)) | Err(_) => {
                // Unclear whether the device still holds it (e.g. it refuses empty chunks):
                // make it let go, so a new WRITE_BEGIN is not refused as busy.
                self.abort(session).await;
                None
            }
        };
        match next {
            Some(n) if n <= self.size => {
                tracing::info!(xfer = dev.xfer, next = n, "device kept the upload; resuming");
                self.acked = n;
                Ok(true)
            }
            _ => {
                self.dev = None;
                Ok(false)
            }
        }
    }

    /// Ends an unfinished device transfer early so the device discards it (the incomplete upload
    /// fails verification). Best effort; must only be called while the device holds fewer than
    /// [`Upload::size`] bytes, which [`send_all`](Self::send_all)'s cancellation guarantees.
    pub async fn abort(&mut self, session: &SessionHandle) {
        let Some(dev) = self.dev.take() else { return };
        if self.acked >= self.size {
            return; // would commit, not abort; the device drops it after 60 s idle
        }
        let _ = tokio::time::timeout(ABORT_TIMEOUT, session.call(&WriteEnd { xfer: dev.xfer }))
            .await;
    }
}
