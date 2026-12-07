//! `files.*` and the `transfers` topic (`host/docs/ipc/files.md`, contract
//! `docs/contracts/files/ipc.md`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Method names.
pub mod method {
    /// List a device directory.
    pub const FILES_LIST: &str = "files.list";
    /// Stat a device path.
    pub const FILES_STAT: &str = "files.stat";
    /// Create a device directory (and its parents).
    pub const FILES_MKDIR: &str = "files.mkdir";
    /// Delete a device file or directory.
    pub const FILES_DELETE: &str = "files.delete";
    /// Queue an upload of a local file to the device SD card.
    pub const FILES_PUSH: &str = "files.push";
    /// Queue a download of a device file to a local path.
    pub const FILES_PULL: &str = "files.pull";
    /// Cancel a queued or running transfer.
    pub const FILES_CANCEL: &str = "files.cancel";
    /// Queued, running and recently finished transfers.
    pub const FILES_TRANSFERS: &str = "files.transfers";
    /// Forget finished transfers.
    pub const FILES_CLEAR_FINISHED: &str = "files.clear_finished";
    /// Move a device file or directory, also across directories; never replaces
    /// (`docs/contracts/gaps1/README.md` "Row 24").
    pub const FILES_RENAME: &str = "files.rename";
}

/// Notification method names.
pub mod notify {
    /// A transfer changed ([`super::Transfer`]). Topic `transfers`.
    pub const TRANSFERS: &str = "transfers";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["transfers"];

/// Default `limit` of `files.list`.
pub const LIST_LIMIT_DEFAULT: u32 = 1000;
/// Largest accepted `limit` of `files.list`.
pub const LIST_LIMIT_MAX: u32 = 100_000;

/// Params with a single device path (`files.stat`, `files.mkdir`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesPathParams {
    /// Absolute device path.
    pub path: String,
}

/// Params of `files.rename`: absolute device paths (neither `/`); the result is `{}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesRenameParams {
    /// The file or directory moved.
    pub from: String,
    /// Its new path (nothing may exist there).
    pub to: String,
}

/// Params of `files.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesListParams {
    /// Directory (absolute device path).
    pub path: String,
    /// Maximum entries to return (1..=100000, default 1000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One directory entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Name (no path).
    pub name: String,
    /// Size in bytes (0 for directories).
    pub size: u64,
    /// True for directories.
    pub dir: bool,
    /// Modification time, Unix seconds (see [`FileStat::mtime`]); absent when the device reports
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<u64>,
}

/// Result of `files.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesList {
    /// Entries in device order.
    pub entries: Vec<FileEntry>,
    /// More entries exist beyond `limit`.
    pub truncated: bool,
}

/// Result of `files.stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStat {
    /// Size in bytes (0 for directories).
    pub size: u64,
    /// True for directories.
    pub dir: bool,
    /// Modification time, Unix seconds: the device's FAT timestamp (local time, 2 s resolution)
    /// interpreted in the time zone the device was last given (TIME_SET); absent when the file has
    /// no timestamp (the device reports 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<u64>,
}

/// Params of `files.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesDeleteParams {
    /// Absolute device path (not `/`).
    pub path: String,
    /// Delete a directory tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recursive: Option<bool>,
}

/// Params of `files.push`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesPushParams {
    /// Absolute local path of the file to upload.
    pub local: String,
    /// Absolute device path, e.g. `/wallpapers/cat.png`. Parent directories are created.
    pub remote: String,
}

/// Params of `files.pull`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesPullParams {
    /// Absolute device path of the file to download.
    pub remote: String,
    /// Absolute local destination (its directory must exist; replaced when complete).
    pub local: String,
}

/// Result of `files.push` / `files.pull`: the queued transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesPushResult {
    /// Transfer id (matches `transfers` notifications).
    pub xfer_id: u64,
}

/// Result of `files.pull` (same shape as [`FilesPushResult`]).
pub type FilesPullResult = FilesPushResult;

/// Params of `files.cancel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesCancelParams {
    /// Transfer to cancel.
    pub xfer_id: u64,
}

/// Result of `files.transfers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransfersList {
    /// Queued, running and recently finished transfers, by `xfer_id`.
    pub transfers: Vec<Transfer>,
}

/// Direction of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XferDir {
    /// Local → device.
    Push,
    /// Device → local.
    Pull,
}

/// State of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XferState {
    /// Waiting for its turn.
    Queued,
    /// In progress.
    Running,
    /// Completed.
    Done,
    /// Failed (see [`Transfer::error`]).
    Failed,
    /// Cancelled with `files.cancel`.
    Cancelled,
}

impl XferState {
    /// `done`, `failed` or `cancelled`.
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            XferState::Done | XferState::Failed | XferState::Cancelled
        )
    }
}

/// Why a transfer failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferError {
    /// Device ERR code (positive) when the device rejected the transfer, else the (negative)
    /// JSON-RPC error code the failure maps to.
    pub code: i64,
    /// Human-readable message.
    pub message: String,
    /// For device errors: `{device_code, device_error, device_msg}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// A transfer: the params of a `transfers` notification and the entries of `files.transfers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    /// Transfer id (unique per service run, increasing in submission order).
    pub xfer_id: u64,
    /// `push` or `pull`.
    pub dir: XferDir,
    /// Local path.
    pub local: String,
    /// Device path.
    pub remote: String,
    /// Push: bytes acknowledged by the device; pull: bytes written locally.
    pub bytes: u64,
    /// Push: local size; pull: remote size (0 until started).
    pub total: u64,
    /// State.
    pub state: XferState,
    /// Only when `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<TransferError>,
}

/// Former name of [`Transfer`] (the payload of the `transfers` topic).
pub type TransferProgress = Transfer;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transfer_json_shape() {
        let t = Transfer {
            xfer_id: 3,
            dir: XferDir::Pull,
            local: "/l".into(),
            remote: "/r".into(),
            bytes: 1,
            total: 2,
            state: XferState::Running,
            error: None,
        };
        assert_eq!(
            serde_json::to_value(&t).unwrap(),
            json!({"xfer_id": 3, "dir": "pull", "local": "/l", "remote": "/r", "bytes": 1,
                   "total": 2, "state": "running"})
        );
        let p: FilesListParams = serde_json::from_value(json!({"path": "/"})).unwrap();
        assert_eq!(p.limit, None);
        let e = FileEntry {
            name: "a".into(),
            size: 1,
            dir: false,
            mtime: None,
        };
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({"name": "a", "size": 1, "dir": false})
        );
    }
}
