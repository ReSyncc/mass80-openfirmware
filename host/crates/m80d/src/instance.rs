//! Single-instance lock: an advisory OS file lock (`flock` on Unix, `LockFileEx` on Windows, via
//! `std::fs::File::try_lock`) on `<data dir>/m80d.lock`. The lock is released automatically when
//! the process exits, even on a crash, so there is no stale-lock problem. The file holds the PID of
//! the owner for diagnostics.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Held for the lifetime of the service.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    path: PathBuf,
}

impl InstanceLock {
    /// Lock file path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Lock acquisition failure.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// Another instance holds the lock.
    #[error("another m80d instance is already running{} (lock {path})", .pid.map(|p| format!(" (pid {p})")).unwrap_or_default())]
    AlreadyRunning {
        /// PID recorded by the owner, if readable.
        pid: Option<u32>,
        /// Lock file.
        path: String,
    },
    /// I/O error.
    #[error("cannot use lock file {path}: {source}")]
    Io {
        /// Lock file.
        path: String,
        /// Error.
        source: std::io::Error,
    },
}

/// Default lock file path.
pub fn default_path() -> PathBuf {
    m80_ipc::paths::data_dir().join("m80d.lock")
}

/// The pid recorded in the lock file at `path` (the last owner's; it may have ended). Reads only:
/// never takes the lock, so it cannot make a starting m80d fail (`m80d diagnose`).
pub fn recorded_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Whether a process holds the lock at `path` now: tries the lock and releases it at once (false
/// when the file does not exist). For `m80d stop`, which signals the recorded pid only while the
/// lock is held, so a stale pid (reused by another program) is never signalled.
pub fn is_held(path: &Path) -> std::io::Result<bool> {
    let file = match OpenOptions::new().read(true).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    match file.try_lock() {
        Ok(()) => {
            file.unlock()?;
            Ok(false)
        }
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Tries to become the only running instance.
pub fn acquire(path: &Path) -> Result<InstanceLock, LockError> {
    let io = |source| LockError::Io {
        path: path.display().to_string(),
        source,
    };
    if let Some(dir) = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty() && !d.exists())
    {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        // Same private directory as the IPC socket (which may live next to the lock).
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b.create(dir).map_err(io)?;
    }
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(io)?;
    match file.try_lock() {
        Ok(()) => {
            file.set_len(0).map_err(io)?;
            file.seek(SeekFrom::Start(0)).map_err(io)?;
            write!(file, "{}", std::process::id()).map_err(io)?;
            file.flush().map_err(io)?;
            Ok(InstanceLock {
                _file: file,
                path: path.to_path_buf(),
            })
        }
        Err(TryLockError::WouldBlock) => {
            let mut s = String::new();
            let _ = file.read_to_string(&mut s);
            Err(LockError::AlreadyRunning {
                pid: s.trim().parse().ok(),
                path: path.display().to_string(),
            })
        }
        Err(TryLockError::Error(e)) => Err(io(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_fails_until_released() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("sub/m80d.lock");
        let first = acquire(&p).unwrap();
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            std::process::id().to_string()
        );
        match acquire(&p) {
            Err(LockError::AlreadyRunning { pid, .. }) => assert_eq!(pid, Some(std::process::id())),
            other => panic!("expected AlreadyRunning, got {other:?}"),
        }
        drop(first);
        // Other tests in this binary spawn child processes; a child forked at the wrong moment
        // briefly shares the lock's file description, so allow a short grace period.
        let mut again = acquire(&p);
        for _ in 0..100 {
            if again.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            again = acquire(&p);
        }
        assert_eq!(again.unwrap().path(), p);
    }

    #[test]
    fn recorded_pid_and_probe_leave_the_lock_alone() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("m80d.lock");
        assert_eq!(recorded_pid(&p), None);
        assert!(!is_held(&p).unwrap(), "no file: nobody holds it");
        let lock = acquire(&p).unwrap();
        assert_eq!(recorded_pid(&p), Some(std::process::id()));
        assert!(is_held(&p).unwrap());
        // the probe did not take it: a second acquire still fails for the right reason
        assert!(matches!(acquire(&p), Err(LockError::AlreadyRunning { .. })));
        drop(lock);
        let mut held = is_held(&p).unwrap();
        for _ in 0..100 {
            if !held {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            held = is_held(&p).unwrap();
        }
        assert!(!held, "released");
        assert_eq!(recorded_pid(&p), Some(std::process::id()), "the file stays");
        let _again = acquire(&p).unwrap();
    }
}
