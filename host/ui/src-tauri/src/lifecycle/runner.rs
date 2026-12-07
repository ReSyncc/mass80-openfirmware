//! The seams to the operating system (README "Seams for tests", bridge): [`ProcessRunner`] runs the app's
//! m80d and shows files, [`Dialer`] opens IPC connections. The real implementations are [`RealRunner`]
//! and [`LocalDialer`]; tests pass a recorder answering with `fixtures/cli_*.json` and in-memory services.

use std::future::Future;
use std::io::{self, Read};
use std::path::Path;
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use m80_ipc::local::BoxStream;

/// Runs the app's m80d and shows files; tests pass a recorder answering with `fixtures/cli_*.json`.
pub trait ProcessRunner: Send + Sync + 'static {
    /// Runs `program args` to completion, at most `timeout`.
    fn run(&self, program: &Path, args: &[String], timeout: Duration) -> io::Result<RunOutput>;
    /// Starts `program args` detached (Windows, Linux), stdin and stdout null, stderr appended to `stderr_to`.
    fn spawn_detached(
        &self,
        program: &Path,
        args: &[String],
        stderr_to: &Path,
    ) -> io::Result<Box<dyn Spawned>>;
    /// Shows `path` in Finder or Explorer (Linux: opens its folder).
    fn reveal(&self, path: &Path) -> io::Result<()>;
}

/// What a finished program printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// The exit code; None when it ended by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// A process the bridge started and holds (Windows, Linux).
pub trait Spawned: Send {
    fn pid(&self) -> u32;
    /// Some once the process has ended.
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>>;
}

/// How a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitInfo {
    /// Its exit code (Windows: the full 32-bit code, so `0xC0000005` is 3221225477).
    Code(i64),
    /// The signal that ended it (Unix).
    Signal(i32),
}

/// Opens IPC connections: the real endpoint in the app, in-memory services in the Supervisor's tests
/// (so they can run on tokio's paused clock, which real sockets do not mix with).
pub trait Dialer: Send + Sync + 'static {
    /// Connects to the endpoint at `endpoint`.
    fn dial<'a>(
        &'a self,
        endpoint: &'a str,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxStream>> + Send + 'a>>;
}

/// The real endpoint: a Unix socket, a named pipe on Windows (`m80_ipc::local`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalDialer;

impl Dialer for LocalDialer {
    fn dial<'a>(
        &'a self,
        endpoint: &'a str,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxStream>> + Send + 'a>> {
        Box::pin(m80_ipc::local::connect(endpoint))
    }
}

/// The real system: `std::process`, Finder / Explorer / the desktop's opener.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealRunner;

fn read_all(r: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = r {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
}

impl ProcessRunner for RealRunner {
    fn run(&self, program: &Path, args: &[String], timeout: Duration) -> io::Result<RunOutput> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        no_window(&mut cmd);
        let mut child = cmd.spawn()?;
        // Read both pipes while waiting, so a large `diagnose` cannot fill a pipe and stall the child.
        let out = read_all(child.stdout.take());
        let err = read_all(child.stderr.take());
        let started = Instant::now();
        let status = loop {
            if let Some(st) = child.try_wait()? {
                break st;
            }
            if started.elapsed() >= timeout {
                // Our own child: ending it is ours to do.
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("{} did not finish within {timeout:?}", program.display()),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        Ok(RunOutput {
            code: status.code(),
            stdout: out.join().unwrap_or_default(),
            stderr: err.join().unwrap_or_default(),
        })
    }

    fn spawn_detached(
        &self,
        program: &Path,
        args: &[String],
        stderr_to: &Path,
    ) -> io::Result<Box<dyn Spawned>> {
        if let Some(dir) = stderr_to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(stderr_to)?;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log));
        detach(&mut cmd);
        let child = cmd.spawn()?;
        Ok(Box::new(RealSpawned(child)))
    }

    fn reveal(&self, path: &Path) -> io::Result<()> {
        let mut cmd = if cfg!(target_os = "macos") {
            let mut c = Command::new("open");
            c.arg("-R").arg(path);
            c
        } else if cfg!(windows) {
            let mut c = Command::new("explorer");
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(path.as_os_str());
            c.arg(arg);
            c
        } else {
            let mut c = Command::new("xdg-open");
            c.arg(path.parent().unwrap_or(path));
            c
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd.spawn()?;
        // The opener returns at once; reap it without making the caller wait.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

struct RealSpawned(Child);

impl Spawned for RealSpawned {
    fn pid(&self) -> u32 {
        self.0.id()
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>> {
        Ok(self.0.try_wait()?.map(exit_info))
    }
}

#[cfg(unix)]
fn exit_info(st: std::process::ExitStatus) -> ExitInfo {
    use std::os::unix::process::ExitStatusExt;
    match (st.code(), st.signal()) {
        (_, Some(sig)) => ExitInfo::Signal(sig),
        (Some(c), None) => ExitInfo::Code(i64::from(c)),
        (None, None) => ExitInfo::Code(-1),
    }
}

#[cfg(windows)]
fn exit_info(st: std::process::ExitStatus) -> ExitInfo {
    // Windows exit codes are 32-bit unsigned (NTSTATUS exceptions from 0xC0000000).
    ExitInfo::Code(i64::from(st.code().unwrap_or(-1) as u32))
}

/// The service's own process group (Unix) or a detached, windowless process (Windows), so it outlives
/// the app and a Ctrl-C in the app's terminal does not reach it (`ipc.md` §2 `m80d start` step 5).
#[cfg(unix)]
fn detach(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(windows)]
fn detach(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

/// Windows: running m80d's control subcommands shows no console window.
#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}
