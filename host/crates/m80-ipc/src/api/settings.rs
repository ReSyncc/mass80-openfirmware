//! `settings.get` / `settings.set` (`host/docs/ipc/settings.md`).

use serde_json::Value;
use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Read a device setting.
    pub const SETTINGS_GET: &str = "settings.get";
    /// Write a device setting.
    pub const SETTINGS_SET: &str = "settings.set";
}

/// Notification method names.
pub mod notify {

}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &[];

/// Params of `settings.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsGetParams {
    /// Setting name, e.g. `brightness`.
    pub key: String,
}

/// Params of `settings.set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsSetParams {
    /// Setting name.
    pub key: String,
    /// New value (JSON; converted to CBOR, see IPC.md).
    pub value: Value,
}

/// Result of `settings.get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingValue {
    /// Setting name.
    pub key: String,
    /// Value (CBOR converted to JSON, see IPC.md).
    pub value: Value,
}
