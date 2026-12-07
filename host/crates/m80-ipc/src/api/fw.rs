//! `fw.*` and the topic `fw`: firmware update from the desktop app (contract `docs/contracts/fw-update/ipc.md` §1;
//! IPC `host/docs/ipc/fw.md`, fw-host's). The types are fixed by the contract (pre-commit FU-P3); fw-host owns this
//! file's docs and helpers. Examples: `docs/contracts/fw-update/fixtures/ipc_fw_*.json`.
//!
//! Only `fw.start` with a [`Confirm`] equal to what the job finds (the image's full SHA-256, the keyboard's id)
//! starts a job; the service never starts one by itself. `fw.start` with `dry_run` is a rehearsal: the job ends after
//! the device checks with a hard reset and writes nothing (`m80ctl fw rehearse`). The topic `fw` sends the whole
//! [`FwStatus`] at once on subscribe and after every change (the job's changes each as they happen; the keyboard, the
//! offer and progress within 100 ms, coalesced).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// The feature's state ([`super::FwStatus`]).
    pub const FW_STATUS: &str = "fw.status";
    /// What `fw.start` would do with a source and the keyboard now ([`super::FwCheck`]).
    pub const FW_CHECK: &str = "fw.check";
    /// Start a job ([`super::StartParams`] → [`super::StartResult`]).
    pub const FW_START: &str = "fw.start";
    /// Cancel the job ([`super::JobParams`] → [`super::FwStatus`]).
    pub const FW_CANCEL: &str = "fw.cancel";
    /// Run the catch again after a failed try ([`super::JobParams`] → [`super::FwStatus`]).
    pub const FW_RETRY: &str = "fw.retry";
    /// Forget a finished job ([`super::JobParams`] → [`super::FwStatus`]).
    pub const FW_DISMISS: &str = "fw.dismiss";
}

/// Notification method names.
pub mod notify {
    /// The whole [`super::FwStatus`], at once on subscribe and after every change. Topic `fw`.
    pub const FW: &str = "fw";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["fw"];

/// JSON-RPC error code of every fw refusal (`data.kind`).
pub const FW_REFUSED: i64 = -32010;

/// Where the image comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// The image the app carries.
    Bundled,
    /// The person's file (absolute; its manifest is `path + ".json"`).
    File { path: String },
    /// The cached target of the interrupted job.
    Recovery,
    /// The cached previous image of the keyboard.
    Previous,
}

/// What the person confirmed in the review (`fw.check`'s image and keyboard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirm {
    /// The image's SHA-256, 64 lowercase hex.
    pub sha256: String,
    /// The keyboard's id, 12 lowercase hex.
    pub device_id: String,
    /// Needed to install an older version.
    #[serde(default)]
    pub allow_older: bool,
}

/// The route a rehearsal asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteChoice {
    #[default]
    Auto,
    Catch,
}

/// `fw.start` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartParams {
    pub source: Source,
    pub confirm: Confirm,
    /// A rehearsal: nothing is written.
    #[serde(default)]
    pub dry_run: bool,
    /// Only with `dry_run`.
    #[serde(default)]
    pub route: RouteChoice,
    /// Only with `dry_run`: 0–120 s in the downloader after the checks.
    #[serde(default)]
    pub hold_s: u32,
}

/// `fw.cancel`, `fw.retry`, `fw.dismiss` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobParams {
    pub job_id: u64,
}

/// `fw.start` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartResult {
    pub job_id: u64,
}

/// The route into the ROM downloader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Command,
    Console,
    Catch,
}

/// The job's stage (contract README "The job").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Preparing,
    Entering,
    Catch,
    Connecting,
    Checking,
    Writing,
    Verifying,
    Restarting,
    Confirming,
    Finished,
}

/// What the person must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingFor {
    Unplug,
    PlugIn,
    Retry,
    Replug,
}

/// How a job ended (contract README "Outcomes").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Updated,
    Rehearsed,
    Stopped,
    Refused,
    WriteInterrupted,
    NotFlashed,
}

/// What the outcome says about the app slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Written {
    No,
    Partly,
    Yes,
}

/// The bundled image against the linked keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Offer {
    Update,
    UpToDate,
    SameVersion,
    Older,
    None,
}

/// `fw.check`'s verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Update,
    SameVersion,
    Older,
    Reinstall,
    Refused,
}

/// A source's kind (in [`ImageInfo`] and [`FwJob`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Bundled,
    File,
    Recovery,
    Previous,
}

/// Why: a kind of ipc.md "Reason kinds" with its text and next step filled in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub kind: String,
    pub text: String,
    pub next: String,
    /// The technical part (at most 512 bytes), informative only.
    pub detail: Option<String>,
}

/// An image and its manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInfo {
    pub source: SourceKind,
    pub project: String,
    pub version: String,
    pub build: String,
    pub sha256: String,
    pub size: u64,
    pub idf: Option<String>,
    pub built: Option<String>,
    /// Only for `file`.
    pub path: Option<String>,
}

/// The keyboard the service knows now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keyboard {
    pub device_id: String,
    pub linked: bool,
    pub fw: Option<String>,
    pub fw_ver: Option<String>,
    pub build: Option<String>,
    /// A `303a:1001` console is on the bus.
    pub console: bool,
    /// A keyboard record exists.
    pub recorded: bool,
}

/// The installed version and build before a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    pub fw_ver: Option<String>,
    pub build: Option<String>,
}

/// Bytes done of a stage's total.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// A finished job's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobResult {
    pub outcome: Outcome,
    pub code: u8,
    pub written: Written,
    pub reason: Reason,
    /// Every refusal when `outcome` is `refused` (the first is `reason`), else empty.
    #[serde(default)]
    pub refusals: Vec<Reason>,
    pub ended_ms: u64,
}

/// The running job, or the last finished one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FwJob {
    pub job_id: u64,
    pub dry_run: bool,
    pub source: SourceKind,
    pub target: ImageInfo,
    pub device_id: String,
    pub from: Option<Installed>,
    pub route: Option<Route>,
    pub stage: Stage,
    pub since_ms: u64,
    pub started_ms: u64,
    pub progress: Option<Progress>,
    pub waiting_for: Option<WaitingFor>,
    pub attempt: u32,
    pub cancellable: bool,
    /// While `waiting_for` is `retry`: why the last try did not catch the keyboard.
    pub retry_reason: Option<Reason>,
    pub result: Option<JobResult>,
}

/// A write that started and did not verify (while the problem `fw.recovery` is set).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    pub device_id: String,
    pub job_id: u64,
    pub since_ms: u64,
    pub stage: Stage,
    pub image: ImageInfo,
}

/// `fw.status` result and the `fw` notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FwStatus {
    pub v: u32,
    pub job: Option<FwJob>,
    pub recovery: Option<Recovery>,
    pub bundled: Option<ImageInfo>,
    pub previous: Option<ImageInfo>,
    pub keyboard: Option<Keyboard>,
    pub offer: Offer,
}

/// `fw.check` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FwCheck {
    pub source: Source,
    pub image: Option<ImageInfo>,
    pub keyboard: Option<Keyboard>,
    pub verdict: Verdict,
    pub route: Option<Route>,
    pub refusals: Vec<Reason>,
    pub notes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::Path;

    fn fixtures() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/fw-update/fixtures")
    }

    fn read(name: &str) -> Value {
        let p = fixtures().join(name);
        serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
            .unwrap()
    }

    /// `T` read from `v` writes `v` again, member for member (no member lost, renamed or added).
    fn round_trip<T: Serialize + serde::de::DeserializeOwned>(name: &str, v: &Value) {
        let t: T = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(&serde_json::to_value(&t).unwrap(), v, "{name}");
    }

    /// The method a fixture shows: its `method`, else the one its name says.
    fn method_of(name: &str, f: &Value) -> String {
        if let Some(m) = f["method"].as_str() {
            return m.to_string();
        }
        let verb = name.trim_start_matches("ipc_fw_").split(['_', '.']).next().unwrap_or("");
        format!("fw.{verb}")
    }

    /// Every IPC example of the contract decodes into these types and encodes back unchanged.
    #[test]
    fn the_contracts_ipc_examples_round_trip() {
        let mut names: Vec<String> = std::fs::read_dir(fixtures())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|f| f.starts_with("ipc_fw_") && f.ends_with(".json"))
            .collect();
        names.sort();
        assert!(names.len() >= 40, "{} files", names.len());
        for name in &names {
            let f = read(name);
            let m = method_of(name, &f);
            let malformed = f["error"]["code"] == -32602;
            if let Some(p) = f.get("params").filter(|p| !p.is_null() && !malformed) {
                match m.as_str() {
                    method::FW_START => round_trip_params::<StartParams>(name, p),
                    method::FW_CANCEL | method::FW_RETRY | method::FW_DISMISS => round_trip::<JobParams>(name, p),
                    method::FW_CHECK => round_trip::<Source>(name, &p["source"]),
                    _ => {}
                }
            }
            if let Some(r) = f.get("result") {
                match m.as_str() {
                    method::FW_CHECK => round_trip::<FwCheck>(name, r),
                    method::FW_START => round_trip::<StartResult>(name, r),
                    "fw.subscribe" => {}
                    _ => round_trip::<FwStatus>(name, r),
                }
            }
            if let Some(n) = f.get("first_notification") {
                round_trip::<FwStatus>(name, &n["params"]);
            }
            for r in f["error"]["data"]["refusals"].as_array().into_iter().flatten() {
                round_trip::<Reason>(name, r);
            }
        }
    }

    /// Params may leave out the defaults: they decode, and encode with the defaults written.
    fn round_trip_params<T: Serialize + serde::de::DeserializeOwned>(name: &str, v: &Value) {
        let t: T = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let back = serde_json::to_value(&t).unwrap();
        for (k, want) in v.as_object().unwrap() {
            if k == "confirm" {
                for (ck, cv) in want.as_object().unwrap() {
                    assert_eq!(&back[k][ck], cv, "{name}: confirm.{ck}");
                }
            } else {
                assert_eq!(&back[k], want, "{name}: {k}");
            }
        }
    }

    #[test]
    fn the_notification_sequences_are_statuses() {
        for name in [
            "fw_notification_sequence_command_update.json",
            "fw_notification_sequence_catch_lost_race.json",
            "fw_notification_sequence_write_interrupted.json",
        ] {
            let f = read(name);
            let items = f["notifications"].as_array().unwrap_or_else(|| panic!("{name}: notifications"));
            assert!(!items.is_empty());
            for it in items {
                round_trip::<FwStatus>(name, &it["params"]);
            }
        }
    }
}
