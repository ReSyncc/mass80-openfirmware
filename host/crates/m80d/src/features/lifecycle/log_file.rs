//! m80d's own log file (`m80d run --log-file <PATH|default>`, `docs/contracts/lifecycle/` README
//! "The log", L1–L2): the built `tracing` format without colours, appended to the file; its
//! directory is created, on Unix the file is 0600. When the file passes 10 MiB (at open and while
//! writing) it is renamed to `<name>.1` (replacing the previous `.1`) and a new file starts, so at
//! most about 20 MiB are kept. Written by `main.rs`'s process code only, never by a test service.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// The size at which the file is rotated.
pub const ROTATE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug)]
struct State {
    path: PathBuf,
    file: File,
    len: u64,
    max: u64,
}

/// The log file; cheap to clone (one shared file). A `tracing_subscriber` writer
/// ([`tracing_subscriber::fmt::MakeWriter`]), and [`LogFile::write_line`] for the lines written
/// before the subscriber exists (`m80d: <message>`).
#[derive(Debug, Clone)]
pub struct LogFile {
    state: Arc<Mutex<State>>,
}

/// `<name>.1` next to `path`.
pub fn rotated_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{name}.1"))
}

fn open_file(path: &Path) -> std::io::Result<File> {
    let f = super::env::open_append(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(f)
}

impl State {
    fn rotate(&mut self) {
        // On failure keep writing to the file there is (nothing to report it to but the log).
        if std::fs::rename(&self.path, rotated_path(&self.path)).is_ok() {
            if let Ok(f) = open_file(&self.path) {
                self.file = f;
                self.len = 0;
            }
        }
    }

    fn write(&mut self, buf: &[u8]) -> std::io::Result<()> {
        self.file.write_all(buf)?;
        self.len += buf.len() as u64;
        if self.len > self.max {
            self.rotate();
        }
        Ok(())
    }
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl LogFile {
    /// Opens (creates) the log file at `path`, rotating at [`ROTATE_BYTES`].
    pub fn open(path: &Path) -> std::io::Result<LogFile> {
        LogFile::open_with_limit(path, ROTATE_BYTES)
    }

    /// [`LogFile::open`] with another rotation size (tests).
    pub fn open_with_limit(path: &Path, max: u64) -> std::io::Result<LogFile> {
        let mut file = open_file(path)?;
        let mut len = file.metadata()?.len();
        if len > max {
            std::fs::rename(path, rotated_path(path))?;
            file = open_file(path)?;
            len = 0;
        }
        Ok(LogFile {
            state: Arc::new(Mutex::new(State {
                path: path.to_path_buf(),
                file,
                len,
                max,
            })),
        })
    }

    /// The file.
    pub fn path(&self) -> PathBuf {
        lock(&self.state).path.clone()
    }

    /// Appends `line` and a newline (errors ignored: there is nowhere else to say it).
    pub fn write_line(&self, line: &str) {
        let mut s = lock(&self.state);
        let _ = s.write(format!("{line}\n").as_bytes());
    }
}

/// One write to the log file ([`tracing_subscriber::fmt::MakeWriter`] for [`LogFile`]).
#[derive(Debug)]
pub struct LogWriter {
    state: Arc<Mutex<State>>,
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        lock(&self.state).write(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        lock(&self.state).file.flush()
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogFile {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> LogWriter {
        LogWriter {
            state: self.state.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::fmt::MakeWriter;

    #[test]
    fn appends_creates_its_directory_and_rotates() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("logs/sub/m80d.log");
        let log = LogFile::open_with_limit(&p, 100).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        log.write_line("m80d: first");
        let mut w = log.make_writer();
        w.write_all(&[b'x'; 60]).unwrap();
        assert!(!rotated_path(&p).exists(), "12 + 60 bytes: under the limit");
        w.write_all(b"\n").unwrap();
        // 73 bytes; the next write passes 100 and rotates after itself
        w.write_all(&[b'y'; 40]).unwrap();
        assert_eq!(
            std::fs::read(rotated_path(&p)).unwrap().len(),
            12 + 61 + 40,
            "the full file moved to .1"
        );
        assert_eq!(std::fs::read(&p).unwrap().len(), 0, "a new file started");
        log.write_line("after");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "after\n");
        // reopened past the limit: rotated at open, replacing the previous .1
        std::fs::write(&p, vec![b'z'; 150]).unwrap();
        let log = LogFile::open_with_limit(&p, 100).unwrap();
        assert_eq!(std::fs::read(rotated_path(&p)).unwrap(), vec![b'z'; 150]);
        assert_eq!(std::fs::metadata(&p).unwrap().len(), 0);
        assert_eq!(log.path(), p);
    }

    #[test]
    fn an_unwritable_place_fails_to_open() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("plain");
        std::fs::write(&file, "x").unwrap();
        // a path below a regular file cannot exist
        assert!(LogFile::open(&file.join("m80d.log")).is_err());
    }
}
