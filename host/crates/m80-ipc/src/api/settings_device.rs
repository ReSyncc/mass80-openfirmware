//! `settings_device.*` and the `settings_device` topic (`host/docs/ipc/settings_device.md`, contract
//! `docs/contracts/settings-device/ipc.md`): settings changed on the keyboard and how the service answered.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Method names.
pub mod method {
    /// The keys with a handler and the recent reports.
    pub const SETTINGS_DEVICE_GET: &str = "settings_device.get";
}

/// Notification method names.
pub mod notify {
    /// [`super::Report`]: one CHANGED was answered. Topic `settings_device`; nothing on subscribe.
    pub const SETTINGS_DEVICE: &str = "settings_device";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["settings_device"];

/// How many answered reports `settings_device.get` keeps (`recent`).
pub const RECENT_MAX: usize = 32;

/// Result of `settings_device.get`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SettingsDeviceState {
    /// The keys a handler is registered for, sorted.
    pub keys: Vec<String>,
    /// The last [`RECENT_MAX`] answered reports of this service run, newest first.
    pub recent: Vec<Report>,
}

/// How a report was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Applied: `{"ok": true}`.
    Ok,
    /// Refused by the owning feature: `{"ok": false, "reason"}`.
    Rejected,
    /// No feature owns the key: ERR 4.
    UnknownKey,
    /// The payload was not a valid report: ERR 2.
    BadPayload,
    /// The service could not take it: ERR 3 (the device retries).
    Busy,
}

impl Outcome {
    /// The JSON spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Rejected => "rejected",
            Outcome::UnknownKey => "unknown_key",
            Outcome::BadPayload => "bad_payload",
            Outcome::Busy => "busy",
        }
    }
}

/// One answered CHANGED (`recent` entries; the params of a `settings_device` notification).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Service wall clock (Unix ms) when the answer was sent.
    pub t_ms: u64,
    /// The reported key (empty when the payload carried no text key).
    pub key: String,
    /// The reported value in the JSON mapping of `settings.md` (byte strings as `{"$bytes": hex}`); null for
    /// `bad_payload` when it could not be decoded.
    pub value: Value,
    /// How it was answered.
    pub outcome: Outcome,
    /// The reason sent with a `rejected` answer, else null.
    pub reason: Option<String>,
}
