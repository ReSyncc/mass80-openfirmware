//! `plugins.*` (`host/docs/ipc/plugins.md`).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// List plugins installed on the device.
    pub const PLUGINS_LIST: &str = "plugins.list";
    /// Install a plugin package directory.
    pub const PLUGINS_INSTALL: &str = "plugins.install";
    /// Enable a plugin.
    pub const PLUGINS_ENABLE: &str = "plugins.enable";
    /// Disable a plugin.
    pub const PLUGINS_DISABLE: &str = "plugins.disable";
    /// Uninstall a plugin.
    pub const PLUGINS_UNINSTALL: &str = "plugins.uninstall";
}

/// Notification method names.
pub mod notify {

}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &[];

/// Result of `plugins.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsList {
    /// Plugins installed on the device.
    pub plugins: Vec<PluginEntry>,
}

/// A plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginEntry {
    /// Plugin id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Version.
    pub version: String,
    /// Enabled on the device.
    pub enabled: bool,
    /// Device half running.
    pub running: bool,
    /// Package has a device half.
    pub has_device: bool,
    /// The service holds a host half for it (`host_wasm`).
    pub has_host: bool,
    /// The host half is loaded in the service's plugin host.
    pub host_loaded: bool,
    /// The `description` of the manifest in the service's plugin store (trimmed, cut to 1024 bytes at a
    /// character boundary); null when it has none, or the store has no copy of the plugin (installed
    /// from another computer), and from an older service.
    #[serde(default)]
    pub description: Option<String>,
}

/// Params of `plugins.install`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsInstallParams {
    /// Absolute local path of the package directory (containing `manifest.json`).
    pub path: String,
    /// Enable after installing (default true).
    #[serde(default = "default_true")]
    pub enable: bool,
}

fn default_true() -> bool {
    true
}

/// Result of `plugins.install`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsInstallResult {
    /// Plugin id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Version.
    pub version: String,
    /// Files uploaded to the device.
    pub files: u32,
    /// Bytes uploaded.
    pub bytes: u64,
    /// Enabled after install.
    pub enabled: bool,
}

/// Params of `plugins.enable` / `plugins.disable` / `plugins.uninstall`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginIdParams {
    /// Plugin id.
    pub id: String,
}
