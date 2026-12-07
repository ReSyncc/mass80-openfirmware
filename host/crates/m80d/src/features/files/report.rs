//! What the files feature tells the rest of the service:
//!
//! * the activity entries of kind `transfer` (`docs/contracts/gaps1/README.md` "Row 4", "Activity
//!   kinds"): one when a queued transfer ends `done` or `failed` (never for `cancelled`), with the
//!   remote path's name and folder and never the local path;
//! * the problems `files.no_card` and `files.card_full` (`docs/contracts/lifecycle/README.md`
//!   "Problem ids", "Problem wording") from the device's INFO (`sd_total`, `sd_free`) while linked,
//!   both cleared when the session ends.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use m80_ipc::api::files::{Transfer, XferDir, XferState};
use m80_ipc::api::service::{ActionKind, ProblemAction, Severity};
use m80_proto::chan::control::Info;
use m80_proto::chan::files::{components, parent};
use serde_json::{json, Value};

use crate::error::ServiceError;
use crate::features::activity::{ActivitySink, NewEntry};
use crate::features::lifecycle::{NewProblem, ProblemSink};

/// The activity kind this feature records.
pub const ACTIVITY_KIND: &str = "transfer";
/// The problem while the keyboard reports no card.
pub const NO_CARD: &str = "files.no_card";
/// The problem while the card is almost full.
pub const CARD_FULL: &str = "files.card_full";

const MIB: u64 = 1 << 20;
/// `files.card_full` is set below max(16 MiB, 1 % of the card) free ...
pub const FULL_BELOW: u64 = 16 * MIB;
/// ... and cleared from max(32 MiB, 2 %) free on.
pub const ROOMY_FROM: u64 = 32 * MIB;

/// Owner-facing texts (English; the design's "Problem wording", apostrophes U+2019).
pub mod texts {
    /// `files.no_card`'s title.
    pub const NO_CARD_TITLE: &str = "No SD card in the keyboard";
    /// `files.no_card`'s detail.
    pub const NO_CARD_DETAIL: &str =
        "Wallpapers, files and plugins need a card. Insert one; nothing else is needed.";
    /// `files.card_full`'s title.
    pub const CARD_FULL_TITLE: &str = "The keyboard\u{2019}s SD card is almost full";
    /// The action of both (`open` `files`).
    pub const OPEN_FILES: &str = "Open Files";
}

/// A storage size as the Files page writes it (`design/foundations/wording.md`: decimal, 1 KB =
/// 1000 B; whole B and KB, one decimal for MB and up): `2.4 MB`, `31.9 GB`, `512 B`.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut n = bytes as f64;
    let mut i = 0;
    while i < UNITS.len() - 1 && n.round() >= 1000.0 {
        n /= 1000.0;
        i += 1;
    }
    // rounding to one decimal can reach the next unit ("999.96 MB")
    if (2..UNITS.len() - 1).contains(&i) && (n * 10.0).round() / 10.0 >= 1000.0 {
        n /= 1000.0;
        i += 1;
    }
    if i < 2 {
        format!("{} {}", n.round() as u64, UNITS[i])
    } else {
        format!("{n:.1} {}", UNITS[i])
    }
}

/// The `transfer` entry of a transfer that ended `done` or `failed` (None for any other state).
/// `failure` is the service error a failed one ended with: a device refusal is told by the
/// device's own message.
pub fn transfer_entry(t: &Transfer, failure: Option<&ServiceError>) -> Option<NewEntry> {
    let name = components(&t.remote).last().unwrap_or(&t.remote).to_owned();
    let folder = parent(&t.remote).unwrap_or("/");
    let push = t.dir == XferDir::Push;
    let mut data = json!({
        "xfer_id": t.xfer_id,
        "dir": t.dir,
        "remote": t.remote,
        "bytes": t.bytes,
        "state": t.state,
    });
    let (title, detail) = match t.state {
        XferState::Done if push => (
            format!("Sent {name} to the keyboard"),
            format!("{} to {folder}", size_text(t.bytes)),
        ),
        XferState::Done => (
            format!("Received {name} from the keyboard"),
            format!("{} from {folder}", size_text(t.bytes)),
        ),
        XferState::Failed => {
            if let Some(e) = &t.error {
                data["error_code"] = Value::from(e.code);
            }
            let message = match failure {
                Some(ServiceError::Device { msg, .. }) if !msg.is_empty() => msg.clone(),
                _ => t
                    .error
                    .as_ref()
                    .map(|e| e.message.clone())
                    .or_else(|| failure.map(ToString::to_string))
                    .unwrap_or_default(),
            };
            let title = if push {
                format!("Upload of {name} failed")
            } else {
                format!("Download of {name} failed")
            };
            (title, message)
        }
        _ => return None,
    };
    Some(NewEntry {
        kind: ACTIVITY_KIND,
        title,
        detail,
        data: Some(data),
    })
}

/// The activity sink (claimed at start; none without the activity feature).
#[derive(Debug, Default)]
pub struct TransferLog(OnceLock<Arc<dyn ActivitySink>>);

impl TransferLog {
    /// Keeps the sink the activity feature returned.
    pub fn connect(&self, sink: Arc<dyn ActivitySink>) {
        let _ = self.0.set(sink);
    }

    /// Records the end of `t` (done or failed only).
    pub fn ended(&self, t: &Transfer, failure: Option<&ServiceError>) {
        if let (Some(sink), Some(e)) = (self.0.get(), transfer_entry(t, failure)) {
            sink.record(e);
        }
    }
}

fn open_files() -> Option<ProblemAction> {
    Some(ProblemAction {
        kind: ActionKind::Open,
        target: "files".into(),
        params: None,
        label: texts::OPEN_FILES.into(),
    })
}

/// `files.no_card`.
pub fn no_card_problem() -> NewProblem {
    NewProblem {
        id: NO_CARD,
        severity: Severity::Warning,
        title: texts::NO_CARD_TITLE.into(),
        detail: texts::NO_CARD_DETAIL.into(),
        action: open_files(),
    }
}

/// `files.card_full` for a card of `total` bytes with `free` left.
pub fn card_full_problem(free: u64, total: u64) -> NewProblem {
    NewProblem {
        id: CARD_FULL,
        severity: Severity::Warning,
        title: texts::CARD_FULL_TITLE.into(),
        detail: format!(
            "{} free of {}. Delete files you no longer need.",
            size_text(free),
            size_text(total)
        ),
        action: open_files(),
    }
}

/// Below this many free bytes a card of `total` bytes is almost full: max(16 MiB, 1 %).
pub fn full_below(total: u64) -> u64 {
    FULL_BELOW.max(total / 100)
}

/// From this many free bytes on it no longer is: max(32 MiB, 2 %).
pub fn roomy_from(total: u64) -> u64 {
    ROOMY_FROM.max(total / 50)
}

#[derive(Debug, Default)]
struct CardState {
    /// The session observed (None between sessions).
    generation: Option<u64>,
    /// Sessions up to this generation have ended: a late INFO of theirs changes nothing.
    ended_upto: u64,
    no_card: bool,
    full: bool,
}

/// The card problems of the session in progress.
#[derive(Debug, Default)]
pub struct CardProblems {
    sink: OnceLock<Arc<dyn ProblemSink>>,
    state: Mutex<CardState>,
}

impl CardProblems {
    fn state(&self) -> MutexGuard<'_, CardState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keeps the sink the problems registry returned.
    pub fn connect(&self, sink: Arc<dyn ProblemSink>) {
        let _ = self.sink.set(sink);
    }

    /// An INFO of session `generation`: sets or clears both problems (a set one gets the new free
    /// space in its detail; the registry ignores an identical set).
    pub fn observe(&self, generation: u64, info: &Info) {
        let Some(sink) = self.sink.get() else {
            return;
        };
        let mut st = self.state();
        if generation <= st.ended_upto {
            return;
        }
        st.generation = Some(generation);
        let (total, free) = (info.sd_total, info.sd_free);
        let no_card = total == 0;
        if no_card {
            sink.set(no_card_problem());
        } else if st.no_card {
            sink.clear(NO_CARD);
        }
        st.no_card = no_card;
        let full = !no_card
            && if st.full {
                free < roomy_from(total)
            } else {
                free < full_below(total)
            };
        if full {
            sink.set(card_full_problem(free, total));
        } else if st.full {
            sink.clear(CARD_FULL);
        }
        st.full = full;
    }

    /// The session ended: both problems clear.
    pub fn unlinked(&self) {
        let mut st = self.state();
        if let Some(g) = st.generation.take() {
            st.ended_upto = st.ended_upto.max(g);
        }
        st.no_card = false;
        st.full = false;
        if let Some(sink) = self.sink.get() {
            sink.clear(NO_CARD);
            sink.clear(CARD_FULL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m80_ipc::api::files::TransferError;

    #[test]
    fn sizes_as_the_files_page() {
        for (b, s) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1 KB"),
            (1499, "1 KB"),
            (999_499, "999 KB"),
            (999_500, "1.0 MB"),
            (2_400_000, "2.4 MB"),
            (12_000_000, "12.0 MB"),
            (999_960_000, "1.0 GB"),
            (31_914_983_424, "31.9 GB"),
            (2_000_000_000_000, "2.0 TB"),
        ] {
            assert_eq!(size_text(b), s, "{b}");
        }
    }

    fn transfer(dir: XferDir, remote: &str, bytes: u64, state: XferState) -> Transfer {
        Transfer {
            xfer_id: 3,
            dir,
            local: "/Users/me/secret/desk.jpg".into(),
            remote: remote.into(),
            bytes,
            total: bytes,
            state,
            error: None,
        }
    }

    #[test]
    fn entries_of_every_end() {
        let e = transfer_entry(
            &transfer(XferDir::Push, "/wallpapers/desk.jpg", 2_400_000, XferState::Done),
            None,
        )
        .unwrap();
        assert_eq!(e.kind, "transfer");
        assert_eq!(e.title, "Sent desk.jpg to the keyboard");
        assert_eq!(e.detail, "2.4 MB to /wallpapers");
        assert_eq!(
            e.data,
            Some(json!({"xfer_id": 3, "dir": "push", "remote": "/wallpapers/desk.jpg",
                        "bytes": 2_400_000, "state": "done"}))
        );
        assert!(!e.data.unwrap().to_string().contains("secret"), "no local path");
        let e = transfer_entry(&transfer(XferDir::Pull, "/notes.txt", 12, XferState::Done), None)
            .unwrap();
        assert_eq!((e.title.as_str(), e.detail.as_str()), ("Received notes.txt from the keyboard", "12 B from /"));
        let mut t = transfer(XferDir::Push, "/big.bin", 0, XferState::Failed);
        t.error = Some(TransferError {
            code: 6,
            message: "device error: no space left on the SD card (no space (6))".into(),
            data: None,
        });
        let dev = ServiceError::Device {
            code: m80_proto::msg::ErrorCode::NoSpace,
            msg: "no space left on the SD card".into(),
        };
        let e = transfer_entry(&t, Some(&dev)).unwrap();
        assert_eq!(e.title, "Upload of big.bin failed");
        assert_eq!(e.detail, "no space left on the SD card");
        assert_eq!(e.data.as_ref().unwrap()["error_code"], 6);
        // not the device: the error's message
        t.dir = XferDir::Pull;
        t.error = Some(TransferError {
            code: -32006,
            message: "link lost during the operation: x".into(),
            data: None,
        });
        let e = transfer_entry(&t, Some(&ServiceError::LinkLost("x".into()))).unwrap();
        assert_eq!(e.title, "Download of big.bin failed");
        assert_eq!(e.detail, "link lost during the operation: x");
        assert_eq!(e.data.unwrap()["error_code"], -32006);
        for s in [XferState::Cancelled, XferState::Queued, XferState::Running] {
            assert!(transfer_entry(&transfer(XferDir::Push, "/a", 1, s), None).is_none());
        }
    }

    #[test]
    fn thresholds() {
        assert_eq!(full_below(1 << 30), 16 * MIB, "1 % of 1 GiB is less than 16 MiB");
        assert_eq!(roomy_from(1 << 30), 32 * MIB);
        assert_eq!(full_below(32_000_000_000), 320_000_000);
        assert_eq!(roomy_from(32_000_000_000), 640_000_000);
    }

    #[test]
    fn problem_texts() {
        let p = card_full_problem(12_000_000, 31_914_983_424);
        assert_eq!(p.detail, "12.0 MB free of 31.9 GB. Delete files you no longer need.");
        assert_eq!(p.title, "The keyboard’s SD card is almost full");
        let a = p.action.unwrap();
        assert_eq!((a.kind, a.target.as_str(), a.label.as_str()), (ActionKind::Open, "files", "Open Files"));
        let p = no_card_problem();
        assert_eq!((p.id, p.severity), (NO_CARD, Severity::Warning));
    }
}
