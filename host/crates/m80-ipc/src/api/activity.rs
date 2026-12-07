//! `activity.*` (`host/docs/ipc/activity.md`; contract `docs/contracts/gaps1/README.md` "Row 4"): one
//! bounded history of things that happened, recorded by the features that know about them.

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// The newest entries (`{"limit"?, "kinds"?}` → `{"entries": [Entry]}`, newest first).
    pub const ACTIVITY_RECENT: &str = "activity.recent";
}

/// Notification method names.
pub mod notify {
    /// One [`super::Entry`], sent when it has been added. Topic `activity`.
    pub const ACTIVITY: &str = "activity";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["activity"];

/// `activity.recent`'s `limit` when the params have none.
pub const LIMIT_DEFAULT: usize = 50;
/// The largest `limit` (the history keeps at most this many entries).
pub const LIMIT_MAX: usize = 200;

/// Params of `activity.recent`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentParams {
    /// How many entries, 1–200 (default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Only entries of these kinds (an unknown kind matches nothing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
}

/// Result of `activity.recent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentResult {
    /// Newest first.
    pub entries: Vec<Entry>,
}

/// One entry of the history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Strictly increasing, kept across service restarts.
    pub id: u64,
    /// When it was recorded: the service's wall clock, Unix ms.
    pub t_ms: u64,
    /// One of the allocated kinds (an open set for clients).
    pub kind: String,
    /// For people, one line, 1–64 bytes.
    pub title: String,
    /// For people, one line, 0–128 bytes.
    pub detail: String,
    /// The kind's facts: a JSON object of at most 1024 bytes serialised, or null.
    pub data: Option<serde_json::Value>,
}
