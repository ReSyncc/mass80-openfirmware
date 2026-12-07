//! Everything the control subcommands (`m80d login-item`, `start`, `stop`, `diagnose`) and the
//! process-level code touch on the real system, behind one value ([`LifecycleEnv`]) so tests run
//! them with temporary directories, a recording [`CommandRunner`] and a fake [`Spawner`]
//! (`docs/contracts/lifecycle/` README "Seams for tests"). [`LifecycleEnv::real`] is the real system;
//! only `main.rs` calls it (a grep test).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::Config;
use crate::install::launchd;

use super::login_item::{LaunchAgent, LoginItem, RunKey, Unsupported};

/// The platform the subcommands act for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// launchd: the LaunchAgent login item, the session job, `launchctl list`.
    Macos,
    /// The Run value; no launchd.
    Windows,
    /// No login item in the app (`m80d install` writes a systemd unit); no launchd.
    Linux,
}

impl Platform {
    /// The platform this build runs on (every Unix but macOS counts as Linux).
    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

/// Everything the control subcommands and the process-level code touch on the real system.
#[derive(Debug, Clone)]
pub struct LifecycleEnv {
    pub platform: Platform,
    pub home: PathBuf,
    pub uid: Option<u32>,
    /// Exit record, lock, session plist.
    pub data_dir: PathBuf,
    /// What `--log-file default` means.
    pub log_file: PathBuf,
    pub config_path: PathBuf,
    /// `Diagnosis.endpoint`: the config's `[ipc] path` when the config is valid and sets one, else
    /// `$M80D_SOCKET`, else the platform default.
    pub endpoint: String,
    /// This m80d, canonical.
    pub exe: PathBuf,
    pub runner: Arc<dyn CommandRunner>,
    pub spawner: Arc<dyn Spawner>,
    pub login_item: Arc<dyn LoginItem>,
}

/// The endpoint the subcommands talk to for the config at `config_path`: its `[ipc] path` when the
/// config is valid and sets one, else the client rule (`m80_ipc::paths::endpoint(None)`).
pub fn endpoint_for(config_path: &Path) -> String {
    match Config::load(config_path) {
        Ok(c) => c.ipc_path(),
        Err(_) => m80_ipc::paths::endpoint(None),
    }
}

fn home_dir() -> std::io::Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()))
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("cannot determine the home directory"))
}

impl LifecycleEnv {
    /// The real system. Only `main.rs` calls it (a grep test).
    pub fn real() -> std::io::Result<LifecycleEnv> {
        let platform = Platform::current();
        let home = home_dir()?;
        let uid = super::sys::uid();
        let exe = std::env::current_exe()?;
        let exe = exe.canonicalize().unwrap_or(exe);
        let runner: Arc<dyn CommandRunner> = Arc::new(SystemRunner);
        let login_item: Arc<dyn LoginItem> = match (platform, uid) {
            (Platform::Macos, Some(uid)) => Arc::new(LaunchAgent {
                home: home.clone(),
                uid,
                runner: runner.clone(),
            }),
            (Platform::Windows, _) => Arc::new(RunKey {
                runner: runner.clone(),
            }),
            _ => Arc::new(Unsupported),
        };
        let config_path = Config::default_path();
        Ok(LifecycleEnv {
            platform,
            home,
            uid,
            data_dir: m80_ipc::paths::data_dir(),
            log_file: m80_ipc::paths::log_file(),
            endpoint: endpoint_for(&config_path),
            config_path,
            exe,
            runner,
            spawner: Arc::new(SystemSpawner),
            login_item,
        })
    }

    /// The same with another config file (`m80d --config PATH <subcommand>`); the endpoint follows it.
    pub fn with_config(mut self, path: PathBuf) -> LifecycleEnv {
        self.endpoint = endpoint_for(&path);
        self.config_path = path;
        self
    }

    /// The instance lock file, `<data dir>/m80d.lock`.
    pub fn lock_path(&self) -> PathBuf {
        self.data_dir.join("m80d.lock")
    }

    /// The exit record, `<data dir>/m80d.exit.json`.
    pub fn exit_record_path(&self) -> PathBuf {
        super::exit::record_path(&self.lock_path())
    }

    /// The session job's plist, `<data dir>/launchd/dev.m80.m80d.plist`.
    pub fn session_plist_path(&self) -> PathBuf {
        launchd::session_plist_path(&self.data_dir)
    }

    /// The log file the plists name (`StandardErrorPath`): `~/Library/Logs/m80d.log`.
    pub fn plist_log_path(&self) -> PathBuf {
        launchd::log_path(&self.home)
    }

    /// This m80d as text (`ProgramArguments[0]`, the Run value's program).
    pub fn exe_text(&self) -> String {
        self.exe.display().to_string()
    }
}

/// What a command printed and how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit code; None when ended by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    /// Exit code 0.
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// An output with `code` and `stdout`, nothing on standard error (tests).
    pub fn new(code: i32, stdout: &str) -> CommandOutput {
        CommandOutput {
            code: Some(code),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }
}

/// Runs `argv` (launchctl, reg) to completion.
pub trait CommandRunner: Send + Sync + std::fmt::Debug + 'static {
    fn run(&self, argv: &[String]) -> std::io::Result<CommandOutput>;
}

/// Starts and signals processes.
pub trait Spawner: Send + Sync + std::fmt::Debug + 'static {
    /// Starts `argv` detached, stdin and stdout null, stderr appended to `stderr_to`; returns its pid.
    fn spawn_detached(&self, argv: &[String], stderr_to: &Path) -> std::io::Result<u32>;
    /// SIGTERM (`kill` false) or SIGKILL; Windows: TerminateProcess either way.
    fn signal(&self, pid: u32, kill: bool) -> std::io::Result<()>;
    fn alive(&self, pid: u32) -> bool;
}

/// The real [`CommandRunner`]: the program on `PATH`, standard input closed.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&self, argv: &[String]) -> std::io::Result<CommandOutput> {
        let (prog, args) = argv
            .split_first()
            .ok_or_else(|| std::io::Error::other("empty command"))?;
        let out = std::process::Command::new(prog)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()?;
        Ok(CommandOutput {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

/// The real [`Spawner`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemSpawner;

/// Opens `path` for appending (created with its directory; 0600 on Unix).
pub(crate) fn open_append(path: &Path) -> std::io::Result<std::fs::File> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)
}

impl Spawner for SystemSpawner {
    fn spawn_detached(&self, argv: &[String], stderr_to: &Path) -> std::io::Result<u32> {
        let (prog, args) = argv
            .split_first()
            .ok_or_else(|| std::io::Error::other("empty command"))?;
        let err = open_append(stderr_to)?;
        let mut cmd = std::process::Command::new(prog);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(err);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        #[cfg(windows)]
        {
            // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
            std::os::windows::process::CommandExt::creation_flags(
                &mut cmd,
                0x0000_0008 | 0x0000_0200 | 0x0800_0000,
            );
        }
        // The child is not waited for: it outlives this process (`m80d start` exits at once).
        let child = cmd.spawn()?;
        Ok(child.id())
    }

    fn signal(&self, pid: u32, kill: bool) -> std::io::Result<()> {
        super::sys::signal(pid, kill)
    }

    fn alive(&self, pid: u32) -> bool {
        super::sys::alive(pid)
    }
}
