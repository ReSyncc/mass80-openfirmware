//! macOS calls of the lifecycle code: `getuid`, `kill` and `fcntl(F_GETPATH)`. The only module of
//! the lifecycle feature with `unsafe` on macOS (FFI through `libc`); `sys.rs` wraps it.
#![allow(unsafe_code)]

use std::ffi::{CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// The real user id of this process.
pub fn uid() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

/// SIGTERM or SIGKILL to `pid` (1..=i32::MAX, checked by the caller).
pub fn kill(pid: u32, hard: bool) -> std::io::Result<()> {
    let pid = libc::pid_t::try_from(pid).map_err(std::io::Error::other)?;
    if pid <= 0 {
        return Err(std::io::Error::other("refusing to signal a process group"));
    }
    let sig = if hard { libc::SIGKILL } else { libc::SIGTERM };
    // SAFETY: kill takes plain integers; pid > 0 names one process, never a group.
    if unsafe { libc::kill(pid, sig) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Whether `pid` exists (signal 0; EPERM means it exists but belongs to someone else).
pub fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: as in `kill`; signal 0 only checks.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The path of the file open on `fd` (`fcntl(F_GETPATH)`); None for a pipe, a socket or an error.
pub fn fd_path(fd: i32) -> Option<PathBuf> {
    let mut buf = [0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most MAXPATHLEN (= PATH_MAX) bytes, NUL included, into buf.
    let r = unsafe { libc::fcntl(fd, libc::F_GETPATH, buf.as_mut_ptr()) };
    if r == -1 {
        return None;
    }
    let s = CStr::from_bytes_until_nul(&buf).ok()?;
    let bytes = s.to_bytes();
    (!bytes.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fd_path_of_a_file() {
        use std::os::fd::AsRawFd;
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("x.log");
        let f = std::fs::File::create(&p).unwrap();
        let got = fd_path(f.as_raw_fd()).unwrap();
        assert_eq!(got.canonicalize().unwrap(), p.canonicalize().unwrap());
        assert_eq!(fd_path(-1), None);
    }
}
