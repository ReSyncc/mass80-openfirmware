//! Failure details and the keyboard's reasons (contract README "Action types", "The keyboard's
//! reasons", amended 2026-11-15).
//!
//! A failed or refused run has two texts: the **detail** (`deck.log`, `deck.test`, the `result`
//! notification: the code, the signal, the step, the system's own message) and the **reason** the
//! keyboard shows in its toast (short, lower case). The reason is decided where the failure is
//! known — not parsed back out of the detail — so a plugin type's detail that happens to read like
//! one of ours ("exit code 1") is passed as it is.

use m80_proto::chan::deck::{cut, TEXT_MAX};

use super::glyphs;

/// Longest log / IPC detail, in bytes (ipc.md "LogEntry").
pub const DETAIL_MAX: usize = 200;

/// The refusal details of "Running a press", in the order of its checks.
pub mod refusal {
    /// The id is not a button of the configuration.
    pub const NOT_CONFIGURED: &str = "not configured";
    /// The button has no action.
    pub const NO_ACTION: &str = "no action";
    /// The button came from an imported profile and was not tested here.
    pub const NOT_TESTED: &str = "not tested on this computer";
    /// The computer is locked.
    pub const LOCKED: &str = "computer locked";
    /// A run of this button has not ended.
    pub const STILL_RUNNING: &str = "still running";
    /// The action's type is not available (a plugin type not loaded).
    pub const NOT_AVAILABLE: &str = "action not available";
}

/// Why a run failed or was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// For the log and the app.
    pub detail: String,
    /// For the keyboard's toast (before the glyph replacement and the 48-byte cut); `""` sends no
    /// reason.
    pub reason: String,
}

impl Failure {
    /// A failure whose reason is the keyboard's form of one of the service's own details (the
    /// table of "The keyboard's reasons"; texts not in the table are passed as they are: an OS
    /// message, "cannot open <target>").
    pub fn ours(detail: impl Into<String>) -> Failure {
        let detail = detail.into();
        let reason = keyboard_reason(&detail).to_owned();
        Failure { detail, reason }
    }

    /// A process that exited with `code`.
    pub fn exit_code(code: i32) -> Failure {
        Failure {
            detail: format!("exit code {code}"),
            reason: "program error".into(),
        }
    }

    /// A process stopped by signal `sig`.
    pub fn signal(sig: i32) -> Failure {
        Failure {
            detail: format!("stopped by signal {sig}"),
            reason: "was stopped".into(),
        }
    }

    /// A plugin type's detail: the reason is the detail as it is.
    pub fn plugin(detail: impl Into<String>) -> Failure {
        let detail = detail.into();
        Failure {
            reason: detail.clone(),
            detail,
        }
    }

    /// Step `k` (from 1) of a `multi` failed: "step <k>: <detail>", the step's own reason.
    pub fn step(k: usize, inner: Failure) -> Failure {
        Failure {
            detail: format!("step {k}: {}", inner.detail),
            reason: inner.reason,
        }
    }

    /// The detail as logged (at most [`DETAIL_MAX`] bytes).
    pub fn log_detail(&self) -> String {
        cut(&self.detail, DETAIL_MAX).to_owned()
    }

    /// The ACK `reason`: replaced against the toast's glyph set, cut to 48 bytes at a character
    /// boundary; None when there is none.
    pub fn ack_reason(&self) -> Option<String> {
        let r = glyphs::for_toast(&self.reason);
        let r = cut(&r, TEXT_MAX);
        (!r.is_empty()).then(|| r.to_owned())
    }
}

/// The keyboard's form of one of the service's own details.
pub fn keyboard_reason(detail: &str) -> &str {
    match detail {
        refusal::NOT_TESTED => "not tested here",
        refusal::NOT_AVAILABLE => "not available",
        "program not executable" => "program cannot run",
        "argument cannot be passed safely" => "unsafe argument",
        "needs Accessibility permission" => "needs permission",
        "not supported on this computer" => "not supported here",
        d if d.strip_prefix("exit code ").is_some_and(is_int) => "program error",
        d if d.strip_prefix("stopped by signal ").is_some_and(is_int) => "was stopped",
        // not configured, no action, computer locked, still running, program not found, no
        // keyboard, cannot open <target>, the OS's own message: as they are
        d => d,
    }
}

fn is_int(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row of "The keyboard's reasons".
    #[test]
    fn every_row_of_the_table() {
        let rows = [
            ("not configured", "not configured"),
            ("no action", "no action"),
            ("not tested on this computer", "not tested here"),
            ("computer locked", "computer locked"),
            ("still running", "still running"),
            ("action not available", "not available"),
            ("exit code 1", "program error"),
            ("exit code -3", "program error"),
            ("stopped by signal 9", "was stopped"),
            ("program not found", "program not found"),
            ("program not executable", "program cannot run"),
            ("argument cannot be passed safely", "unsafe argument"),
            ("needs Accessibility permission", "needs permission"),
            ("not supported on this computer", "not supported here"),
            ("no keyboard", "no keyboard"),
            ("cannot open /Users/sam/x.txt", "cannot open /Users/sam/x.txt"),
            (
                "Resource temporarily unavailable (os error 35)",
                "Resource temporarily unavailable (os error 35)",
            ),
        ];
        for (detail, reason) in rows {
            let f = Failure::ours(detail);
            assert_eq!(f.detail, detail);
            assert_eq!(f.ack_reason().as_deref(), Some(reason), "{detail}");
        }
        assert_eq!(Failure::exit_code(1), Failure::ours("exit code 1"));
        assert_eq!(Failure::signal(15), Failure::ours("stopped by signal 15"));
    }

    #[test]
    fn a_step_keeps_its_own_reason_without_the_number() {
        let f = Failure::step(2, Failure::exit_code(1));
        assert_eq!(f.detail, "step 2: exit code 1");
        assert_eq!(f.ack_reason().as_deref(), Some("program error"));
        let p = Failure::step(1, Failure::plugin("exit code 7"));
        assert_eq!(p.ack_reason().as_deref(), Some("exit code 7"), "a plugin's own words");
    }

    #[test]
    fn plugin_details_pass_as_they_are_and_are_cut_and_replaced() {
        let f = Failure::plugin("é".repeat(30));
        assert_eq!(f.ack_reason().unwrap(), "é".repeat(24), "deck_ack_reason_cut");
        assert_eq!(Failure::plugin("rain — soon").ack_reason().unwrap(), "rain ? soon");
        assert_eq!(Failure::plugin("").ack_reason(), None, "no reason without a detail");
        assert_eq!(Failure::plugin("x".repeat(300)).log_detail().len(), DETAIL_MAX);
    }
}
