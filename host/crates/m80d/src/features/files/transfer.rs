//! One-shot upload on one session, for callers outside the transfer queue (`plugins.install`):
//! [`push`] runs an [`Upload`] begin → chunks → end and fails with `LinkLost` if the session
//! ends (no resume). The queued, resumable transfers of `files.push`/`files.pull` are in
//! [`super::queue`].

use std::path::{Path, PathBuf};
use std::time::Instant;

use m80_link::SessionHandle;
use m80_proto::chan::files::validate_path;
use tokio_util::sync::CancellationToken;

pub use super::upload::sha256_file_cancellable;
use super::upload::{self, UpErr, Upload};
use crate::error::ServiceError;

/// Outcome of a successful push.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOutcome {
    /// Device path.
    pub remote_path: String,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256 of the content.
    pub sha256: [u8; 32],
    /// Wall time.
    pub duration_ms: u64,
}

/// Hashes a file (streaming, on a blocking thread): `(size, sha256)`.
pub async fn sha256_file(path: &Path) -> Result<(u64, [u8; 32]), ServiceError> {
    sha256_file_cancellable(path, &CancellationToken::new())
        .await
        .map(|r| r.unwrap_or_default())
}

/// Creates `dir` and its ancestors on the device. MKDIR of an existing directory is fine; if a
/// device rejects it, a STAT confirming a directory is accepted too.
pub async fn mkdir_p(session: &SessionHandle, dir: &str) -> Result<(), ServiceError> {
    upload::mkdir_p(session, dir).await.map_err(Into::into)
}

/// Checks a device path for an upload or download target (valid, not the root).
pub fn check_remote_file(remote: &str) -> Result<(), String> {
    validate_path(remote).map_err(|e| e.to_string())?;
    if remote == "/" {
        return Err("must name a file, not /".into());
    }
    Ok(())
}

/// Uploads `local` to `remote` over `session`. `progress(sent, total)` is called after each
/// acknowledged chunk.
pub async fn push(
    session: &SessionHandle,
    local: &Path,
    remote: &str,
    mut progress: impl FnMut(u64, u64) + Send,
) -> Result<PushOutcome, ServiceError> {
    check_remote_file(remote).map_err(|e| ServiceError::InvalidParams(format!("remote: {e}")))?;
    let started = Instant::now();
    let never = CancellationToken::new();
    let mut up = Upload::open(local, remote, &never)
        .await?
        .ok_or_else(|| ServiceError::Internal("cancelled".into()))?;
    let res: Result<(), UpErr> = async {
        up.begin(session, &never).await?;
        up.send_all(session, &never, &mut progress).await?;
        up.end(session).await
    }
    .await;
    match res {
        Ok(()) => Ok(PushOutcome {
            remote_path: remote.to_owned(),
            size: up.size,
            sha256: up.sha256,
            duration_ms: started.elapsed().as_millis() as u64,
        }),
        Err(UpErr::Link(e)) => Err(match e {
            ServiceError::LinkLost(_) | ServiceError::NotLinked => {
                ServiceError::LinkLost(e.to_string())
            }
            other => other,
        }),
        Err(e) => {
            up.abort(session).await;
            Err(e.into_service())
        }
    }
}

/// Resolves a user-supplied local path (must be absolute: the service's working directory is
/// unrelated to the caller's).
pub fn absolute_local(path: &str) -> Result<PathBuf, ServiceError> {
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return Err(ServiceError::InvalidParams(format!(
            "local path {path:?} must be absolute"
        )));
    }
    Ok(p)
}
