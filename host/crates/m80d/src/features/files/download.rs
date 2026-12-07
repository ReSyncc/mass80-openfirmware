//! One download over channel 2 (STAT, then READ at increasing offsets) into a hidden temporary
//! file next to the destination, renamed over it only when complete. READ is stateless, so a
//! download resumes after a reconnect at the same offset, provided the remote file is unchanged
//! (same size and mtime); otherwise it starts over.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use m80_link::{LinkError, SessionHandle};
use m80_proto::chan::files::{Read as ReadReq, Stat, StatRsp};
use m80_proto::Frame;
use tokio_util::sync::CancellationToken;

use super::upload::{UpErr, MAX_RESYNC};
use crate::error::ServiceError;

/// Bytes of a READ response frame that are not data (map envelope).
const READ_ENVELOPE: usize = 32;

fn io_err(p: &Path, e: std::io::Error) -> UpErr {
    UpErr::Fatal(ServiceError::Io(format!("{}: {e}", p.display())))
}

fn classify(e: LinkError) -> UpErr {
    match e {
        LinkError::Closed | LinkError::Io(_) | LinkError::NotLinked => UpErr::Link(e.into()),
        e => UpErr::Fatal(e.into()),
    }
}

/// Hidden temporary file used for a download to `local`: `.<name>.m80part-<xfer_id>` in the same
/// directory (so the final rename is atomic).
pub fn temp_path(local: &Path, xfer_id: u64) -> PathBuf {
    let name = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    local.with_file_name(format!(".{name}.m80part-{xfer_id}"))
}

/// Checks a local download destination: absolute, not an existing directory, parent directory
/// exists. `Err((is_param_error, message))`.
pub fn check_local_dest(local: &Path) -> Result<(), (bool, String)> {
    if !local.is_absolute() {
        return Err((true, format!("{} must be absolute", local.display())));
    }
    if local.is_dir() {
        return Err((true, format!("{} is a directory", local.display())));
    }
    if local.file_name().is_none() {
        return Err((true, format!("{} must name a file", local.display())));
    }
    match local.parent() {
        Some(p) if p.is_dir() => Ok(()),
        _ => Err((
            false,
            format!("{}: parent directory does not exist", local.display()),
        )),
    }
}

/// A download in progress.
#[derive(Debug)]
pub struct Download {
    remote: String,
    local: PathBuf,
    temp: PathBuf,
    file: Option<File>,
    /// Remote metadata from the STAT the current pass started with.
    pub stat: Option<StatRsp>,
    /// Bytes written to the temporary file.
    pub done: u64,
}

impl Download {
    /// A download of `remote` to `local` using temporary file [`temp_path`]`(local, xfer_id)`.
    pub fn new(remote: &str, local: &Path, xfer_id: u64) -> Download {
        Download {
            remote: remote.to_owned(),
            local: local.to_path_buf(),
            temp: temp_path(local, xfer_id),
            file: None,
            stat: None,
            done: 0,
        }
    }

    /// Remote size (0 before the first STAT).
    pub fn total(&self) -> u64 {
        self.stat.map(|s| s.size).unwrap_or(0)
    }

    /// STATs the remote file. On the first call, or if size/mtime changed since the last pass,
    /// (re)starts from byte 0 with an empty temporary file; otherwise keeps the offset.
    pub async fn prepare(&mut self, session: &SessionHandle) -> Result<(), UpErr> {
        let st = session
            .call(&Stat {
                path: self.remote.clone(),
            })
            .await
            .map_err(classify)?;
        if st.dir {
            return Err(UpErr::Fatal(ServiceError::InvalidParams(format!(
                "{} is a directory",
                self.remote
            ))));
        }
        let same = self
            .stat
            .is_some_and(|old| old.size == st.size && old.mtime == st.mtime);
        if !same || self.file.is_none() {
            if self.stat.is_some() && !same {
                tracing::info!(remote = %self.remote, "remote file changed; download restarts");
            }
            self.file = None;
            check_local_dest(&self.local)
                .map_err(|(_, m)| UpErr::Fatal(ServiceError::Io(m)))?;
            let f = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&self.temp)
                .map_err(|e| io_err(&self.temp, e))?;
            self.file = Some(f);
            self.done = 0;
        }
        self.stat = Some(st);
        Ok(())
    }

    /// READs until the end of the file. `progress(done, total)` after each chunk; `cancel` is
    /// checked before each request.
    pub async fn receive_all(
        &mut self,
        session: &SessionHandle,
        cancel: &CancellationToken,
        progress: &mut (dyn FnMut(u64, u64) + Send),
    ) -> Result<(), UpErr> {
        let total = self.total();
        let len = Frame::max_payload(session.max_frame_tx())
            .saturating_sub(READ_ENVELOPE)
            .max(1) as u32;
        let mut retries = 0u32;
        progress(self.done, total);
        loop {
            if cancel.is_cancelled() {
                return Err(UpErr::Cancelled);
            }
            let rsp = match session
                .call(&ReadReq {
                    path: self.remote.clone(),
                    off: self.done,
                    len,
                })
                .await
            {
                Ok(r) => {
                    retries = 0;
                    r
                }
                Err(LinkError::Timeout { .. }) if retries < MAX_RESYNC => {
                    retries += 1;
                    continue;
                }
                Err(e) => return Err(classify(e)),
            };
            let n = rsp.data.0.len() as u64;
            if n > 0 {
                let f = self.file.as_mut().ok_or_else(|| {
                    UpErr::Fatal(ServiceError::Internal("download not prepared".into()))
                })?;
                f.write_all(&rsp.data.0)
                    .map_err(|e| io_err(&self.temp, e))?;
                self.done += n;
                progress(self.done, total);
            }
            if rsp.eof {
                break;
            }
            if n == 0 {
                return Err(UpErr::Fatal(ServiceError::Internal(format!(
                    "device returned no data at offset {} before the end of {}",
                    self.done, self.remote
                ))));
            }
        }
        if self.done != total {
            // The file changed while it was read: start over (the caller bounds restarts).
            return Err(UpErr::Restart(ServiceError::Internal(format!(
                "{} changed during the download ({} bytes read, {total} expected)",
                self.remote, self.done
            ))));
        }
        Ok(())
    }

    /// Flushes the temporary file and renames it over the destination.
    pub fn commit(&mut self) -> Result<(), UpErr> {
        let f = self.file.take().ok_or_else(|| {
            UpErr::Fatal(ServiceError::Internal("download not prepared".into()))
        })?;
        f.sync_all().map_err(|e| io_err(&self.temp, e))?;
        drop(f);
        if self.local.is_dir() {
            return Err(UpErr::Fatal(ServiceError::Io(format!(
                "{} is a directory",
                self.local.display()
            ))));
        }
        fs::rename(&self.temp, &self.local).map_err(|e| io_err(&self.local, e))
    }

    /// Forces the next [`prepare`](Self::prepare) to start over.
    pub fn reset(&mut self) {
        self.stat = None;
    }

    /// Removes the temporary file (failure / cancel).
    pub fn discard(&mut self) {
        self.file = None;
        let _ = fs::remove_file(&self.temp);
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        // never leave a temporary file behind (commit renamed it away already)
        if self.file.is_some() {
            self.discard();
        }
    }
}
