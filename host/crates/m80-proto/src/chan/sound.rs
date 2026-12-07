//! Channel 9 — sound (`docs/contracts/sound/channel.md`): the computer's volume, mute and microphone
//! on the keyboard.
//!
//! | method | name | dir | kind | payload |
//! |---|---|---|---|---|
//! | 1 | STATE | host→dev | REQ | [`State`] → `{}` ([`Ack`]) |
//! | 2 | SET_VOLUME | dev→host | REQ | [`SetVolume`] → [`Answer`] |
//! | 3 | SET_MUTE | dev→host | REQ | [`SetMute`] (the output) → [`Answer`] |
//! | 4 | SET_MIC_MUTE | dev→host | REQ | [`SetMicMute`] (the microphone) → [`Answer`] |
//!
//! STATE replaces the whole state (an absent key means "not given"). Presence carries the
//! capability: `vol`, `muted` and `mic_muted` are present only when the control exists and can be
//! set. `name` is at most [`NAME_MAX`] bytes, an answer's `reason` 1 to [`REASON_MAX`].
//!
//! Errors: an ill-typed or missing STATE key is ERR 2 whose `msg` is the key (vector
//! `sound_state_err_on`); SET_VOLUME with `vol` absent, not an unsigned integer or above 100 is ERR 2
//! `vol` (`sound_set_volume_err_vol`); SET_MUTE / SET_MIC_MUTE with `muted` absent or not a bool is
//! ERR 2 `muted` (`sound_set_mute_err_muted`).

use alloc::string::String;

use crate::msg::{cbor_map, request, Ack, PayloadError};

pub use super::media::cut;

/// Channel id.
pub const ID: u8 = 9;

/// HELLO capability string implied by this channel.
pub const CAP: &str = "sound";

/// `name`: at most this many bytes of UTF-8 (cut at a character boundary).
pub const NAME_MAX: usize = 64;
/// An answer's `reason`: 1 to this many bytes.
pub const REASON_MAX: usize = 48;
/// The largest volume (`vol`, percent).
pub const VOL_MAX: u32 = 100;

/// Method ids on the sound channel.
pub mod method {
    /// host→dev REQ carrying [`super::State`] → `{}`.
    pub const STATE: u16 = 1;
    /// dev→host REQ carrying [`super::SetVolume`] → [`super::Answer`].
    pub const SET_VOLUME: u16 = 2;
    /// dev→host REQ carrying [`super::SetMute`] → [`super::Answer`].
    pub const SET_MUTE: u16 = 3;
    /// dev→host REQ carrying [`super::SetMicMute`] → [`super::Answer`].
    pub const SET_MIC_MUTE: u16 = 4;
}

/// The reasons the service answers a request with (`{"ok": false, "reason"}`), shown on the keyboard
/// as "<Label> failed: <reason>" (channel.md, amended on 2026-11-15).
pub mod reason {
    /// Sound controls are off for this computer (`[home] sound`).
    pub const OFF: &str = "turned off in app";
    /// The earlier text of [`OFF`], still carried by the golden frame `sound_set_off_rsp` (README, the
    /// amendment of 2026-11-15); the service no longer sends it.
    pub const OFF_BEFORE_2026_11_15: &str = "sound is off";
    /// No source on this computer (capability unavailable).
    pub const NOT_SUPPORTED: &str = "not supported";
    /// There is no output device (SET_VOLUME, SET_MUTE).
    pub const NO_OUTPUT: &str = "no output";
    /// The output's volume cannot be set.
    pub const NO_VOLUME_CONTROL: &str = "no volume control";
    /// The output or the microphone has no mute control the computer can set.
    pub const NO_MUTE_CONTROL: &str = "no mute control";
    /// There is no input device (SET_MIC_MUTE).
    pub const NO_MICROPHONE: &str = "no microphone";
    /// The system did not complete the change within 800 ms.
    pub const NO_REPLY: &str = "no reply";
    /// The system returned an error.
    pub const NOT_ACCEPTED: &str = "not accepted";
}

cbor_map! {
    /// STATE: the whole sound state of this computer as the keyboard should show it (channel.md
    /// "STATE"). Wire order is canonical CBOR regardless of the field order here.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct State {
        /// Required. false: sound controls are off or not available; every other key is ignored.
        pub on: bool,
        /// true: show the level bar for changes made elsewhere (sent only when true).
        pub hud: Option<bool>,
        /// The output device's name, at most [`NAME_MAX`] bytes. Absent: no output device.
        pub name: Option<String>,
        /// The output's volume 0–100, only when it can be read and set. Absent: no volume control.
        pub vol: Option<u32>,
        /// The output is muted, only when it has a settable mute. Absent: no mute control.
        pub muted: Option<bool>,
        /// true: there is a microphone (a default input device).
        pub mic: Option<bool>,
        /// The microphone is muted, only when it has a settable mute.
        pub mic_muted: Option<bool>,
        /// Some app runs a microphone input now. Absent: the computer cannot tell.
        pub mic_use: Option<bool>,
    }
}

impl State {
    /// `{"on": false}`.
    pub fn off() -> State {
        State {
            on: false,
            hud: None,
            name: None,
            vol: None,
            muted: None,
            mic: None,
            mic_muted: None,
            mic_use: None,
        }
    }

    /// The state as the keyboard applies it (channel.md "Device rules"): `vol` above 100 is 100, a
    /// `name` longer than [`NAME_MAX`] bytes is cut at a character boundary.
    pub fn normalized(mut self) -> State {
        self.vol = self.vol.map(|v| v.min(VOL_MAX));
        if let Some(n) = &self.name {
            if n.len() > NAME_MAX {
                self.name = Some(String::from(cut(n, NAME_MAX)));
            }
        }
        self
    }
}

request!(State, ID, method::STATE, Ack);

cbor_map! {
    /// SET_VOLUME: the slider moved (absolute, 0–100; also unmutes the output).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetVolume {
        /// The volume asked for, 0–100.
        pub vol: u32,
    }
}

impl SetVolume {
    /// Checks the rule decoding alone does not: `vol` at most 100. Returns the offending key.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.vol > VOL_MAX {
            return Err("vol");
        }
        Ok(())
    }

    /// Decodes and checks: any failure names the key `vol` (channel.md "Errors").
    pub fn parse(payload: &[u8]) -> Result<SetVolume, PayloadError> {
        use crate::msg::Message;
        let v = SetVolume::decode(payload)?;
        v.check().map_err(|key| PayloadError::Invalid {
            key,
            reason: "above 100",
        })?;
        Ok(v)
    }
}

request!(SetVolume, ID, method::SET_VOLUME, Answer);

cbor_map! {
    /// SET_MUTE: mute (true) or unmute (false) the output.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetMute {
        /// Mute or unmute.
        pub muted: bool,
    }
}

request!(SetMute, ID, method::SET_MUTE, Answer);

cbor_map! {
    /// SET_MIC_MUTE: mute (true) or unmute (false) the microphone.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetMicMute {
        /// Mute or unmute.
        pub muted: bool,
    }
}

request!(SetMicMute, ID, method::SET_MIC_MUTE, Answer);

cbor_map! {
    /// The answer to SET_VOLUME, SET_MUTE and SET_MIC_MUTE: `{"ok": true, …read back}` or
    /// `{"ok": false, "reason": text}`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Answer {
        /// Applied.
        pub ok: bool,
        /// Why not (1–48 bytes; [`reason`]).
        pub reason: Option<String>,
        /// SET_VOLUME: the output's volume read back.
        pub vol: Option<u32>,
        /// SET_VOLUME (after the unmute) and SET_MUTE: the output's mute read back.
        pub muted: Option<bool>,
        /// SET_MIC_MUTE: the microphone's mute read back.
        pub mic_muted: Option<bool>,
    }
}

impl Answer {
    /// `{"ok": true}` (the read-back members are set by the caller).
    pub fn ok() -> Answer {
        Answer {
            ok: true,
            reason: None,
            vol: None,
            muted: None,
            mic_muted: None,
        }
    }

    /// `{"ok": false, "reason": reason}` (cut to [`REASON_MAX`] bytes).
    pub fn failed(reason: &str) -> Answer {
        Answer {
            ok: false,
            reason: Some(String::from(cut(reason, REASON_MAX))),
            ..Answer::ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cbor::Value;
    use crate::msg::Message;
    use alloc::vec;

    #[test]
    fn on_is_required_and_keys_are_typed() {
        assert_eq!(State::decode(&[0xa0]), Err(PayloadError::Missing("on")));
        let v = Value::Map(vec![(Value::text("on"), Value::from(1u64))]);
        assert!(matches!(
            State::from_value(&v),
            Err(PayloadError::Type { key: "on", .. })
        ));
        let v = Value::Map(vec![
            (Value::text("on"), Value::Bool(true)),
            (Value::text("vol"), Value::text("50")),
        ]);
        assert!(matches!(
            State::from_value(&v),
            Err(PayloadError::Type { key: "vol", .. })
        ));
        let v = Value::Map(vec![
            (Value::text("on"), Value::Bool(true)),
            (Value::text("future"), Value::from(7u64)),
        ]);
        assert_eq!(
            State::from_value(&v).unwrap(),
            State {
                on: true,
                ..State::off()
            }
        );
    }

    #[test]
    fn the_device_clamps_and_cuts() {
        let long: String = core::iter::repeat_n('é', 35).collect();
        let s = State {
            on: true,
            vol: Some(150),
            name: Some(long),
            ..State::off()
        }
        .normalized();
        assert_eq!(s.vol, Some(100));
        assert_eq!(s.name.as_ref().unwrap().len(), 64);
        assert!(s.name.unwrap().chars().all(|c| c == 'é'));
    }

    #[test]
    fn set_volume_rules() {
        assert_eq!(
            SetVolume::parse(&SetVolume { vol: 100 }.encode()),
            Ok(SetVolume { vol: 100 })
        );
        assert!(matches!(
            SetVolume::parse(&SetVolume { vol: 101 }.encode()),
            Err(PayloadError::Invalid { key: "vol", .. })
        ));
        assert_eq!(SetVolume::parse(&[0xa0]), Err(PayloadError::Missing("vol")));
        assert_eq!(SetMute::decode(&[0xa0]), Err(PayloadError::Missing("muted")));
        let long: String = core::iter::repeat_n('x', 60).collect();
        assert_eq!(Answer::failed(&long).reason.unwrap().len(), 48);
    }
}
