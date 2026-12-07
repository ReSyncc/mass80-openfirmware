//! The lifecycle code's few calls into the operating system, safe on every platform: the user id,
//! signalling and probing a process, the file standard error goes to, and (Windows) leaving a
//! console. The `unsafe` FFI is in `macos.rs` and `windows.rs` only; Linux and the Windows process
//! calls use `/proc` and the system's own commands (`kill`, `taskkill`, `tasklist`), so no other
//! dependency is needed.

use std::path::{Path, PathBuf};

/// The user id (`gui/<uid>` for launchctl): macOS only.
pub fn uid() -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        Some(super::macos::uid())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// A pid that may be signalled: never 0 (the process group) or one that would be negative.
fn checked(pid: u32) -> std::io::Result<u32> {
    if pid == 0 || i32::try_from(pid).is_err() {
        return Err(std::io::Error::other(format!("refusing to signal pid {pid}")));
    }
    Ok(pid)
}

/// SIGTERM (`kill` false) or SIGKILL to `pid`; Windows: TerminateProcess (`taskkill /F`) either way.
pub fn signal(pid: u32, kill: bool) -> std::io::Result<()> {
    let pid = checked(pid)?;
    #[cfg(target_os = "macos")]
    {
        super::macos::kill(pid, kill)
    }
    #[cfg(windows)]
    {
        let _ = kill;
        run_ok(&["taskkill", "/PID", &pid.to_string(), "/F"])
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        run_ok(&["kill", if kill { "-KILL" } else { "-TERM" }, &pid.to_string()])
    }
}

/// Whether a process `pid` exists.
pub fn alive(pid: u32) -> bool {
    if checked(pid).is_err() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        super::macos::alive(pid)
    }
    #[cfg(windows)]
    {
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .stdin(std::process::Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
            .unwrap_or(false)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Path::new("/proc").join(pid.to_string()).exists()
    }
}

#[cfg(not(target_os = "macos"))]
fn run_ok(argv: &[&str]) -> std::io::Result<()> {
    let st = std::process::Command::new(argv[0])
        .args(&argv[1..])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if st.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("{} exited with {st}", argv.join(" "))))
    }
}

/// The regular file standard error is written to (README "The log", L3: macOS
/// `fcntl(F_GETPATH)`, Linux `/proc/self/fd/2`); None for a terminal, a pipe or nothing, and on
/// Windows.
pub fn stderr_file() -> Option<String> {
    let p = stderr_path()?;
    regular_file(&p).then(|| p.display().to_string())
}

fn regular_file(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file())
}

#[cfg(target_os = "macos")]
fn stderr_path() -> Option<PathBuf> {
    super::macos::fd_path(2)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn stderr_path() -> Option<PathBuf> {
    std::fs::read_link("/proc/self/fd/2").ok()
}

#[cfg(windows)]
fn stderr_path() -> Option<PathBuf> {
    None
}

/// Windows: frees the console when this process is the only one attached to it (`m80d run
/// --log-file …` started from the Run value at login), so the console window goes away. Elsewhere
/// nothing. Returns whether a console was freed.
pub fn detach_console() -> bool {
    #[cfg(windows)]
    {
        super::windows::detach_console()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_pids_that_would_signal_groups() {
        assert!(signal(0, false).is_err());
        assert!(signal(u32::MAX, false).is_err(), "would be -1: every process");
        assert!(!alive(0));
        assert!(!alive(u32::MAX));
    }

    #[cfg(unix)]
    #[test]
    fn alive_sees_this_process() {
        assert!(alive(std::process::id()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn uid_is_known_on_macos() {
        assert!(uid().is_some());
    }
}
