//! `sound.*` and the `sound` topic: the computer's volume, mute and microphone on the keyboard
//! (`host/docs/ipc/sound.md`, contract `docs/contracts/sound/ipc.md`). The two per-computer switches
//! are not set here: they are `home.set {"sound"}` and `home.set {"sound_level"}`; `sound.get`
//! reports them.

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// The sound state: the switches, the capability, the output and the microphone, the keyboard.
    pub const SOUND_GET: &str = "sound.get";
    /// Sets the output's volume (also unmutes it), the same path as the keyboard's slider.
    pub const SOUND_SET_VOLUME: &str = "sound.set_volume";
    /// Mutes or unmutes the output.
    pub const SOUND_SET_MUTE: &str = "sound.set_mute";
    /// Mutes or unmutes the microphone.
    pub const SOUND_SET_MIC_MUTE: &str = "sound.set_mic_mute";
}

/// Notification method names.
pub mod notify {
    /// The whole [`super::Sound`], on subscribe and whenever a member changes. Topic `sound`.
    pub const SOUND: &str = "sound";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["sound"];

/// `-32602` `data.reason` codes of `sound.set_*`.
pub mod reason {
    /// Sound controls are off for this computer.
    pub const OFF: &str = "off";
    /// There is no output device.
    pub const NO_OUTPUT: &str = "no_output";
    /// The output has no volume control the computer can set.
    pub const NO_VOLUME_CONTROL: &str = "no_volume_control";
    /// The output or the microphone has no mute control the computer can set.
    pub const NO_MUTE_CONTROL: &str = "no_mute_control";
    /// There is no microphone.
    pub const NO_MICROPHONE: &str = "no_microphone";
    /// The system returned an error.
    pub const REFUSED: &str = "refused";
}

/// Result of `sound.get` and `sound.set_*`, params of the `sound` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// `[home] sound`: the entry point on the keyboard and reading the computer's sound at all.
    pub enabled: bool,
    /// `[home] sound_level`: the keyboard's level bar for changes made elsewhere.
    pub level_bar: bool,
    /// What this computer offers.
    pub capability: Capability,
    /// The default output as read now; null when there is none and while `enabled` is false.
    pub output: Option<Output>,
    /// The default input as read now; null when there is none and while `enabled` is false.
    pub input: Option<Input>,
    /// The keyboard's side; null while not linked or when the keyboard lacks `sound`.
    pub device: Option<Device>,
}

/// What this computer offers (the app's "This computer" row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    /// `full` | `unavailable` | `unknown` (until the first read of this service run).
    pub level: String,
    /// With `unavailable`: `not_supported`, `no_source`, `source_none`, `coreaudio_failed`,
    /// `wasapi_failed`; null otherwise.
    pub reason: Option<String>,
    /// For people (English, one line); do not parse it.
    pub message: Option<String>,
    /// `macos` | `windows` | `fake` | `none`: which source kind runs.
    pub source: String,
    /// The current output has a volume control the computer can set; null unless `full`.
    pub volume: Option<bool>,
    /// The current output has a mute the computer can set; null unless `full`.
    pub mute: Option<bool>,
    /// There is a microphone; null unless `full`.
    pub microphone: Option<bool>,
}

/// The default output device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    /// The name the system gives it.
    pub name: String,
    /// `built_in` | `usb` | `bluetooth` | `hdmi` | `display_port` | `airplay` | `virtual` |
    /// `aggregate` | `other`.
    pub transport: String,
    /// The level 0–100 whenever the system reports one (null: no level at all).
    pub volume: Option<u8>,
    /// The level can be set.
    pub volume_settable: bool,
    /// Muted (null: no mute control).
    pub muted: Option<bool>,
    /// The mute can be set.
    pub mute_settable: bool,
}

/// The default input device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    /// The name the system gives it.
    pub name: String,
    /// Muted (null: no mute control).
    pub muted: Option<bool>,
    /// The mute can be set.
    pub mute_settable: bool,
    /// Some app is running a microphone input (any microphone; never which app); null: the system
    /// cannot tell.
    pub in_use: Option<bool>,
}

/// The keyboard's side of this session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// `on` of the last STATE the keyboard accepted in this session.
    pub on: bool,
    /// Keyboard requests answered in this session.
    pub requests: u64,
}

/// Params of `sound.set_volume`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetVolumeParams {
    /// 0–100.
    pub volume: u8,
}

/// Params of `sound.set_mute` and `sound.set_mic_mute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetMuteParams {
    /// Mute (true) or unmute (false).
    pub muted: bool,
}
