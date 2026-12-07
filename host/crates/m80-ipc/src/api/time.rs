//! `time.sync` (`host/docs/ipc/time.md`).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Send TIME_SET now.
    pub const TIME_SYNC: &str = "time.sync";
}

/// Notification method names.
pub mod notify {

}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &[];

/// Result of `time.sync`: what was sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSyncResult {
    /// Unix ms.
    pub unix_ms: u64,
    /// UTC offset, minutes.
    pub tz_min: i32,
    /// IANA zone, if known.
    pub tz: Option<String>,
}
