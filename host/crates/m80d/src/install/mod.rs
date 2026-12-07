//! `m80d install` / `m80d uninstall`: start the service at login for the current user, for people
//! without the desktop app (the app uses `m80d login-item` / `start` / `stop`,
//! `features::lifecycle`; both write the same item, `docs/contracts/lifecycle/` README "The plist").
//!
//! | platform | mechanism | status |
//! |---|---|---|
//! | macOS | per-user launchd agent `~/Library/LaunchAgents/dev.m80.m80d.plist`, loaded with `launchctl bootstrap gui/<uid>` | implemented |
//! | Windows | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `m80d` (no admin rights needed) via `reg.exe` | implemented, **untested** |
//! | Linux | systemd user unit `~/.config/systemd/user/m80d.service` + `systemctl --user enable --now` | implemented, **untested** |
//!
//! The item runs `m80d run --log-file default --started-by login-item` plus `install`'s extra
//! arguments (macOS, Windows; Linux keeps `m80d run` + the extra arguments, its log is the journal).
//! File/command generation is pure (see the per-platform modules) and unit-tested; the actions
//! that touch the system run only from the CLI. `--dry-run` prints what would happen.

pub mod launchd;
pub mod systemd;
pub mod windows;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Install / uninstall plan: files to write or remove and commands to run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// Files to write (path, contents).
    pub write: Vec<(PathBuf, String)>,
    /// Files to remove.
    pub remove: Vec<PathBuf>,
    /// Commands to run (program, args). Failures of commands marked `true` are ignored.
    pub commands: Vec<(Vec<String>, bool)>,
}

impl Plan {
    /// Human-readable description.
    pub fn describe(&self) -> String {
        let mut s = String::new();
        for (p, c) in &self.write {
            s.push_str(&format!("write {}:\n{c}\n", p.display()));
        }
        for p in &self.remove {
            s.push_str(&format!("remove {}\n", p.display()));
        }
        for (c, ignore) in &self.commands {
            s.push_str(&format!(
                "run {}{}\n",
                c.join(" "),
                if *ignore { "   (errors ignored)" } else { "" }
            ));
        }
        s
    }

    /// Executes the plan.
    pub fn execute(&self) -> Result<(), String> {
        for (p, c) in &self.write {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            std::fs::write(p, c).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        for (c, ignore) in &self.commands {
            let st = Command::new(&c[0]).args(&c[1..]).status();
            match st {
                Ok(s) if s.success() => {}
                _ if *ignore => {}
                Ok(s) => return Err(format!("{} exited with {s}", c.join(" "))),
                Err(e) => return Err(format!("{}: {e}", c[0])),
            }
        }
        for p in &self.remove {
            if p.exists() {
                std::fs::remove_file(p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
        }
        Ok(())
    }
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| "cannot determine the home directory".into())
}

#[cfg(unix)]
fn uid() -> Result<u32, String> {
    let out = Command::new("id")
        .arg("-u")
        .output()
        .map_err(|e| format!("id -u: {e}"))?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .map_err(|e| format!("id -u: {e}"))
}

/// The login item's `m80d` arguments after the program (`docs/contracts/lifecycle/` README "The
/// plist"): `run --log-file default --started-by login-item`.
pub const LOGIN_ARGS: [&str; 5] = ["run", "--log-file", "default", "--started-by", "login-item"];

/// The app's own start (session job, spawn): `run --log-file default --started-by app`.
pub const APP_ARGS: [&str; 5] = ["run", "--log-file", "default", "--started-by", "app"];

/// `[exe] + rest`.
pub fn with_program(exe: &str, rest: &[&str]) -> Vec<String> {
    std::iter::once(exe.to_owned())
        .chain(rest.iter().map(|s| (*s).to_owned()))
        .collect()
}

/// The arguments `m80d install` writes for `exe` and its extra `run` arguments on this platform.
pub fn install_args(exe: &Path, extra_args: &[String]) -> Vec<String> {
    let exe = exe.display().to_string();
    let mut args = if cfg!(any(target_os = "macos", windows)) {
        with_program(&exe, &LOGIN_ARGS)
    } else {
        with_program(&exe, &["run"])
    };
    args.extend(extra_args.iter().cloned());
    args
}

/// Plan for installing `exe` (absolute path of the m80d binary) with optional extra `run` args.
pub fn install_plan(exe: &Path, extra_args: &[String]) -> Result<Plan, String> {
    let home = home()?;
    let args = install_args(exe, extra_args);
    if cfg!(target_os = "macos") {
        #[cfg(unix)]
        let uid = uid()?;
        #[cfg(not(unix))]
        let uid = 0;
        Ok(launchd::install_plan(&home, uid, &args))
    } else if cfg!(windows) {
        Ok(windows::install_plan(&args))
    } else {
        Ok(systemd::install_plan(&home, &args))
    }
}

/// Plan for uninstalling.
pub fn uninstall_plan() -> Result<Plan, String> {
    let home = home()?;
    if cfg!(target_os = "macos") {
        #[cfg(unix)]
        let uid = uid()?;
        #[cfg(not(unix))]
        let uid = 0;
        Ok(launchd::uninstall_plan(&home, uid))
    } else if cfg!(windows) {
        Ok(windows::uninstall_plan())
    } else {
        Ok(systemd::uninstall_plan(&home))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_args_are_the_login_items() {
        let a = install_args(
            Path::new("/Applications/MASS80 Manager.app/Contents/MacOS/m80d"),
            &["--endpoint".into(), "tcp://127.0.0.1:7880".into()],
        );
        assert_eq!(a[0], "/Applications/MASS80 Manager.app/Contents/MacOS/m80d");
        if cfg!(any(target_os = "macos", windows)) {
            assert_eq!(
                &a[1..],
                [
                    "run",
                    "--log-file",
                    "default",
                    "--started-by",
                    "login-item",
                    "--endpoint",
                    "tcp://127.0.0.1:7880"
                ]
            );
        } else {
            assert_eq!(&a[1..], ["run", "--endpoint", "tcp://127.0.0.1:7880"]);
        }
    }
}
