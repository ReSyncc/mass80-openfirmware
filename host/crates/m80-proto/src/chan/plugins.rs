//! Channel 3 — plugins: list / enable / disable / uninstall / rescan.
//!
//! Installation = upload the package under `/plugins/<id>/` via the files channel, then RESCAN +
//! ENABLE.

use alloc::string::String;
use alloc::vec::Vec;

use crate::msg::{cbor_map, no_payload, request, Ack};
use crate::chan::PLUGINS;

/// Channel id.
pub const ID: u8 = crate::chan::PLUGINS;

/// Method ids on the plugins channel.
pub mod method {
    /// List installed plugins.
    pub const LIST: u16 = 1;
    /// Enable a plugin.
    pub const ENABLE: u16 = 2;
    /// Disable a plugin.
    pub const DISABLE: u16 = 3;
    /// Remove a plugin and its files.
    pub const UNINSTALL: u16 = 4;
    /// Re-scan `/plugins/` after uploads.
    pub const RESCAN: u16 = 5;
}

/// Device directory holding plugin packages.
pub const PLUGINS_DIR: &str = "/plugins";

no_payload! {
    /// LIST request (no payload).
    ListReq
}

cbor_map! {
    /// One installed plugin as reported by the device.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PluginInfo {
        /// Plugin id (directory name under `/plugins/`).
        pub id: String,
        /// Display name.
        pub name: String,
        /// Version string.
        pub ver: String,
        /// Enabled by the user.
        pub enabled: bool,
        /// Device half currently running.
        pub running: bool,
        /// Package contains a device half (`device.wasm`).
        pub has_device: bool,
    }
}

cbor_map! {
    /// LIST response.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ListRsp {
        /// Installed plugins.
        pub plugins: Vec<PluginInfo>,
    }
}

request!(ListReq, PLUGINS, method::LIST, ListRsp);

cbor_map! {
    /// ENABLE request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Enable {
        /// Plugin id.
        pub id: String,
    }
}

request!(Enable, PLUGINS, method::ENABLE, Ack);

cbor_map! {
    /// DISABLE request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Disable {
        /// Plugin id.
        pub id: String,
    }
}

request!(Disable, PLUGINS, method::DISABLE, Ack);

cbor_map! {
    /// UNINSTALL request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Uninstall {
        /// Plugin id.
        pub id: String,
    }
}

request!(Uninstall, PLUGINS, method::UNINSTALL, Ack);

no_payload! {
    /// RESCAN request (no payload).
    Rescan
}

request!(Rescan, PLUGINS, method::RESCAN, Ack);
