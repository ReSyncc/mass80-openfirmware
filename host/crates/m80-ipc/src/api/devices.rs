//! `devices.list`, `devices.select`, `devices.reboot` (`host/docs/ipc/devices.md`).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Serial ports and which ones carry the M80 Link (VID/PID and product string).
    pub const DEVICES_LIST: &str = "devices.list";
    /// Restart the linked device (control.REBOOT): normally, into safe mode or into the ROM
    /// download mode.
    pub const DEVICES_REBOOT: &str = "devices.reboot";
    /// Choose the keyboard the `auto` endpoint connects to (`{"device_id": text | null}` → `{}`).
    pub const DEVICES_SELECT: &str = "devices.select";
}

/// Notification method names.
pub mod notify {

}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &[];

/// Result of `devices.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicesList {
    /// Configured endpoint string.
    pub endpoint: String,
    /// VID:PID filter used for `auto`, e.g. `303a:4001`.
    pub usb_filter: String,
    /// USB product string `auto` also requires (`null`: VID/PID only).
    #[serde(default)]
    pub usb_product: Option<String>,
    /// The chosen keyboard's device id as stored (`[devices] device_id`; also when the endpoint is not
    /// `auto`, where it has no effect); null: any matching keyboard (and from an older service).
    #[serde(default)]
    pub selected: Option<String>,
    /// Serial ports found.
    pub ports: Vec<SerialPortEntry>,
}

/// A serial port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerialPortEntry {
    /// OS path.
    pub path: String,
    /// USB vendor id (`null` for non-USB ports).
    pub vid: Option<u16>,
    /// USB product id.
    pub pid: Option<u16>,
    /// USB manufacturer string.
    pub manufacturer: Option<String>,
    /// USB product string.
    pub product: Option<String>,
    /// USB serial number (m80fw: `M80-` + the chip's factory MAC).
    pub serial_number: Option<String>,
    /// True if VID/PID and the product string match the filter (`auto` picks among these).
    pub matches: bool,
    /// The device's identity, for a matching port with an m80fw serial number: the 12 hex digits
    /// HELLO reports as `device_id` (so a port can be told apart, and matched to a link, before it
    /// is opened); `null` otherwise.
    #[serde(default)]
    pub device_id: Option<String>,
    /// What the port is (absent from an older service: not reported).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<PortRole>,
}

/// What a serial port is (`docs/contracts/gaps1/README.md` "Row 32").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortRole {
    /// `matches` is true: VID/PID and product string equal the configured filter.
    Keyboard,
    /// VID `303a`, PID `1001`: the chip's USB-Serial-JTAG, present in safe mode or flash mode (also
    /// while a flashing tool runs); the two cannot be told apart from the port.
    ChipPort,
    /// Anything else (also a keyboard running the stock firmware).
    Other,
}

/// Params of `devices.select`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicesSelectParams {
    /// The keyboard's device id (12 to 32 lowercase hex digits, `SerialPortEntry.device_id`); null:
    /// any matching keyboard.
    pub device_id: Option<String>,
}

/// Params of `devices.reboot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicesRebootParams {
    /// `"normal"` (default), `"safe"` or `"bootloader"`.
    #[serde(default = "default_reboot_mode")]
    pub mode: String,
}

fn default_reboot_mode() -> String {
    "normal".into()
}
