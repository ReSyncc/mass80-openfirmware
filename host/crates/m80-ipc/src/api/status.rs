//! `status` and the `link` topic (core; `host/docs/IPC.md`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Service, link and device status.
    pub const STATUS: &str = "status";
}

/// Notification method names.
pub mod notify {
    /// Link state changed ([`super::LinkStatus`]). Topic `link`.
    pub const LINK_STATE: &str = "link.state";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["link"];

/// Result of `status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// The service itself.
    pub service: ServiceInfo,
    /// Device link.
    pub link: LinkStatus,
    /// Current STATS stream settings.
    pub stats_stream: super::StatsStream,
    /// Last stats sample pushed to the device (`null` if none since start).
    pub last_stats: Option<super::StatsSnapshot>,
    /// The service's problems, in their order (`docs/contracts/lifecycle/`; absent from an older service: none).
    #[serde(default)]
    pub problems: Vec<super::service::Problem>,
}

/// Service information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceInfo {
    /// Service version.
    pub version: String,
    /// Process id.
    pub pid: u32,
    /// Milliseconds since the service started.
    pub uptime_ms: u64,
    /// IPC socket / pipe path.
    pub ipc_path: String,
    /// Config file path (may not exist; defaults are used then).
    pub config_path: String,
    /// `api_major`, `exe`, `started_by`, `log_path` (`docs/contracts/lifecycle/ipc.md` §1).
    #[serde(flatten)]
    pub process: super::service::ProcessInfo,
    /// The service's wall clock (Unix ms) when the device last answered a TIME_SET (after a handshake,
    /// hourly, or `time.sync`); null before the first in this service run (and from an older service);
    /// kept across link loss (`docs/contracts/gaps1/README.md` "Rows 29 and 30").
    #[serde(default)]
    pub last_time_sync_ms: Option<u64>,
}

/// Link status (also the `link.state` notification payload).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkStatus {
    /// `connecting` | `handshaking` | `linked` | `waiting` | `stopped`.
    pub state: String,
    /// Endpoint description, e.g. `tcp://127.0.0.1:7880` or `auto (usb 303a:4001)`.
    pub endpoint: String,
    /// Device session counter: increments on every successful handshake (0 = never linked).
    pub generation: u64,
    /// Consecutive attempt number while `connecting` / `waiting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
    /// Delay before the next attempt while `waiting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_in_ms: Option<u64>,
    /// Why the last attempt/session ended while `waiting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// Device details while `linked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceInfo>,
}

/// The linked device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// Firmware name.
    pub fw: String,
    /// Firmware version.
    pub fw_ver: String,
    /// Device id, lowercase hex.
    pub device_id: String,
    /// Protocol major version.
    pub proto: u32,
    /// Negotiated maximum frame size.
    pub max_frame: u32,
    /// Advertised capabilities.
    pub caps: Vec<String>,
    /// Unix ms when this session was established.
    pub linked_at_ms: u64,
    /// The device's boot id for this session (changes on every device restart); omitted if the
    /// firmware does not report one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot_id: Option<u64>,
    /// Latest INFO (refreshed by the keepalive), if the device answers INFO.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<DeviceStatus>,
    /// The pager page the keyboard shows now (`home`, `stats`, `settings`, …: control GET `ui.page`
    /// and PAGE_SHOWN, `docs/contracts/gaps1/README.md` "Row 3"); omitted while unknown (no answer
    /// yet, or a firmware without the key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// Device INFO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceStatus {
    /// Milliseconds since device boot.
    pub uptime_ms: u64,
    /// Free heap, bytes.
    pub heap_free: u64,
    /// Free PSRAM, bytes.
    pub psram_free: u64,
    /// SD capacity, bytes.
    pub sd_total: u64,
    /// SD free space, bytes.
    pub sd_free: u64,
    /// Brightness 0–100.
    pub brightness: u32,
    /// Consecutive unconfirmed boots, this one included until it is confirmed (safe mode after 3
    /// failed starts); omitted if the firmware does not report it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot_count: Option<u64>,
    /// Why the device last reset (`"poweron"`, `"sw"`, `"panic"`, `"task_wdt"`, ...); omitted if
    /// the firmware does not report it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_reason: Option<String>,
    /// The M-Panel trigger's samples and arming (`docs/contracts/hw-align`); omitted if the
    /// firmware does not report it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<PanelStatus>,
    /// m80fw's raw M-Panel contacts byte of this boot's early read; omitted if not reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pogo: Option<u64>,
    /// Every other INFO key the firmware sent, as JSON (CBOR byte strings as `{"$bytes": hex}`),
    /// so keys a newer firmware adds (e.g. a build id or build profile) come through without a
    /// service change; omitted when empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// INFO `panel` (`docs/contracts/hw-align`, "M-Panel trigger"). A sample is the contacts byte (bit
/// n = contact n, 0xFF = no M-Panel); null = not sampled (yet), unstable or unreadable, or nothing
/// stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelStatus {
    /// Sampled early in this boot.
    pub early: Option<u64>,
    /// Sampled again when this boot was confirmed.
    pub late: Option<u64>,
    /// Stored by an earlier confirmed boot.
    pub seen: Option<u64>,
    /// The safe-mode panel trigger is armed.
    pub armed: bool,
}
