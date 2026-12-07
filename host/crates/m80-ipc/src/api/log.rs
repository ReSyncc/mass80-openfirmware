//! Device log lines: the `log` topic (`host/docs/ipc/log.md`).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {

}

/// Notification method names.
pub mod notify {
    /// Device log line ([`super::DeviceLog`]). Topic `log`.
    pub const DEVICE_LOG: &str = "device.log";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["log"];

/// `device.log` notification payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceLog {
    /// Level (1 error, 2 warn, 3 info, 4 debug, 5 verbose).
    pub lvl: u32,
    /// Component tag.
    pub tag: String,
    /// Message.
    pub msg: String,
}
