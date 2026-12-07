//! The app's environment ([`AppEnv`]), the m80d it carries, and the [`Timing`]s of README "Timings".

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The platform the app runs on (`ServiceLifecycle.app.platform`); also selects the platform rules in
/// tests (signal names, how the app starts the service).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
}

impl Platform {
    /// This build's platform (every Unix that is not macOS counts as Linux).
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

/// The app's environment; tests pass temporary directories (README "Seams for tests", bridge).
#[derive(Debug, Clone)]
pub struct AppEnv {
    pub platform: Platform,
    /// The directory of the app's executable (`Contents/MacOS` in the bundle).
    pub exe_dir: PathBuf,
    /// `$M80D_BIN`.
    pub m80d_bin: Option<PathBuf>,
    /// `$PATH`.
    pub path_var: Option<OsString>,
    /// `$M80D_SOCKET`.
    pub socket_override: Option<String>,
    /// Where `lifecycle.json` lives (Tauri's `app_config_dir`).
    pub state_dir: PathBuf,
    /// Where a service the bridge spawns writes its standard error (`m80_ipc::paths::log_file()`).
    pub spawn_stderr: PathBuf,
}

impl AppEnv {
    /// The real environment. Only `lib.rs` calls it (a grep test checks).
    pub fn real(app: &tauri::AppHandle) -> AppEnv {
        use tauri::Manager;
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.canonicalize().ok().or(Some(p)))
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let state_dir = app
            .path()
            .app_config_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("dev.m80.manager"));
        AppEnv {
            platform: Platform::current(),
            exe_dir,
            m80d_bin: std::env::var_os("M80D_BIN")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            path_var: std::env::var_os("PATH"),
            socket_override: std::env::var(m80_ipc::paths::ENV_SOCKET)
                .ok()
                .filter(|v| !v.is_empty()),
            state_dir,
            spawn_stderr: m80_ipc::paths::log_file(),
        }
    }

    /// The app's state file, `<state dir>/lifecycle.json`.
    pub fn state_file(&self) -> PathBuf {
        self.state_dir.join("lifecycle.json")
    }

    /// The m80d the app runs (README "How the app starts the service"): `$M80D_BIN` when set (as given:
    /// a developer's choice is not second-guessed), else `m80d` (`m80d.exe`) next to the app's
    /// executable, else `m80d` on `PATH`; `None` → `not_found`.
    pub fn m80d(&self) -> Option<PathBuf> {
        if let Some(b) = &self.m80d_bin {
            return Some(b.clone());
        }
        let name = match self.platform {
            Platform::Windows => "m80d.exe",
            _ => "m80d",
        };
        let next_to_app = self.exe_dir.join(name);
        if next_to_app.is_file() {
            return Some(next_to_app);
        }
        let path = self.path_var.as_ref()?;
        std::env::split_paths(path)
            .filter(|d| !d.as_os_str().is_empty())
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    }
}

/// README "Timings" (*decided by the author*); tests shorten them or run on tokio's paused clock. The
/// last three are the bridge's own polling details, not in the table.
#[derive(Debug, Clone)]
pub struct Timing {
    /// The first connection attempt at app start (and the bound of `checking`): 1 s.
    pub first_connect: Duration,
    /// `status` must answer this soon after connecting (the handshake): 5 s.
    pub handshake: Duration,
    /// Confirmation of a start: 10 s.
    pub confirm: Duration,
    /// The probe: `status` every 10 s ...
    pub probe_every: Duration,
    /// ... 5 s each ...
    pub probe_timeout: Duration,
    /// ... two misses in a row → `not_responding`.
    pub probe_misses: u32,
    /// `m80d stop --timeout-ms`: 5 s, then launchd / a signal.
    pub stop_grace: Duration,
    /// The crash loop: `crash_limit` counted ends within `crash_window`.
    pub crash_window: Duration,
    pub crash_limit: u32,
    /// macOS: how long the app waits for launchd to restart its job before it runs `m80d start`: 15 s.
    pub launchd_restart_wait: Duration,
    /// Windows, Linux: the app starts its service again this long after an unexpected end: 1 s.
    pub restart_delay: Duration,
    /// `m80d diagnose` while not running: every 5 s.
    pub diagnose_every: Duration,
    /// Reconnect while not running: every 2 s.
    pub reconnect_every: Duration,
    /// `wrong_version`: the service is re-checked every 5 s.
    pub wrong_version_recheck: Duration,
    /// `<m80d> --version` at start: 2 s.
    pub version_timeout: Duration,
    /// Several changes of the state within this long are one `m80:service` event (the last): 100 ms.
    pub event_coalesce: Duration,
    /// While a start is being confirmed: how often the bridge tries to connect and looks at its child.
    pub start_poll: Duration,
    /// While a start is being confirmed: how often `m80d diagnose` is read to see the process end
    /// (macOS has no child to wait for). Shorter than `diagnose_every` so a failed start shows at once.
    pub start_diagnose_every: Duration,
    /// How long a control subcommand (`login-item`, `start`, `diagnose`) may take.
    pub command_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            first_connect: Duration::from_secs(1),
            handshake: Duration::from_secs(5),
            confirm: Duration::from_secs(10),
            probe_every: Duration::from_secs(10),
            probe_timeout: Duration::from_secs(5),
            probe_misses: 2,
            stop_grace: Duration::from_secs(5),
            crash_window: Duration::from_secs(60),
            crash_limit: 3,
            launchd_restart_wait: Duration::from_secs(15),
            restart_delay: Duration::from_secs(1),
            diagnose_every: Duration::from_secs(5),
            reconnect_every: Duration::from_secs(2),
            wrong_version_recheck: Duration::from_secs(5),
            version_timeout: Duration::from_secs(2),
            event_coalesce: Duration::from_millis(100),
            start_poll: Duration::from_millis(250),
            start_diagnose_every: Duration::from_secs(1),
            command_timeout: Duration::from_secs(10),
        }
    }
}
