//! How `m80d run` ends (`docs/contracts/lifecycle/` README "How m80d ends"): the exit record
//! `<lock file's directory>/m80d.exit.json` ([`ExitRecord`]) written atomically before every exit
//! m80d controls, and the panic hook that writes it for a panic. A crash by a signal writes nothing
//! (the exit status says it). A record that cannot be written is logged at warn and ignored.
//! Written by `main.rs`'s process code only; never by a test service.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use m80_ipc::api::service::{ExitReason, ExitRecord, EXIT_MESSAGE_MAX, EXIT_RECORD_VERSION};

use super::log_tail::cut_utf8;

/// The record's file name.
pub const FILE_NAME: &str = "m80d.exit.json";

/// The exit record next to the lock file at `lock`.
pub fn record_path(lock: &Path) -> PathBuf {
    match lock.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d.join(FILE_NAME),
        None => PathBuf::from(FILE_NAME),
    }
}

/// Wall clock, Unix ms.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Why `m80d run` ends (everything of the record but the process facts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEnd {
    pub reason: ExitReason,
    /// The full text, as logged (`m80d: <message>`).
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub holder_pid: Option<u32>,
}

impl RunEnd {
    /// An end with `reason` and `message`, nothing else.
    pub fn new(reason: ExitReason, message: impl Into<String>) -> RunEnd {
        RunEnd {
            reason,
            message: message.into(),
            file: None,
            line: None,
            holder_pid: None,
        }
    }

    /// The process exit code.
    pub fn code(&self) -> i32 {
        self.reason.code()
    }

    /// The record of this process (`pid`, the version of this build) for this end.
    pub fn record(&self, started_ms: u64) -> ExitRecord {
        ExitRecord {
            v: EXIT_RECORD_VERSION,
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").into(),
            started_ms,
            ended_ms: now_ms(),
            code: self.code(),
            reason: self.reason,
            message: cut_utf8(&self.message, EXIT_MESSAGE_MAX).to_owned(),
            file: self.file.clone(),
            line: self.line,
            holder_pid: self.holder_pid,
        }
    }
}

/// Writes `r` to `path` atomically (a temporary file in the same directory, then a rename; the
/// directory is created).
pub fn write(path: &Path, r: &ExitRecord) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    if !dir.as_os_str().is_empty() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = dir.join(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
    let text = serde_json::to_string_pretty(r).map_err(std::io::Error::other)?;
    let res = std::fs::write(&tmp, text + "\n").and_then(|()| std::fs::rename(&tmp, path));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// [`write`], logging a failure at warn (and nothing else).
pub fn write_or_warn(path: &Path, r: &ExitRecord) {
    if let Err(e) = write(path, r) {
        tracing::warn!(path = %path.display(), error = %e, "cannot write the exit record");
    }
}

/// The record at `path`; None when absent or unreadable.
pub fn read(path: &Path) -> Option<ExitRecord> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// `panic: <message> at <file>:<line>:<col>`.
pub fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let what = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("Box<dyn Any>");
    match info.location() {
        Some(l) => format!("panic: {what} at {}:{}:{}", l.file(), l.line(), l.column()),
        None => format!("panic: {what}"),
    }
}

/// Installs the panic hook of `m80d run` (first thing in `run`): it logs `panic: <message> at
/// <file>:<line>:<col>` at error level and writes the record (reason `panic`, code 101) to
/// `record_path`, then runs the previous hook (the default one prints to standard error).
///
/// A panic in a task the runtime catches runs the hook too; the process then goes on, and its
/// next exit replaces the record.
pub fn install_panic_hook(record_path: PathBuf, started_ms: u64) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = panic_message(info);
        tracing::error!(target: "m80d::features::lifecycle", "{message}");
        write_or_warn(
            &record_path,
            &RunEnd::new(ExitReason::Panic, message).record(started_ms),
        );
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_next_to_the_lock() {
        assert_eq!(
            record_path(Path::new("/x/y/m80d.lock")),
            PathBuf::from("/x/y/m80d.exit.json")
        );
        assert_eq!(record_path(Path::new("m80d.lock")), PathBuf::from("m80d.exit.json"));
    }

    #[test]
    fn written_atomically_and_read_back() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("sub").join(FILE_NAME);
        let mut end = RunEnd::new(ExitReason::AlreadyRunning, "é".repeat(2000));
        end.holder_pid = Some(4100);
        let r = end.record(1);
        assert_eq!((r.code, r.v, r.pid), (3, 1, std::process::id()));
        assert_eq!(r.message.len(), 2048, "cut at a character boundary");
        write(&p, &r).unwrap();
        assert_eq!(read(&p), Some(r));
        let names: Vec<_> = std::fs::read_dir(p.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [FILE_NAME], "no temporary file is left");
        std::fs::write(&p, "{not json").unwrap();
        assert_eq!(read(&p), None);
        assert_eq!(read(&t.path().join("none.json")), None);
    }

    /// The panic hook's record and log line, in a child process (the hook is process-wide): this
    /// test runs itself again with `M80D_TEST_PANIC_RECORD` set; the child installs the hook and
    /// panics.
    #[test]
    fn panic_hook_writes_the_record() {
        const VAR: &str = "M80D_TEST_PANIC_RECORD";
        if let Some(p) = std::env::var_os(VAR) {
            install_panic_hook(PathBuf::from(p), 1234);
            let v: Vec<u8> = std::hint::black_box(vec![]);
            let first = v[std::hint::black_box(0)]; // index out of bounds
            println!("unreachable: {first}");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join(FILE_NAME);
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "features::lifecycle::exit::tests::panic_hook_writes_the_record",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(VAR, &p)
            .output()
            .unwrap();
        assert!(!out.status.success(), "the child test panicked");
        let r = read(&p).unwrap_or_else(|| {
            panic!("no record; child said {}", String::from_utf8_lossy(&out.stderr))
        });
        assert_eq!((r.reason, r.code, r.started_ms), (ExitReason::Panic, 101, 1234));
        assert!(
            r.message.starts_with("panic: index out of bounds: the len is 0 but the index is 0 at ")
                && r.message.contains("lifecycle/exit.rs:"),
            "{}",
            r.message
        );
        assert_ne!(r.pid, std::process::id(), "the child's pid");
        // the previous (default) hook still ran
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("index out of bounds"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
