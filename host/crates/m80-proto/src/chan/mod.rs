//! Channel ids and the per-channel message modules.
//!
//! Each channel has one module here (`chan/<name>.rs`, spec `docs/protocol/chan-<n>-<name>.md`) with
//! its `ID`, `method` ids and typed payloads. Channels added by features follow the same layout.

/// Handshake, liveness, time, device info, reboot, channel management.
pub const CONTROL: u8 = 0;
/// Host metrics pushed to the device.
pub const SYSTEM: u8 = 1;
/// File transfer to/from the device SD card.
pub const FILES: u8 = 2;
/// Plugin install / enable / disable / uninstall / list.
pub const PLUGINS: u8 = 3;
/// Reserved for keymap + lighting management (not defined in v1).
pub const KEYBOARD: u8 = 4;
/// First dynamic (per-plugin) channel, allocated with `control.OPEN`.
pub const DYNAMIC_FIRST: u8 = 16;
/// Last dynamic (per-plugin) channel.
pub const DYNAMIC_LAST: u8 = 254;
/// Device log lines (EVT, method 1).
pub const LOG: u8 = 255;

/// Returns true for channels in the dynamic (plugin) range.
pub const fn is_dynamic(chan: u8) -> bool {
    chan >= DYNAMIC_FIRST && chan <= DYNAMIC_LAST
}

/// Dynamic ids the *host* allocates (when answering a device's `OPEN`): even, 16..=254.
pub const fn is_host_allocated(chan: u8) -> bool {
    is_dynamic(chan) && chan.is_multiple_of(2)
}

/// Dynamic ids the *device* allocates (when answering a host's `OPEN`): odd, 17..=253.
pub const fn is_device_allocated(chan: u8) -> bool {
    is_dynamic(chan) && !chan.is_multiple_of(2)
}

/// The dynamic ids the device allocates, in order.
pub fn device_allocated() -> impl Iterator<Item = u8> {
    (DYNAMIC_FIRST + 1..=DYNAMIC_LAST).step_by(2)
}

/// The dynamic ids the host allocates, in order.
pub fn host_allocated() -> impl Iterator<Item = u8> {
    (DYNAMIC_FIRST..=DYNAMIC_LAST).step_by(2)
}

// ---------------------------------------------------------------------------------------------
// Registry: one line per channel module. Append only; git merges this list with the `union` driver
// (see .gitattributes), so parallel feature branches each adding a line never conflict.
channel_modules! {
    control,
    system,
    files,
    plugins,
    log,
    power,
    profile,
    deck,
    media,
    sound,
}
