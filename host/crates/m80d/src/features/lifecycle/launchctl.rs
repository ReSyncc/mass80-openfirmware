//! Reading and driving launchd (`docs/contracts/lifecycle/` README "Reading launchd"): the only
//! `launchctl` commands the lifecycle code runs (`fixtures/launchd_commands.json`), and the parsers
//! of `launchctl list` and `launchctl print-disabled` (`fixtures/launchctl_cases.json`).
//! `launchctl print` is never used: its output "is not API".

use serde::{Deserialize, Serialize};

use crate::install::launchd::LABEL;

use super::env::{CommandRunner, LifecycleEnv};

/// launchd's last exit status of a job: an exit code, or the signal that ended it (`launchctl
/// list` prints a negative number for a signal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastExit {
    Code(i32),
    Signal(u32),
}

/// The job `dev.m80.m80d` as `launchctl list` shows it (`Diagnosis.launchd`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchdJob {
    /// Always `dev.m80.m80d`.
    pub label: String,
    /// The label is in the list.
    pub loaded: bool,
    /// Its running process; None when not running.
    pub pid: Option<u32>,
    /// Its last exit status; None when it never exited.
    pub last_exit: Option<LastExit>,
}

impl LaunchdJob {
    /// Not in the list.
    pub fn not_loaded() -> LaunchdJob {
        LaunchdJob {
            label: LABEL.into(),
            loaded: false,
            pid: None,
            last_exit: None,
        }
    }
}

/// Parses `launchctl list` (no label argument): three tab-separated columns PID, Status, Label; the
/// line whose label is exactly `dev.m80.m80d` is used.
pub fn parse_list(stdout: &str) -> LaunchdJob {
    for line in stdout.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 3 || cols[2] != LABEL {
            continue;
        }
        let pid = cols[0].trim().parse().ok();
        let last_exit = match cols[1].trim() {
            "-" => None,
            s => s.parse::<i64>().ok().map(|n| {
                if n < 0 {
                    LastExit::Signal(u32::try_from(-n).unwrap_or(u32::MAX))
                } else {
                    LastExit::Code(i32::try_from(n).unwrap_or(i32::MAX))
                }
            }),
        };
        return LaunchdJob {
            label: LABEL.into(),
            loaded: true,
            pid,
            last_exit,
        };
    }
    LaunchdJob::not_loaded()
}

/// Parses `launchctl print-disabled gui/<uid>`: in the `disabled services` block, `"dev.m80.m80d"
/// => disabled` (or `=> true` on older systems) means the user turned it off; absent means enabled.
pub fn parse_print_disabled(stdout: &str) -> bool {
    let mut inside = false;
    let quoted = format!("\"{LABEL}\"");
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.starts_with("disabled services = {") {
            inside = true;
            continue;
        }
        if inside && line == "}" {
            inside = false;
            continue;
        }
        if inside && line.starts_with(&quoted) {
            let value = line
                .split_once("=>")
                .map(|(_, v)| v.trim())
                .unwrap_or("");
            return value == "disabled" || value == "true";
        }
    }
    false
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

/// `launchctl list`.
pub fn list_argv() -> Vec<String> {
    argv(&["launchctl", "list"])
}

/// `launchctl bootout gui/<uid>/dev.m80.m80d`.
pub fn bootout_argv(uid: u32) -> Vec<String> {
    vec![
        "launchctl".into(),
        "bootout".into(),
        format!("gui/{uid}/{LABEL}"),
    ]
}

/// `launchctl bootstrap gui/<uid> <plist>`.
pub fn bootstrap_argv(uid: u32, plist: &str) -> Vec<String> {
    vec![
        "launchctl".into(),
        "bootstrap".into(),
        format!("gui/{uid}"),
        plist.into(),
    ]
}

/// `launchctl print-disabled gui/<uid>`.
pub fn print_disabled_argv(uid: u32) -> Vec<String> {
    vec![
        "launchctl".into(),
        "print-disabled".into(),
        format!("gui/{uid}"),
    ]
}

/// The job as `launchctl list` shows it now; not loaded when the command fails (no launchd to ask).
pub fn job(runner: &dyn CommandRunner) -> LaunchdJob {
    match runner.run(&list_argv()) {
        Ok(out) if out.ok() => parse_list(&out.stdout),
        _ => LaunchdJob::not_loaded(),
    }
}

/// `Diagnosis.launchd`: [`job`] on macOS with a user id while the label is loaded; None elsewhere
/// and when it is not in the list (`fixtures/cli_diagnose_already_running.json`: null on macOS for
/// a service launchd does not run; a not-loaded job carries nothing else).
pub fn job_of(env: &LifecycleEnv) -> Option<LaunchdJob> {
    (env.platform == super::env::Platform::Macos && env.uid.is_some())
        .then(|| job(env.runner.as_ref()))
        .filter(|j| j.loaded)
}

/// The text of a failed command, for an error message.
pub fn failure_text(argv: &[String], r: &std::io::Result<super::env::CommandOutput>) -> String {
    match r {
        Ok(o) => {
            let msg = o.stderr.trim();
            let msg = if msg.is_empty() { o.stdout.trim() } else { msg };
            match o.code {
                Some(c) => format!("{} exited with {c}: {msg}", argv.join(" ")),
                None => format!("{} ended by a signal: {msg}", argv.join(" ")),
            }
        }
        Err(e) => format!("{}: {e}", argv[0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_edge_cases() {
        assert_eq!(parse_list(""), LaunchdJob::not_loaded());
        // the header is skipped even when it names the label; garbage pids read as not running
        let j = parse_list("PID\tStatus\tLabel\nx\t0\tdev.m80.m80d\n");
        assert!(j.loaded);
        assert_eq!(j.pid, None);
        assert_eq!(j.last_exit, Some(LastExit::Code(0)));
    }

    #[test]
    fn print_disabled_outside_the_block_is_ignored() {
        let out = "login item associations = {\n\t\"dev.m80.m80d\" => disabled\n}\n";
        assert!(!parse_print_disabled(out));
    }
}
