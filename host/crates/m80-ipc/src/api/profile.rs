//! `profile.*` and the `profile` topic (`host/docs/ipc/profile.md`, contract
//! `docs/contracts/profiles/ipc.md`). Byte strings are lowercase hex text (`host_id` 32 digits,
//! `rev` 16, `sha256` 64).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// This computer's profile, its sync state and the profiles on the keyboard.
    pub const PROFILE_GET: &str = "profile.get";
    /// Set this computer's profile name (`[profile] name`).
    pub const PROFILE_RENAME: &str = "profile.rename";
    /// Write this computer's profile as an archive file.
    pub const PROFILE_EXPORT: &str = "profile.export";
    /// Replace this computer's per-computer configuration with an archive's.
    pub const PROFILE_IMPORT: &str = "profile.import";
    /// Delete another computer's profile from the keyboard.
    pub const PROFILE_FORGET_ON_DEVICE: &str = "profile.forget_on_device";
}

/// Notification method names.
pub mod notify {
    /// [`super::Profile`]: sent on subscribe and whenever any member changes. Topic `profile`.
    pub const PROFILE: &str = "profile";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["profile"];

/// Result of `profile.get` and params of the `profile` notification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Profile {
    /// This computer's host id (`""` when the service has none: no `link.host_id`).
    pub host_id: String,
    /// The profile name.
    pub name: String,
    /// The profile's current rev.
    pub rev: String,
    /// The device was last confirmed (STATE or COMMIT, this or an earlier session) to hold `rev`.
    pub synced: bool,
    /// A sync is running now.
    pub syncing: bool,
    /// Service wall-clock ms of that last confirmation; null before the first.
    pub last_sync_ms: Option<u64>,
    /// Why the last sync attempt failed, until a sync succeeds.
    pub error: Option<SyncError>,
    /// Every registered provider's section in the current rev, by name.
    pub sections: Vec<Section>,
    /// The device's last ACTIVE in the current session; null while not linked.
    pub active_on_device: Option<Active>,
    /// The profiles the device holds, as it last reported them.
    pub device_profiles: Vec<DeviceProfile>,
}

/// One section of this computer's profile.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Section {
    /// Section name.
    pub name: String,
    /// Size of the file in the current rev; null when the profile has no such file.
    pub bytes: Option<u64>,
    /// SHA-256 of the file in the current rev; null when the profile has no such file.
    pub sha256: Option<String>,
    /// The provider's last failure (the last good content stays in the profile).
    pub error: Option<String>,
}

/// The profile the device activated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Active {
    /// Its host (null for neutral).
    pub host_id: Option<String>,
    /// Its rev (null for neutral).
    pub rev: Option<String>,
    /// `cache`, `sync` or `neutral`.
    pub source: String,
}

/// One profile on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProfile {
    /// Its host.
    pub host_id: String,
    /// Its name.
    pub name: String,
    /// Its rev.
    pub rev: String,
    /// Total size of its section files.
    pub bytes: u64,
    /// Unix seconds of its last activation, 0 unknown.
    pub last_used: u64,
}

/// Why the last sync attempt failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncError {
    /// One of [`SyncError::CODES`].
    pub code: String,
    /// For humans.
    pub message: String,
}

impl SyncError {
    /// No SD card in the device.
    pub const NO_SD_CARD: &'static str = "no_sd_card";
    /// The device lacks the `profile` capability.
    pub const UNSUPPORTED: &'static str = "unsupported";
    /// No host id (this computer has none, or the device did not get it).
    pub const NO_HOST_ID: &'static str = "no_host_id";
    /// The device's files channel stayed busy for 30 s (retried every 60 s).
    pub const BUSY: &'static str = "busy";
    /// Another ERR from the device (`message` carries it).
    pub const DEVICE: &'static str = "device";
    /// The link dropped during a sync.
    pub const LINK: &'static str = "link";
    /// Every code.
    pub const CODES: &'static [&'static str] = &[
        Self::NO_SD_CARD,
        Self::UNSUPPORTED,
        Self::NO_HOST_ID,
        Self::BUSY,
        Self::DEVICE,
        Self::LINK,
    ];

    /// A sync error.
    pub fn new(code: &str, message: impl Into<String>) -> SyncError {
        SyncError {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// `profile.rename` params and result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameParams {
    /// The new name (1–48 bytes of UTF-8 after trimming, no control characters).
    pub name: String,
}

/// `profile.rename` result: the stored name.
pub type RenameResult = RenameParams;

/// `profile.export` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportParams {
    /// Absolute path of the archive to write.
    pub path: String,
}

/// `profile.export` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportResult {
    /// The path written.
    pub path: String,
    /// Its size.
    pub bytes: u64,
}

/// `profile.import` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportParams {
    /// Absolute path of the archive.
    pub path: String,
    /// Must be `true` (the only mode in v1).
    pub replace: bool,
}

/// `profile.import` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportResult {
    /// The section names whose part the file carried (and a registered provider applied).
    pub parts: Vec<String>,
}

/// `profile.forget_on_device` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetParams {
    /// The profile's host id (32 hex digits).
    pub host_id: String,
}

/// Kept for code written against the scaffold: the old name of [`Profile`].
pub type ProfileState = Profile;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nullable_members_serialise_as_null() {
        let p = Profile::default();
        let v = serde_json::to_value(&p).unwrap();
        for k in ["last_sync_ms", "error", "active_on_device"] {
            assert_eq!(v[k], json!(null), "{k}");
        }
        let s = serde_json::to_value(Section::default()).unwrap();
        assert_eq!(s, json!({"name": "", "bytes": null, "sha256": null, "error": null}));
    }
}
