//! What the profile feature reports outside itself (`docs/contracts/gaps1/README.md` "Row 4", "Activity kinds";
//! `docs/contracts/lifecycle/README.md` "Problem ids", "Problem wording"):
//!
//! * the activity kind **`profile_sync`**: "Profile synced to the keyboard" when a sync's COMMIT succeeded (the
//!   section names uploaded, or `name` when only the name changed), and "Profile sync failed" when
//!   `Profile.error` becomes set: once per error until the next success (a retry that fails the same way again
//!   adds nothing);
//! * the problem **`profile.sync_failed`** (error): set while `Profile.error` is set during a session, with the
//!   error's message as its detail; cleared by the next successful sync and when the session ends.
//!
//! Neither carries file contents: section names, the rev and the service's own error messages only.

use std::sync::Arc;

use m80_ipc::api::profile::SyncError;
use m80_ipc::api::service::{ActionKind, ProblemAction, Severity};
use m80_proto::chan::profile::Rev;
use serde_json::json;

use crate::features::activity::{activity, ActivitySink, NewEntry};
use crate::features::lifecycle::{problems, NewProblem, ProblemSink};
use crate::service::ServiceHandle;

/// The activity kind (owner: profile).
pub const ACTIVITY_KIND: &str = "profile_sync";
/// The problem id (owner: profile).
pub const SYNC_FAILED: &str = "profile.sync_failed";

/// Owner-facing texts (English; the problem's from the design's "Problem wording", apostrophe U+2019).
pub mod texts {
    /// The entry of a sync whose COMMIT succeeded.
    pub const SYNCED: &str = "Profile synced to the keyboard";
    /// The entry of a failed sync.
    pub const FAILED: &str = "Profile sync failed";
    /// The detail of a synced entry when only the name changed.
    pub const ONLY_NAME: &str = "name";
    /// `profile.sync_failed`'s title (its detail is the error's message).
    pub const PROBLEM_TITLE: &str = "The keyboard did not take this computer’s settings";
    /// `profile.sync_failed`'s action label (`open` `computers`).
    pub const OPEN_COMPUTERS: &str = "Open Computers";
}

/// The `profile_sync` entry of a sync that committed `rev`: `uploaded` the section names whose file was
/// uploaded (sorted); `same_files` when the device already held every file (then only the name changed).
pub fn synced_entry(rev: &Rev, uploaded: Vec<String>, same_files: bool) -> NewEntry {
    let detail = if !uploaded.is_empty() {
        uploaded.join(", ")
    } else if same_files {
        texts::ONLY_NAME.into()
    } else {
        // only sections removed: nothing was uploaded and the name may be unchanged
        String::new()
    };
    NewEntry {
        kind: ACTIVITY_KIND,
        title: texts::SYNCED.into(),
        detail,
        data: Some(json!({"rev": rev.hex(), "sections": uploaded})),
    }
}

/// The `profile_sync` entry of a failed sync.
pub fn failed_entry(e: &SyncError) -> NewEntry {
    NewEntry {
        kind: ACTIVITY_KIND,
        title: texts::FAILED.into(),
        detail: e.message.clone(),
        data: Some(json!({"code": e.code})),
    }
}

/// `profile.sync_failed` for `e`.
pub fn problem(e: &SyncError) -> NewProblem {
    NewProblem {
        id: SYNC_FAILED,
        severity: Severity::Error,
        title: texts::PROBLEM_TITLE.into(),
        detail: e.message.clone(),
        action: Some(ProblemAction {
            kind: ActionKind::Open,
            target: "computers".into(),
            params: None,
            label: texts::OPEN_COMPUTERS.into(),
        }),
    }
}

/// The sinks, claimed at the feature's start (none without the activity feature, or if a claim failed).
#[derive(Debug, Default)]
pub struct Reporters {
    activity: Option<Arc<dyn ActivitySink>>,
    problems: Option<Arc<dyn ProblemSink>>,
}

impl Reporters {
    /// Claims the kind and the problem id (from the feature's `start`).
    pub fn connect(h: &ServiceHandle) -> Reporters {
        let activity = activity(h).and_then(|log| {
            log.register("profile", &[ACTIVITY_KIND])
                .inspect_err(|e| tracing::warn!(error = %e, "profile: syncs are not recorded in the activity history"))
                .ok()
        });
        let problems = problems(h)
            .register("profile", &[SYNC_FAILED])
            .inspect_err(|e| tracing::warn!(error = %e, "profile: sync failures are not reported as problems"))
            .ok();
        Reporters {
            activity,
            problems,
        }
    }

    /// Records an entry (nothing without the activity feature).
    pub fn record(&self, e: NewEntry) {
        if let Some(a) = &self.activity {
            a.record(e);
        }
    }

    /// Sets `profile.sync_failed` for `e`.
    pub fn set_problem(&self, e: &SyncError) {
        if let Some(p) = &self.problems {
            p.set(problem(e));
        }
    }

    /// Clears `profile.sync_failed`.
    pub fn clear_problem(&self) {
        if let Some(p) = &self.problems {
            p.clear(SYNC_FAILED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_and_problem_per_the_fixtures() {
        let rev = Rev([0x0f, 0x1e, 0x2d, 0x3c, 0x4b, 0x5a, 0x69, 0x78]);
        let e = synced_entry(&rev, vec!["stats".into(), "theme".into()], false);
        assert_eq!(
            (e.kind, e.title.as_str(), e.detail.as_str()),
            ("profile_sync", "Profile synced to the keyboard", "stats, theme")
        );
        assert_eq!(
            e.data,
            Some(json!({"rev": "0f1e2d3c4b5a6978", "sections": ["stats", "theme"]}))
        );
        assert_eq!(synced_entry(&rev, vec![], true).detail, "name");
        assert_eq!(synced_entry(&rev, vec![], false).detail, "");
        let err = SyncError::new(SyncError::NO_SD_CARD, "the keyboard has no SD card");
        let f = failed_entry(&err);
        assert_eq!(
            (f.title.as_str(), f.detail.as_str()),
            ("Profile sync failed", "the keyboard has no SD card")
        );
        assert_eq!(f.data, Some(json!({"code": "no_sd_card"})));
        let p = problem(&err);
        assert_eq!(p.title, "The keyboard did not take this computer’s settings");
        assert_eq!((p.id, p.severity), (SYNC_FAILED, Severity::Error));
        assert_eq!(p.detail, "the keyboard has no SD card");
        let a = p.action.unwrap();
        assert_eq!(
            (a.kind, a.target.as_str(), a.label.as_str()),
            (ActionKind::Open, "computers", "Open Computers")
        );
    }
}
