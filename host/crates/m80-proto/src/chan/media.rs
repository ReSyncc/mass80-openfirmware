//! Channel 8 — media (`docs/contracts/media/channel.md`): now playing on the keyboard's Home.
//!
//! | method | name | dir | kind | payload |
//! |---|---|---|---|---|
//! | 1 | STATE | host→dev | REQ | [`State`] → `{}` ([`Ack`]) |
//! | 2 | COMMAND | dev→host | REQ | [`CommandReq`] → [`CommandRsp`] |
//!
//! STATE replaces the whole state (an absent key means "not given"); the service chooses the
//! [`Form`]. Texts are limited in bytes ([`TITLE_MAX`], [`ARTIST_MAX`], [`SOURCE_MAX`], [`APP_MAX`]),
//! `rate` is in thousandths ([`RATE_MAX`]). `can` lists the transport commands the player honours
//! now, in [`Cmd::ALL`] order (absent: all three enabled).
//!
//! Errors: an ill-typed or missing STATE key is ERR 2 whose `msg` is the key (vector
//! `media_state_err_form`); a COMMAND whose `cmd` is absent, not text or unknown is ERR 2 `cmd`
//! (`media_command_err_cmd`).

use alloc::string::String;
use alloc::vec::Vec;

use crate::cbor::Value;
use crate::msg::{cbor_map, request, Ack, Field, PayloadError};

/// Channel id.
pub const ID: u8 = 8;

/// HELLO capability string implied by this channel.
pub const CAP: &str = "media";

/// The smallest negotiated `max_frame` a STATE is sent with (the largest STATE is 557 bytes on the
/// wire).
pub const MIN_MAX_FRAME: usize = 1024;

/// `title`: at most this many bytes of UTF-8.
pub const TITLE_MAX: usize = 128;
/// `artist`: at most this many bytes.
pub const ARTIST_MAX: usize = 128;
/// `source`: at most this many bytes (`A`–`Z`, `0`–`9`, space).
pub const SOURCE_MAX: usize = 24;
/// `app`: at most this many bytes.
pub const APP_MAX: usize = 48;
/// `rate`: at most this many thousandths.
pub const RATE_MAX: u32 = 8000;
/// A COMMAND answer's `reason`: 1 to this many bytes.
pub const REASON_MAX: usize = 48;

/// Method ids on the media channel.
pub mod method {
    /// host→dev REQ carrying [`super::State`] → `{}`.
    pub const STATE: u16 = 1;
    /// dev→host REQ carrying [`super::CommandReq`] → [`super::CommandRsp`].
    pub const COMMAND: u16 = 2;
}

/// The reasons the service answers a COMMAND with (`{"ok": false, "reason"}`).
pub mod reason {
    /// No app owns now playing (or an excluded one does).
    pub const NOTHING_PLAYING: &str = "nothing playing";
    /// The command is not in the session's `can`, the player has that button disabled, or the
    /// system cannot send it. The keyboard shows no toast for it.
    pub const NOT_SUPPORTED: &str = "not supported";
    /// Media is off for this computer.
    pub const MEDIA_OFF: &str = "media is off";
    /// The system did not answer within 2 s.
    pub const NO_REPLY: &str = "no reply";
    /// The player refused the command.
    pub const REFUSED: &str = "refused";
}

/// The widget's form (STATE `form`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Form {
    /// Cover, texts, position, artwork background.
    Full,
    /// Placeholder tile instead of the cover, no background.
    NoArtwork,
    /// Only the app's name and the buttons.
    Transport,
    /// No widget.
    Absent,
}

impl Form {
    /// Every form, in documentation order.
    pub const ALL: [Form; 4] = [Form::Full, Form::NoArtwork, Form::Transport, Form::Absent];

    /// The wire text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Form::Full => "full",
            Form::NoArtwork => "no_artwork",
            Form::Transport => "transport",
            Form::Absent => "absent",
        }
    }

    /// Parses a known form's text.
    pub fn parse(s: &str) -> Option<Form> {
        Form::ALL.iter().copied().find(|f| f.as_str() == s)
    }

    /// True for the forms that carry `track` (all but `absent`).
    pub const fn has_track(self) -> bool {
        !matches!(self, Form::Absent)
    }
}

impl core::fmt::Display for Form {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Field for Form {
    fn to_field(&self) -> Option<Value> {
        Some(Value::text(self.as_str()))
    }
    /// The device rule: an unknown form text (a newer service's) is `absent`; anything but text is
    /// an error naming the key.
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Text(s)) => Ok(Form::parse(s).unwrap_or(Form::Absent)),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "text",
            }),
        }
    }
}

/// A transport command (COMMAND `cmd`, STATE `can` entries).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cmd {
    /// Previous track.
    Previous,
    /// Play or pause (toggles; the player decides).
    PlayPause,
    /// Next track.
    Next,
}

impl Cmd {
    /// The three commands in the order `can` lists them.
    pub const ALL: [Cmd; 3] = [Cmd::Previous, Cmd::PlayPause, Cmd::Next];

    /// The wire text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Cmd::Previous => "previous",
            Cmd::PlayPause => "play_pause",
            Cmd::Next => "next",
        }
    }

    /// Parses the wire text.
    pub fn parse(s: &str) -> Option<Cmd> {
        Cmd::ALL.iter().copied().find(|c| c.as_str() == s)
    }
}

impl core::fmt::Display for Cmd {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Field for Cmd {
    fn to_field(&self) -> Option<Value> {
        Some(Value::text(self.as_str()))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        match v {
            None => Err(PayloadError::Missing(key)),
            Some(Value::Text(s)) => Cmd::parse(s).ok_or(PayloadError::Invalid {
                key,
                reason: "unknown command",
            }),
            Some(_) => Err(PayloadError::Type {
                key,
                expected: "text",
            }),
        }
    }
}

cbor_map! {
    /// STATE: the whole now-playing state as the widget should show it (channel.md "STATE").
    /// Wire order is canonical CBOR regardless of the field order here.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct State {
        /// The form the service chose.
        pub form: Form,
        /// Track generation, 1–4294967295 (all forms but `absent`).
        pub track: Option<u32>,
        /// true: the pause glyph; false or absent: the play glyph.
        pub playing: Option<bool>,
        /// The commands the player honours now, as texts in [`Cmd::ALL`] order (absent: all
        /// three; empty: none). Texts, so a newer service's names decode too.
        pub can: Option<Vec<String>>,
        /// At most [`TITLE_MAX`] bytes (`full`, `no_artwork`).
        pub title: Option<String>,
        /// At most [`ARTIST_MAX`] bytes.
        pub artist: Option<String>,
        /// Upper-case label, at most [`SOURCE_MAX`] bytes.
        pub source: Option<String>,
        /// The app's name, at most [`APP_MAX`] bytes.
        pub app: Option<String>,
        /// The track's length; absent or 0: no position.
        pub dur_ms: Option<u64>,
        /// The position at `ts_ms`.
        pub pos_ms: Option<u64>,
        /// Host Unix time in ms at which `pos_ms` was true.
        pub ts_ms: Option<u64>,
        /// Playback speed in thousandths, at most [`RATE_MAX`].
        pub rate: Option<u32>,
        /// SHA-256 of the 84 x 84 cover file `/cache/media/<hex>` (`full`).
        pub cover: Option<[u8; 32]>,
        /// SHA-256 of the 480 x 480 background file (`full`).
        pub bg: Option<[u8; 32]>,
    }
}

impl State {
    /// `{"form": "absent"}`.
    pub fn absent() -> State {
        State {
            form: Form::Absent,
            track: None,
            playing: None,
            can: None,
            title: None,
            artist: None,
            source: None,
            app: None,
            dur_ms: None,
            pos_ms: None,
            ts_ms: None,
            rate: None,
            cover: None,
            bg: None,
        }
    }

    /// Checks the device rules that decoding alone does not (channel.md "Device rules"): `track`
    /// present in every form but `absent`. Returns the offending key.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.form.has_track() && self.track.is_none() {
            return Err("track");
        }
        Ok(())
    }
}

request!(State, ID, method::STATE, Ack);

/// `can` as sent: the names of the enabled commands in [`Cmd::ALL`] order.
pub fn can_names(enabled: impl Fn(Cmd) -> bool) -> Vec<String> {
    Cmd::ALL
        .iter()
        .filter(|c| enabled(**c))
        .map(|c| String::from(c.as_str()))
        .collect()
}

/// Whether a received `can` enables `cmd` (absent: everything; names other than the three are
/// ignored; order and repeats do not matter).
pub fn can_allows(can: Option<&[String]>, cmd: Cmd) -> bool {
    can.is_none_or(|names| names.iter().any(|n| n == cmd.as_str()))
}

/// `s` cut to at most `max` bytes at a character boundary.
pub fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

cbor_map! {
    /// COMMAND request: a button pressed on the keyboard.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CommandReq {
        /// Which button.
        pub cmd: Cmd,
    }
}

cbor_map! {
    /// COMMAND response: `{"ok": true}` or `{"ok": false, "reason": text}`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CommandRsp {
        /// The command was handed to the player.
        pub ok: bool,
        /// Why not (1–48 bytes; [`reason`]).
        pub reason: Option<String>,
    }
}

impl CommandRsp {
    /// `{"ok": true}`.
    pub fn ok() -> CommandRsp {
        CommandRsp {
            ok: true,
            reason: None,
        }
    }

    /// `{"ok": false, "reason": reason}` (cut to [`REASON_MAX`] bytes).
    pub fn failed(reason: &str) -> CommandRsp {
        CommandRsp {
            ok: false,
            reason: Some(String::from(cut(reason, REASON_MAX))),
        }
    }
}

request!(CommandReq, ID, method::COMMAND, CommandRsp);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::Message;
    use alloc::vec;

    #[test]
    fn unknown_form_is_absent_and_a_number_is_an_error() {
        let v = Value::Map(vec![(Value::text("form"), Value::text("hologram"))]);
        assert_eq!(State::from_value(&v).unwrap().form, Form::Absent);
        let v = Value::Map(vec![(Value::text("form"), Value::from(3u64))]);
        assert!(matches!(
            State::from_value(&v),
            Err(PayloadError::Type { key: "form", .. })
        ));
        let v = Value::Map(vec![(Value::text("form"), Value::text("full"))]);
        assert_eq!(State::from_value(&v).unwrap().check(), Err("track"));
        assert_eq!(State::absent().check(), Ok(()));
    }

    #[test]
    fn can_and_cut() {
        assert_eq!(can_names(|c| c == Cmd::PlayPause), ["play_pause"]);
        assert_eq!(can_names(|_| true), ["previous", "play_pause", "next"]);
        assert!(can_names(|_| false).is_empty());
        assert!(can_allows(None, Cmd::Next));
        let names = vec![String::from("next"), String::from("rewind")];
        assert!(can_allows(Some(&names), Cmd::Next));
        assert!(!can_allows(Some(&names), Cmd::Previous));
        assert!(!can_allows(Some(&[]), Cmd::PlayPause));
        assert_eq!(cut("abc", 2), "ab");
        assert_eq!(cut("éé", 3), "é");
        assert_eq!(cut("éé", 4), "éé");
        let long: String = core::iter::repeat_n('x', 60).collect();
        assert_eq!(CommandRsp::failed(&long).reason.unwrap().len(), 48);
    }

    #[test]
    fn bad_cmd_names_the_key() {
        let v = Value::Map(vec![(Value::text("cmd"), Value::text("rewind"))]);
        assert!(matches!(
            CommandReq::from_value(&v),
            Err(PayloadError::Invalid { key: "cmd", .. })
        ));
        assert_eq!(
            CommandReq::decode(&[0xa0]),
            Err(PayloadError::Missing("cmd"))
        );
    }
}
