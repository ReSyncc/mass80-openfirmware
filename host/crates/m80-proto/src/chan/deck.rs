//! Channel 5 — deck (`docs/contracts/deck/channel.md`): Quick Actions' live button state, presses,
//! the page shown and acknowledgements. The layout is not on this channel: it reaches the device as
//! the profile section `deck.cbor` (`docs/contracts/deck/README.md`).
//!
//! | method | name | dir | kind | payload |
//! |---|---|---|---|---|
//! | 1 | — | — | — | retired (was LAYOUT_SET); a host REQ of it gets ERR 1 "unknown method" |
//! | 2 | STATE_SET | host→dev | EVT | [`StateSet`] |
//! | 3 | INPUT | dev→host | EVT | [`Input`] |
//! | 4 | PAGE | both | EVT | [`Page`] |
//! | 5 | ACK | host→dev | EVT | [`Ack`] |
//!
//! Every message is an EVT. A message with an id outside the rule ([`valid_id`]), an `ev` outside the
//! four values or a missing required key is dropped by its receiver.

use alloc::string::String;
use alloc::vec::Vec;

use crate::cbor::Value;
use crate::msg::{cbor_map, Field, Message, PayloadError};

/// Channel id.
pub const ID: u8 = 5;

/// HELLO capability string implied by this channel.
pub const CAP: &str = "deck";

/// Method ids on the deck channel.
pub mod method {
    /// Retired (was LAYOUT_SET in the wave-2 draft); never used again.
    pub const LAYOUT_SET_RETIRED: u16 = 1;
    /// host→dev EVT carrying [`super::StateSet`].
    pub const STATE_SET: u16 = 2;
    /// dev→host EVT carrying [`super::Input`].
    pub const INPUT: u16 = 3;
    /// EVT in both directions carrying [`super::Page`].
    pub const PAGE: u16 = 4;
    /// host→dev EVT carrying [`super::Ack`].
    pub const ACK: u16 = 5;
}

/// Longest page or button id, in bytes.
pub const ID_MAX: usize = 32;
/// Longest `label` (STATE_SET) and ACK `reason`, in bytes.
pub const TEXT_MAX: usize = 48;
/// Longest STATE_SET `badge`, in bytes.
pub const BADGE_MAX: usize = 8;

/// A page or button id: 1–32 bytes matching `[A-Za-z0-9_-]+`.
pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= ID_MAX
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `s` cut to at most `max` bytes at a character boundary.
pub fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

// ------------------------------------------------------------------------------------------
// STATE_SET

/// One STATE_SET member: absent (`None`), `null` = back to the layout's value (`Some(None)`), or a
/// value (`Some(Some(v))`).
pub type Patch<T> = Option<Option<T>>;

/// STATE_SET: a button's live state (channel.md "STATE_SET").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StateSet {
    /// The button id.
    pub button: String,
    /// Toggle tiles: on / off.
    pub on: Patch<bool>,
    /// Replaces the label (≤ 48 bytes).
    pub label: Patch<String>,
    /// Replaces the icon: the SHA-256 of an icon file.
    pub icon: Patch<[u8; 32]>,
    /// Replaces the hue (0–8).
    pub hue: Patch<u8>,
    /// The badge (≤ 8 bytes).
    pub badge: Patch<String>,
    /// Push tiles: progress, 0–100.
    pub progress: Patch<u8>,
}

fn put<T: Field>(m: &mut Vec<(Value, Value)>, key: &str, v: &Patch<T>) {
    match v {
        None => {}
        Some(None) => m.push((Value::text(key), Value::Null)),
        Some(Some(x)) => {
            if let Some(val) = x.to_field() {
                m.push((Value::text(key), val));
            }
        }
    }
}

fn take<T: Field>(v: &Value, key: &'static str) -> Result<Patch<T>, PayloadError> {
    match v.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(x) => T::from_field(Some(x), key).map(|t| Some(Some(t))),
    }
}

impl Message for StateSet {
    fn to_value(&self) -> Value {
        let mut m = Vec::new();
        m.push((Value::text("button"), Value::Text(self.button.clone())));
        put(&mut m, "on", &self.on);
        put(&mut m, "label", &self.label);
        put(&mut m, "icon", &self.icon);
        put(&mut m, "hue", &self.hue);
        put(&mut m, "badge", &self.badge);
        put(&mut m, "progress", &self.progress);
        Value::Map(m)
    }

    fn from_value(v: &Value) -> Result<Self, PayloadError> {
        if v.as_map().is_none() {
            return Err(PayloadError::NotAMap);
        }
        Ok(StateSet {
            button: String::from_field(v.get("button"), "button")?,
            on: take(v, "on")?,
            label: take(v, "label")?,
            icon: take(v, "icon")?,
            hue: take(v, "hue")?,
            badge: take(v, "badge")?,
            progress: take(v, "progress")?,
        })
    }
}

impl StateSet {
    /// True if no property is set or reset (only the button id).
    pub fn is_empty(&self) -> bool {
        self.on.is_none()
            && self.label.is_none()
            && self.icon.is_none()
            && self.hue.is_none()
            && self.badge.is_none()
            && self.progress.is_none()
    }
}

// ------------------------------------------------------------------------------------------
// INPUT

/// One moment of a press (channel.md "INPUT").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputEvent {
    /// Touch down on the tile.
    Down,
    /// Released inside the tile.
    Up,
    /// Held 500 ms inside the tile.
    Long,
    /// Left the tile, or the pager started to scroll, before release.
    Cancel,
}

impl InputEvent {
    /// Every value.
    pub const ALL: [InputEvent; 4] = [
        InputEvent::Down,
        InputEvent::Up,
        InputEvent::Long,
        InputEvent::Cancel,
    ];

    /// The wire text.
    pub const fn as_str(self) -> &'static str {
        match self {
            InputEvent::Down => "down",
            InputEvent::Up => "up",
            InputEvent::Long => "long",
            InputEvent::Cancel => "cancel",
        }
    }

    /// Parses the wire text.
    pub fn parse(s: &str) -> Option<InputEvent> {
        InputEvent::ALL.into_iter().find(|e| e.as_str() == s)
    }
}

impl Field for InputEvent {
    fn to_field(&self) -> Option<Value> {
        Some(Value::text(self.as_str()))
    }
    fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
        let s = String::from_field(v, key)?;
        InputEvent::parse(&s).ok_or(PayloadError::Invalid {
            key,
            reason: "down, up, long or cancel",
        })
    }
}

cbor_map! {
    /// INPUT: a touch on a push or toggle tile.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Input {
        /// The id of the page shown.
        pub page: String,
        /// The tile's button id.
        pub button: String,
        /// What happened.
        pub ev: InputEvent,
        /// Device uptime in ms when it happened.
        pub t_ms: u64,
        /// The press id (from 1 at boot, +1 per press).
        pub press: u64,
    }
}

impl Input {
    /// The channel's rules (ids); `ev` and the required keys are checked by decoding.
    pub fn valid(&self) -> bool {
        valid_id(&self.page) && valid_id(&self.button)
    }
}

// ------------------------------------------------------------------------------------------
// PAGE and ACK

cbor_map! {
    /// PAGE: the page shown (device → host) or to open (host → device).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Page {
        /// The page id.
        pub page: String,
    }
}

impl Page {
    /// The channel's id rule.
    pub fn valid(&self) -> bool {
        valid_id(&self.page)
    }
}

cbor_map! {
    /// ACK: the outcome of one press's run.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Ack {
        /// The button id.
        pub button: String,
        /// The press id (from its INPUT).
        pub press: u64,
        /// The run succeeded (or, with `running`, has started).
        pub ok: bool,
        /// Why it failed (only with `ok` false; 1–48 bytes).
        pub reason: Option<String>,
        /// The run has not ended after 2 s (only with `ok` true; a final ACK follows).
        pub running: Option<bool>,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn ids_follow_the_rule() {
        assert!(valid_id("main") && valid_id("a-b_C9") && valid_id(&"x".repeat(32)));
        for bad in ["", "a b", "é", "a.b", &"x".repeat(33)] {
            assert!(!valid_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn cut_keeps_whole_characters() {
        assert_eq!(cut("abc", 48), "abc");
        assert_eq!(cut(&"é".repeat(30), 48), "é".repeat(24));
        assert_eq!(cut("aé", 2), "a");
    }

    #[test]
    fn state_set_has_three_states_per_member() {
        let s = StateSet {
            button: "b".into(),
            on: Some(Some(true)),
            label: Some(None),
            ..StateSet::default()
        };
        let v = s.to_value();
        assert_eq!(v.get("on"), Some(&Value::Bool(true)));
        assert_eq!(v.get("label"), Some(&Value::Null));
        assert_eq!(v.get("badge"), None);
        assert_eq!(StateSet::decode(&s.encode()).unwrap(), s);
        assert!(!s.is_empty());
        assert!(StateSet::default().is_empty());
    }

    #[test]
    fn input_rejects_unknown_events_and_missing_keys() {
        let ok = Input {
            page: "main".into(),
            button: "term".into(),
            ev: InputEvent::Long,
            t_ms: 1,
            press: 2,
        };
        assert_eq!(Input::decode(&ok.encode()).unwrap(), ok);
        let mut v = ok.to_value();
        if let Value::Map(m) = &mut v {
            for (k, val) in m.iter_mut() {
                if k.as_text() == Some("ev") {
                    *val = Value::text("tap");
                }
            }
        }
        assert!(Input::decode(&v.to_canonical()).is_err());
        let missing = Value::Map(vec![(Value::text("page"), Value::text("main"))]);
        assert!(Input::decode(&missing.to_canonical()).is_err());
        assert!(!Input {
            button: "a b".into(),
            ..ok
        }
        .valid());
    }
}
