//! Where the IPC endpoint lives.
//!
//! Resolution order: explicit override (CLI flag / config) → `M80D_SOCKET` environment variable →
//! platform default:
//!
//! | platform | default |
//! |---|---|
//! | macOS | `~/Library/Application Support/dev.m80.m80d/m80d.sock` (falls back to `/tmp/m80d-$USER.sock` if that path exceeds the 103-byte `sun_path` limit) |
//! | Linux | `$XDG_RUNTIME_DIR/m80d.sock`, else `/tmp/m80d-$USER/m80d.sock` |
//! | Windows | `\\.\pipe\m80d-%USERNAME%` |
//!
//! Also the service's per-user directories ([`data_dir`], [`config_dir`]) and its log file
//! ([`log_file`]).

use std::path::PathBuf;

/// Environment variable overriding the endpoint path.
pub const ENV_SOCKET: &str = "M80D_SOCKET";

/// `directories` project identifiers: qualifier, organisation, application.
pub const PROJECT: (&str, &str, &str) = ("dev", "m80", "m80d");

/// Longest Unix socket path we create (`sun_path` is 104 bytes on macOS, 108 on Linux).
pub const MAX_UNIX_PATH: usize = 103;

/// Per-user application directories (`None` if the home directory cannot be determined).
pub fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from(PROJECT.0, PROJECT.1, PROJECT.2)
}

fn user_name() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "default".into())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
        .collect()
}

/// The endpoint path: `override_path` if given, else `$M80D_SOCKET`, else the platform default.
pub fn endpoint(override_path: Option<&str>) -> String {
    if let Some(p) = override_path.filter(|p| !p.is_empty()) {
        return p.to_owned();
    }
    if let Ok(p) = std::env::var(ENV_SOCKET) {
        if !p.is_empty() {
            return p;
        }
    }
    default_endpoint()
}

/// Platform default endpoint path.
#[cfg(windows)]
pub fn default_endpoint() -> String {
    format!(r"\\.\pipe\m80d-{}", user_name())
}

/// Platform default endpoint path.
#[cfg(target_os = "macos")]
pub fn default_endpoint() -> String {
    let fallback = format!("/tmp/m80d-{}.sock", user_name());
    match project_dirs() {
        Some(d) => {
            let p = d.data_dir().join("m80d.sock");
            let s = p.to_string_lossy().into_owned();
            if s.len() <= MAX_UNIX_PATH {
                s
            } else {
                fallback
            }
        }
        None => fallback,
    }
}

/// Platform default endpoint path.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn default_endpoint() -> String {
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(rt).join("m80d.sock");
        let s = p.to_string_lossy().into_owned();
        if s.len() <= MAX_UNIX_PATH {
            return s;
        }
    }
    format!("/tmp/m80d-{}/m80d.sock", user_name())
}

/// Per-user data directory (lock file, plugin store). Falls back to a temp-dir subdirectory.
pub fn data_dir() -> PathBuf {
    project_dirs()
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join(format!("m80d-{}", user_name())))
}

/// Per-user config directory.
pub fn config_dir() -> PathBuf {
    project_dirs()
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(data_dir)
}

/// The service's log file, what `m80d run --log-file default` writes (`docs/contracts/lifecycle/`
/// README "The log", L1):
///
/// | platform | file |
/// |---|---|
/// | macOS | `~/Library/Logs/m80d.log` (the login item's `StandardErrorPath` too) |
/// | Windows | `%LOCALAPPDATA%\m80\m80d.log` |
/// | Linux | `$XDG_STATE_HOME/m80d.log`, else `~/.local/state/m80d.log` |
///
/// Falls back to `<temp dir>/m80d-<user>/m80d.log` when the home directory cannot be determined.
pub fn log_file() -> PathBuf {
    let fallback = || {
        std::env::temp_dir()
            .join(format!("m80d-{}", user_name()))
            .join("m80d.log")
    };
    let Some(base) = directories::BaseDirs::new() else {
        return fallback();
    };
    log_file_in(&base).unwrap_or_else(fallback)
}

#[cfg(target_os = "macos")]
fn log_file_in(base: &directories::BaseDirs) -> Option<PathBuf> {
    Some(base.home_dir().join("Library/Logs/m80d.log"))
}

#[cfg(windows)]
fn log_file_in(base: &directories::BaseDirs) -> Option<PathBuf> {
    Some(base.data_local_dir().join("m80").join("m80d.log"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn log_file_in(base: &directories::BaseDirs) -> Option<PathBuf> {
    // `state_dir` is $XDG_STATE_HOME (absolute) or ~/.local/state.
    Some(
        base.state_dir()
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| base.home_dir().join(".local/state"))
            .join("m80d.log"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_wins() {
        assert_eq!(endpoint(Some("/x/y.sock")), "/x/y.sock");
    }

    #[test]
    fn default_is_reasonable() {
        let d = default_endpoint();
        #[cfg(windows)]
        assert!(d.starts_with(r"\\.\pipe\m80d-"));
        #[cfg(unix)]
        {
            assert!(d.ends_with(".sock"));
            assert!(d.len() <= MAX_UNIX_PATH);
        }
    }

    #[test]
    fn log_file_is_where_the_contract_says() {
        let p = log_file();
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("m80d.log"));
        #[cfg(target_os = "macos")]
        assert!(p.ends_with("Library/Logs/m80d.log"), "{}", p.display());
        #[cfg(windows)]
        assert!(p.ends_with(r"m80\m80d.log"), "{}", p.display());
    }

    #[test]
    fn user_name_is_sanitised() {
        assert!(user_name()
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)));
    }
}
