//! Start at login (`docs/contracts/lifecycle/` README "Start at login", `ipc.md` §2 `m80d
//! login-item`): the [`LoginItem`] seam (gaps1 row 2's trait, moved and extended) with the macOS
//! LaunchAgent, the Windows Run value and [`Unsupported`]; the health rule; the subcommand.
//!
//! The item is written or removed, never loaded, started, unloaded or stopped: `on`, `off` and
//! `repair` change the file (the plist, the Run value) only. `status` only reads.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::install::{launchd, windows as runkey, with_program, LOGIN_ARGS};

use super::control::CmdError;
use super::env::{CommandRunner, LifecycleEnv, Platform};
use super::launchctl;

/// The login item (gaps1 row 2's trait, moved and extended).
pub trait LoginItem: Send + Sync + std::fmt::Debug + 'static {
    fn supported(&self) -> bool;
    /// Where it lives, for people (`LoginItem.path`); None when unsupported.
    fn location(&self) -> Option<String>;
    /// Its arguments, program first; None when there is no item.
    fn read(&self) -> std::io::Result<Option<Vec<String>>>;
    /// Writes it with exactly `args` (program first). Never loads, starts or stops anything.
    fn write(&self, args: &[String]) -> std::io::Result<()>;
    /// Removes it; a missing one is not an error. Never unloads or stops anything.
    fn remove(&self) -> std::io::Result<()>;
    /// The user turned it off (macOS `print-disabled`, Windows `StartupApproved`).
    fn blocked(&self) -> std::io::Result<bool>;
}

/// macOS: the plist under `home`/Library/LaunchAgents; `print-disabled` through `runner`.
#[derive(Debug, Clone)]
pub struct LaunchAgent {
    pub home: PathBuf,
    pub uid: u32,
    pub runner: Arc<dyn CommandRunner>,
}

/// Windows: the Run value through `reg.exe` run by `runner`.
#[derive(Debug, Clone)]
pub struct RunKey {
    pub runner: Arc<dyn CommandRunner>,
}

/// Everywhere else.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unsupported;

fn with_path(e: std::io::Error, path: &Path) -> std::io::Error {
    std::io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

/// Writes `text` to `path` through a temporary file in the same directory (created) and a rename.
fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| with_path(e, path))?;
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.tmp"));
    let r = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(|e| with_path(e, path))
}

impl LaunchAgent {
    /// `~/Library/LaunchAgents/dev.m80.m80d.plist`.
    pub fn plist_path(&self) -> PathBuf {
        launchd::plist_path(&self.home)
    }
}

impl LoginItem for LaunchAgent {
    fn supported(&self) -> bool {
        true
    }

    fn location(&self) -> Option<String> {
        Some(self.plist_path().display().to_string())
    }

    fn read(&self) -> std::io::Result<Option<Vec<String>>> {
        let path = self.plist_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => match launchd::program_arguments(&text) {
                Some(args) if !args.is_empty() => Ok(Some(args)),
                _ => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{}: no ProgramArguments in the plist", path.display()),
                )),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(with_path(e, &path)),
        }
    }

    fn write(&self, args: &[String]) -> std::io::Result<()> {
        write_atomically(
            &self.plist_path(),
            &launchd::plist(args, &launchd::log_path(&self.home)),
        )
    }

    fn remove(&self) -> std::io::Result<()> {
        let path = self.plist_path();
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(with_path(e, &path)),
            _ => Ok(()),
        }
    }

    fn blocked(&self) -> std::io::Result<bool> {
        // errors are ignored: a launchctl that cannot answer reports nothing as turned off
        Ok(match self.runner.run(&launchctl::print_disabled_argv(self.uid)) {
            Ok(out) if out.ok() => launchctl::parse_print_disabled(&out.stdout),
            _ => false,
        })
    }
}

impl LoginItem for RunKey {
    fn supported(&self) -> bool {
        true
    }

    fn location(&self) -> Option<String> {
        Some(format!("{}\\{}", runkey::RUN_KEY, runkey::VALUE))
    }

    fn read(&self) -> std::io::Result<Option<Vec<String>>> {
        let out = self.runner.run(&runkey::reg_query_argv(runkey::RUN_KEY))?;
        if !out.ok() {
            // `reg query` of a missing value exits 1
            return Ok(None);
        }
        Ok(runkey::reg_query_value(&out.stdout, runkey::VALUE)
            .map(|(_, data)| runkey::split_command_line(&data))
            .filter(|a| !a.is_empty()))
    }

    fn write(&self, args: &[String]) -> std::io::Result<()> {
        let argv = runkey::reg_add_argv(args);
        let r = self.runner.run(&argv);
        match &r {
            Ok(o) if o.ok() => Ok(()),
            _ => Err(std::io::Error::other(launchctl::failure_text(&argv, &r))),
        }
    }

    fn remove(&self) -> std::io::Result<()> {
        let argv = runkey::reg_delete_argv();
        let r = self.runner.run(&argv);
        match &r {
            Ok(o) if o.ok() => Ok(()),
            // a missing value is not an error; anything else that is left is
            _ if self.read()?.is_none() => Ok(()),
            _ => Err(std::io::Error::other(launchctl::failure_text(&argv, &r))),
        }
    }

    fn blocked(&self) -> std::io::Result<bool> {
        Ok(
            match self.runner.run(&runkey::reg_query_argv(runkey::APPROVED_KEY)) {
                Ok(out) if out.ok() => runkey::reg_query_value(&out.stdout, runkey::VALUE)
                    .is_some_and(|(_, data)| runkey::startup_disabled(&data)),
                _ => false,
            },
        )
    }
}

impl LoginItem for Unsupported {
    fn supported(&self) -> bool {
        false
    }

    fn location(&self) -> Option<String> {
        None
    }

    fn read(&self) -> std::io::Result<Option<Vec<String>>> {
        Ok(None)
    }

    fn write(&self, _args: &[String]) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Start at login is not supported on this system",
        ))
    }

    fn remove(&self) -> std::io::Result<()> {
        Ok(())
    }

    fn blocked(&self) -> std::io::Result<bool> {
        Ok(false)
    }
}

/// `LoginItem.health` (README "Health").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    /// No item.
    Off,
    /// It starts this m80d.
    Ok,
    /// It starts another m80d that exists.
    OtherProgram,
    /// It starts a program that does not exist (the app was moved or deleted).
    MissingProgram,
    /// The user turned it off (System Settings, Task Manager).
    Blocked,
    /// No login item on this system.
    Unsupported,
    /// Only from the app, when it has no m80d to ask.
    Unknown,
}

/// `LoginItem.mechanism`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mechanism {
    LaunchAgent,
    RunKey,
}

/// What `m80d login-item … --json` prints (`ipc.md` §2 `LoginItem`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginItemStatus {
    /// macOS and Windows only.
    pub supported: bool,
    /// The item exists now.
    pub enabled: bool,
    /// Where it lives, for people.
    pub path: Option<String>,
    /// The program it starts; null when there is no item.
    pub program: Option<String>,
    pub health: Health,
    pub mechanism: Option<Mechanism>,
}

impl LoginItemStatus {
    /// The shape for a system without a login item.
    pub fn unsupported() -> LoginItemStatus {
        LoginItemStatus {
            supported: false,
            enabled: false,
            path: None,
            program: None,
            health: Health::Unsupported,
            mechanism: None,
        }
    }

    /// For people.
    pub fn text(&self) -> String {
        let state = match self.health {
            Health::Off => "off",
            Health::Ok => "on",
            Health::OtherProgram => "on, starts another copy of m80d",
            Health::MissingProgram => "on, but its program is missing (the app was moved or deleted)",
            Health::Blocked => "turned off in the system settings",
            Health::Unsupported => "not available on this system",
            Health::Unknown => "unknown",
        };
        let mut s = format!("Start at login: {state}\n");
        if let Some(p) = &self.path {
            s.push_str(&format!("  item: {p}\n"));
        }
        if let Some(p) = &self.program {
            s.push_str(&format!("  program: {p}\n"));
        }
        s
    }
}

/// `m80d login-item [status | on | off | repair]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoginOp {
    #[default]
    Status,
    /// Write the item for this m80d with the login arguments (replacing an existing one).
    On,
    /// Remove the item.
    Off,
    /// Replace only the program of an existing item by this m80d.
    Repair,
}

fn mechanism(platform: Platform) -> Option<Mechanism> {
    match platform {
        Platform::Macos => Some(Mechanism::LaunchAgent),
        Platform::Windows => Some(Mechanism::RunKey),
        Platform::Linux => None,
    }
}

/// `program` is the asking m80d (`exe`, canonical): the same text, or a path that resolves to it.
pub fn same_program(program: &str, exe: &Path) -> bool {
    Path::new(program) == exe
        || std::fs::canonicalize(program).is_ok_and(|p| p == exe)
}

/// The item's arguments and whether its program exists, read without running anything (`m80d
/// start` does not ask whether the item is turned off: launchd refuses it then).
pub fn read_item(env: &LifecycleEnv) -> Option<(Vec<String>, bool)> {
    let args = env.login_item.read().ok()??;
    let exists = args.first().is_some_and(|p| Path::new(p).exists());
    Some((args, exists))
}

/// `login-item status`: reads; never writes. In the order of README "Health": no item → off; the
/// program does not exist → missing_program; the user turned it off → blocked; the program is this
/// m80d → ok; another m80d → other_program.
pub fn status(env: &LifecycleEnv) -> Result<LoginItemStatus, CmdError> {
    let li = env.login_item.as_ref();
    if !li.supported() {
        return Ok(LoginItemStatus::unsupported());
    }
    let path = li.location();
    let mech = mechanism(env.platform);
    let Some(args) = li.read().map_err(CmdError::io)? else {
        return Ok(LoginItemStatus {
            supported: true,
            enabled: false,
            path,
            program: None,
            health: Health::Off,
            mechanism: mech,
        });
    };
    let program = args.first().cloned().unwrap_or_default();
    let health = if !Path::new(&program).exists() {
        Health::MissingProgram
    } else if li.blocked().unwrap_or(false) {
        Health::Blocked
    } else if same_program(&program, &env.exe) {
        Health::Ok
    } else {
        Health::OtherProgram
    };
    Ok(LoginItemStatus {
        supported: true,
        enabled: true,
        path,
        program: Some(program),
        health,
        mechanism: mech,
    })
}

/// The arguments `on` writes: this m80d with `run --log-file default --started-by login-item`.
pub fn login_args(env: &LifecycleEnv) -> Vec<String> {
    with_program(&env.exe_text(), &LOGIN_ARGS)
}

/// `args` with its program replaced by this m80d (every other argument kept).
pub fn repaired_args(env: &LifecycleEnv, mut args: Vec<String>) -> Vec<String> {
    match args.first_mut() {
        Some(p) => *p = env.exe_text(),
        None => args.push(env.exe_text()),
    }
    args
}

/// `m80d login-item <op>`: the change, then the status after it. Error kinds: `unsupported` (`on`,
/// `repair` where there is no login item), `no_item` (`repair` without an item), `io`.
pub fn login_item_cmd(env: &LifecycleEnv, op: LoginOp) -> Result<LoginItemStatus, CmdError> {
    let li = env.login_item.as_ref();
    match op {
        LoginOp::Status => {}
        LoginOp::On | LoginOp::Repair if !li.supported() => return Err(CmdError::unsupported()),
        // nothing to remove where there is no login item
        LoginOp::Off if !li.supported() => {}
        LoginOp::On => li.write(&login_args(env)).map_err(CmdError::io)?,
        LoginOp::Off => li.remove().map_err(CmdError::io)?,
        LoginOp::Repair => {
            let args = li
                .read()
                .map_err(CmdError::io)?
                .ok_or_else(CmdError::no_item)?;
            li.write(&repaired_args(env, args)).map_err(CmdError::io)?;
        }
    }
    status(env)
}
