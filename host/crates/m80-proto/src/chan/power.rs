//! Channel 6 — power (`docs/contracts/power/channel.md`): display sleep. Method ids, typed payloads
//! and the policy rules (ranges, defaults) shared by the service and the simulator.
//!
//! | method | name | dir | kind | payload |
//! |---|---|---|---|---|
//! | 1 | USER_STATE | host→dev | EVT | [`UserState`] |
//! | 2 | POLICY_SET | host→dev | REQ | [`Policy`] (a device also accepts a partial [`PolicyPatch`]) → `{}` |
//! | 3 | POLICY_GET | host→dev | REQ | [`PolicyGet`] → [`Policy`] |
//! | 4 | DISPLAY | dev→host | EVT | [`DisplayEvt`] |
//! | 5 | OVERRIDE | host→dev | REQ | [`Override`] → `{}` |
//! | 6 | HISTORY | host→dev | REQ | [`HistoryReq`] → [`HistoryRsp`] |
//! | 7 | REFRESH | host→dev | REQ | [`RefreshReq`] (no payload) → `{}` |
//!
//! A bad policy value is answered with ERR 2 whose `msg` is exactly the offending key
//! (vector `power_policy_set_err`).
//!
//! Added by `docs/contracts/gaps1/` ("Row 6", "Row 9"; vectors `gaps1_power_*`): the policy key
//! `brightness` (0–100, optional: the user's backlight level, as control `brightness`; checked
//! after every other key; a firmware that knows it always reports it in POLICY_GET, which is how a
//! host tells it from an earlier one) and REFRESH (one refresh pass; ERR 3 `display not on` unless
//! the display is ON, ERR 3 `busy` while a pass runs; ERR 1 from a firmware before the contract).

use alloc::string::String;
use alloc::vec::Vec;

use crate::cbor::Value;
use crate::msg::{cbor_map, no_payload, request, Ack, Field, Message, PayloadError};

/// Channel id.
pub const ID: u8 = 6;

/// HELLO capability string implied by this channel.
pub const CAP: &str = "power";

/// Method ids on the power channel.
pub mod method {
    /// host→dev EVT carrying [`super::UserState`].
    pub const USER_STATE: u16 = 1;
    /// host→dev REQ carrying [`super::Policy`] → `{}`.
    pub const POLICY_SET: u16 = 2;
    /// host→dev REQ (no payload) → [`super::Policy`].
    pub const POLICY_GET: u16 = 3;
    /// dev→host EVT carrying [`super::DisplayEvt`].
    pub const DISPLAY: u16 = 4;
    /// host→dev REQ carrying [`super::Override`] → `{}`.
    pub const OVERRIDE: u16 = 5;
    /// host→dev REQ (no payload) → [`super::HistoryRsp`].
    pub const HISTORY: u16 = 6;
    /// host→dev REQ (no payload; a map is ignored) → `{}`: one refresh pass ("clear ghosting").
    pub const REFRESH: u16 = 7;
}

/// The largest `brightness` (the policy key and control `brightness` alike; the smallest is 0).
pub const BRIGHTNESS_MAX: u32 = 100;

/// REFRESH refusals (ERR 3 `msg`).
pub mod refresh {
    /// The display is not ON (DIM, OFF, AMBIENT).
    pub const NOT_ON: &str = "display not on";
    /// A refresh pass runs (requested, or the one before display-off).
    pub const BUSY: &str = "busy";
}

/// USER_STATE is re-sent at least this often (heartbeat), in seconds.
pub const HEARTBEAT_S: u64 = 30;
/// The device falls back to local timers after this long without any host frame, in seconds.
pub const HOST_LOST_S: u64 = 90;
/// HISTORY holds the last this many transitions.
pub const HISTORY_LEN: usize = 32;

/// Defines a closed set of text values usable as a payload field.
macro_rules! text_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $( $(#[$vmeta:meta])* $variant:ident = $text:literal ),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )*
        }

        impl $name {
            /// Every value, in documentation order.
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            /// The wire text.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)*
                }
            }

            /// Parses the wire text.
            pub fn parse(s: &str) -> Option<$name> {
                match s {
                    $($text => Some($name::$variant),)*
                    _ => None,
                }
            }
        }

        impl core::fmt::Display for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Field for $name {
            fn to_field(&self) -> Option<Value> {
                Some(Value::text(self.as_str()))
            }
            fn from_field(v: Option<&Value>, key: &'static str) -> Result<Self, PayloadError> {
                match v {
                    None => Err(PayloadError::Missing(key)),
                    Some(Value::Text(s)) => $name::parse(s).ok_or(PayloadError::Invalid {
                        key,
                        reason: "unknown value",
                    }),
                    Some(_) => Err(PayloadError::Type { key, expected: "text" }),
                }
            }
        }
    };
}

text_enum! {
    /// What the host reports about its user (USER_STATE `state`).
    pub enum UserStateKind {
        /// Keyboard/mouse input within the idle threshold.
        Active = "active",
        /// No input for the idle threshold.
        Idle = "idle",
        /// The computer's displays are asleep.
        DisplayOff = "display_off",
        /// The session is locked.
        Locked = "locked",
        /// The computer is about to sleep.
        Suspending = "suspending",
    }
}

impl UserStateKind {
    /// How "asleep" the state is: active 0 < idle 1 < locked 2 < display_off 3 < suspending 4.
    /// The service reports moves to a lower rank at once and debounces moves to a higher one.
    pub const fn rank(self) -> u8 {
        match self {
            UserStateKind::Active => 0,
            UserStateKind::Idle => 1,
            UserStateKind::Locked => 2,
            UserStateKind::DisplayOff => 3,
            UserStateKind::Suspending => 4,
        }
    }
}

text_enum! {
    /// Device display state (DISPLAY `state`).
    pub enum DisplayState {
        /// Lit at the user's brightness.
        On = "on",
        /// Backlight at `dim_level`.
        Dim = "dim",
        /// Backlight off, panel asleep, rendering paused.
        Off = "off",
        /// Screensaver / always-on clock.
        Ambient = "ambient",
    }
}

text_enum! {
    /// What the device does while the host is locked (policy `on_lock`).
    pub enum OnLock {
        /// Display off.
        Off = "off",
        /// Dim.
        Dim = "dim",
        /// Keep following the normal timers.
        Stay = "stay",
    }
}

text_enum! {
    /// OVERRIDE `mode`.
    pub enum OverrideMode {
        /// Keep the display on (for `for_s`, else until cancelled).
        Awake = "awake",
        /// Display off now, until the next user activity.
        Sleep = "sleep",
        /// Cancel any override.
        None = "none",
    }
}

/// `why` values of DISPLAY events (`docs/contracts/power/channel.md`). Other values may appear in
/// future firmware; consumers treat `why` as open text.
pub mod why {
    /// Device boot.
    pub const BOOT: &str = "boot";
    /// USER_STATE `active`.
    pub const HOST_ACTIVE: &str = "host_active";
    /// USER_STATE `idle` past a threshold.
    pub const HOST_IDLE: &str = "host_idle";
    /// USER_STATE `display_off`.
    pub const HOST_DISPLAY_OFF: &str = "host_display_off";
    /// USER_STATE `locked`.
    pub const HOST_LOCKED: &str = "host_locked";
    /// USER_STATE `suspending`.
    pub const HOST_SUSPENDING: &str = "host_suspending";
    /// A touch.
    pub const TOUCH: &str = "touch";
    /// A local timer (`dim_after_s` / `off_after_s` since the last activity).
    pub const TIMER: &str = "timer";
    /// USB bus suspend.
    pub const USB_SUSPEND: &str = "usb_suspend";
    /// USB bus resume.
    pub const USB_RESUME: &str = "usb_resume";
    /// No host frame for [`super::HOST_LOST_S`].
    pub const HOST_LOST: &str = "host_lost";
    /// OVERRIDE.
    pub const OVERRIDE: &str = "override";
    /// The static-content watchdog forced ambient mode.
    pub const STATIC_WATCHDOG: &str = "static_watchdog";
    /// Every documented value.
    pub const ALL: &[&str] = &[
        BOOT,
        HOST_ACTIVE,
        HOST_IDLE,
        HOST_DISPLAY_OFF,
        HOST_LOCKED,
        HOST_SUSPENDING,
        TOUCH,
        TIMER,
        USB_SUSPEND,
        USB_RESUME,
        HOST_LOST,
        OVERRIDE,
        STATIC_WATCHDOG,
    ];
}

cbor_map! {
    /// USER_STATE event (host→dev), sent on every change and re-sent at least every
    /// [`HEARTBEAT_S`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct UserState {
        /// What the user is doing.
        pub state: UserStateKind,
        /// Seconds since the last keyboard/mouse input.
        pub idle_s: u32,
    }
}

cbor_map! {
    /// The display policy (POLICY_SET payload, POLICY_GET response). Ranges: [`Policy::validate`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Policy {
        /// Seconds without activity before dimming (5–86400).
        pub dim_after_s: u32,
        /// Seconds without activity before turning off (≥ `dim_after_s`, ≤ 86400).
        pub off_after_s: u32,
        /// Dim brightness, percent (1–100).
        pub dim_level: u32,
        /// Behaviour while the host is locked.
        pub on_lock: OnLock,
        /// A touch wakes the display.
        pub wake_on_touch: bool,
        /// How long a touch keeps the display on (5–3600).
        pub touch_awake_s: u32,
        /// Ambient clock instead of off.
        pub always_on_clock: bool,
        /// Pixel shift on.
        pub pixel_shift: bool,
        /// Static-content watchdog limit, seconds (60–86400).
        pub static_limit_s: u32,
        /// The user's backlight level (0–[`BRIGHTNESS_MAX`]); absent: the level is left as it is
        /// (POLICY_SET), or a firmware before the key (POLICY_GET). Not part of the defaults.
        pub brightness: Option<u32>,
    }
}

request!(Policy, ID, method::POLICY_SET, Ack);

/// Inclusive range of an integer policy key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// Policy key.
    pub key: &'static str,
    /// Smallest allowed value.
    pub min: u32,
    /// Largest allowed value.
    pub max: u32,
}

/// The integer keys' ranges (`off_after_s` must also be ≥ `dim_after_s`).
pub const RANGES: &[Range] = &[
    Range {
        key: "dim_after_s",
        min: 5,
        max: 86_400,
    },
    Range {
        key: "off_after_s",
        min: 5,
        max: 86_400,
    },
    Range {
        key: "dim_level",
        min: 1,
        max: 100,
    },
    Range {
        key: "touch_awake_s",
        min: 5,
        max: 3600,
    },
    Range {
        key: "static_limit_s",
        min: 60,
        max: 86_400,
    },
];

/// Every policy key, in documentation (and validation) order; `brightness` (optional) is last.
pub const POLICY_KEYS: &[&str] = &[
    "dim_after_s",
    "off_after_s",
    "dim_level",
    "on_lock",
    "wake_on_touch",
    "touch_awake_s",
    "always_on_clock",
    "pixel_shift",
    "static_limit_s",
    "brightness",
];

/// The range of an integer policy key.
pub fn range(key: &str) -> Option<Range> {
    RANGES.iter().copied().find(|r| r.key == key)
}

impl Default for Policy {
    /// The built-in defaults (`docs/contracts/power/README.md`, fixture `policy_default.json`).
    fn default() -> Self {
        Policy {
            dim_after_s: 120,
            off_after_s: 300,
            dim_level: 15,
            on_lock: OnLock::Off,
            wake_on_touch: true,
            touch_awake_s: 30,
            always_on_clock: false,
            pixel_shift: true,
            static_limit_s: 600,
            brightness: None,
        }
    }
}

impl Policy {
    /// Checks every range; `Err(key)` names the first offending key in [`POLICY_KEYS`] order
    /// (`off_after_s` also when it is below `dim_after_s`; `brightness` after every other key).
    pub fn validate(&self) -> Result<(), &'static str> {
        let ints = [
            ("dim_after_s", self.dim_after_s),
            ("off_after_s", self.off_after_s),
            ("dim_level", self.dim_level),
            ("touch_awake_s", self.touch_awake_s),
            ("static_limit_s", self.static_limit_s),
        ];
        for key in POLICY_KEYS {
            if let Some((_, v)) = ints.iter().find(|(k, _)| k == key) {
                let r = range(key).expect("integer key has a range");
                if *v < r.min || *v > r.max {
                    return Err(r.key);
                }
                if *key == "off_after_s" && self.off_after_s < self.dim_after_s {
                    return Err("off_after_s");
                }
            }
        }
        if self.brightness.is_some_and(|b| b > BRIGHTNESS_MAX) {
            return Err("brightness");
        }
        Ok(())
    }
}

cbor_map! {
    /// A partial policy: the keys present replace the current values ([`PolicyPatch::apply`]).
    /// Encodes like [`Policy`] for the keys it carries; a full patch is byte-identical to the
    /// policy.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct PolicyPatch {
        /// See [`Policy::dim_after_s`].
        pub dim_after_s: Option<u32>,
        /// See [`Policy::off_after_s`].
        pub off_after_s: Option<u32>,
        /// See [`Policy::dim_level`].
        pub dim_level: Option<u32>,
        /// See [`Policy::on_lock`].
        pub on_lock: Option<OnLock>,
        /// See [`Policy::wake_on_touch`].
        pub wake_on_touch: Option<bool>,
        /// See [`Policy::touch_awake_s`].
        pub touch_awake_s: Option<u32>,
        /// See [`Policy::always_on_clock`].
        pub always_on_clock: Option<bool>,
        /// See [`Policy::pixel_shift`].
        pub pixel_shift: Option<bool>,
        /// See [`Policy::static_limit_s`].
        pub static_limit_s: Option<u32>,
        /// See [`Policy::brightness`] (absent: the level is left as it is).
        pub brightness: Option<u32>,
    }
}

impl PolicyPatch {
    /// The patch that sets every key of `p` (`brightness` only when `p` has one).
    pub fn full(p: &Policy) -> PolicyPatch {
        PolicyPatch {
            dim_after_s: Some(p.dim_after_s),
            off_after_s: Some(p.off_after_s),
            dim_level: Some(p.dim_level),
            on_lock: Some(p.on_lock),
            wake_on_touch: Some(p.wake_on_touch),
            touch_awake_s: Some(p.touch_awake_s),
            always_on_clock: Some(p.always_on_clock),
            pixel_shift: Some(p.pixel_shift),
            static_limit_s: Some(p.static_limit_s),
            brightness: p.brightness,
        }
    }

    /// True if no key is set.
    pub fn is_empty(&self) -> bool {
        *self == PolicyPatch::default()
    }

    /// `base` with this patch applied, validated: all-or-nothing, `Err(key)` names the first
    /// offending key ([`Policy::validate`]).
    pub fn apply(&self, base: &Policy) -> Result<Policy, &'static str> {
        let p = Policy {
            dim_after_s: self.dim_after_s.unwrap_or(base.dim_after_s),
            off_after_s: self.off_after_s.unwrap_or(base.off_after_s),
            dim_level: self.dim_level.unwrap_or(base.dim_level),
            on_lock: self.on_lock.unwrap_or(base.on_lock),
            wake_on_touch: self.wake_on_touch.unwrap_or(base.wake_on_touch),
            touch_awake_s: self.touch_awake_s.unwrap_or(base.touch_awake_s),
            always_on_clock: self.always_on_clock.unwrap_or(base.always_on_clock),
            pixel_shift: self.pixel_shift.unwrap_or(base.pixel_shift),
            static_limit_s: self.static_limit_s.unwrap_or(base.static_limit_s),
            brightness: self.brightness.or(base.brightness),
        };
        p.validate()?;
        Ok(p)
    }
}

/// The map key a payload error is about, if any (the `msg` of a power ERR 2).
pub fn error_key(e: &PayloadError) -> Option<&'static str> {
    match e {
        PayloadError::Missing(k) => Some(k),
        PayloadError::Type { key, .. } | PayloadError::Invalid { key, .. } => Some(key),
        PayloadError::Cbor(_) | PayloadError::NotAMap => None,
    }
}

/// Decodes a POLICY_SET payload as a patch (unknown keys ignored); `Err(key)` names the offending
/// key, `Err("")` when the payload is not a map.
pub fn decode_policy_patch(payload: &[u8]) -> Result<PolicyPatch, &'static str> {
    PolicyPatch::decode(payload).map_err(|e| error_key(&e).unwrap_or(""))
}

no_payload! {
    /// POLICY_GET request (no payload).
    PolicyGet
}

request!(PolicyGet, ID, method::POLICY_GET, Policy);

cbor_map! {
    /// DISPLAY event (dev→host) and one HISTORY entry: a display transition.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct DisplayEvt {
        /// New display state.
        pub state: DisplayState,
        /// Reason ([`why`]; open text).
        pub why: String,
        /// Device uptime at the transition, ms.
        pub t_ms: u64,
    }
}

cbor_map! {
    /// OVERRIDE request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Override {
        /// What to do.
        pub mode: OverrideMode,
        /// Duration in seconds (`awake`: absent = until cancelled; ignored for `sleep`).
        pub for_s: Option<u32>,
    }
}

request!(Override, ID, method::OVERRIDE, Ack);

no_payload! {
    /// HISTORY request (no payload).
    HistoryReq
}

cbor_map! {
    /// HISTORY response: the last [`HISTORY_LEN`] transitions, newest first.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct HistoryRsp {
        /// Transitions, newest first.
        pub events: Vec<DisplayEvt>,
    }
}

request!(HistoryReq, ID, method::HISTORY, HistoryRsp);

no_payload! {
    /// REFRESH request (no payload; a device ignores a map): start one refresh pass.
    RefreshReq
}

request!(RefreshReq, ID, method::REFRESH, Ack);

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn defaults_are_valid_and_full_patch_matches_policy() {
        let p = Policy::default();
        assert_eq!(p.validate(), Ok(()));
        assert_eq!(PolicyPatch::full(&p).encode(), p.encode());
        assert_eq!(PolicyPatch::default().encode(), vec![0xa0]);
        assert!(PolicyPatch::default().is_empty());
        assert_eq!(PolicyPatch::default().apply(&p), Ok(p));
    }

    #[test]
    fn validation_names_the_first_offending_key() {
        let base = Policy::default();
        let bad = |patch: PolicyPatch| patch.apply(&base).unwrap_err();
        assert_eq!(
            bad(PolicyPatch {
                dim_after_s: Some(4),
                dim_level: Some(0),
                ..Default::default()
            }),
            "dim_after_s"
        );
        assert_eq!(
            bad(PolicyPatch {
                dim_level: Some(101),
                touch_awake_s: Some(1),
                ..Default::default()
            }),
            "dim_level"
        );
        // off_after_s below dim_after_s (either side moved)
        assert_eq!(
            bad(PolicyPatch {
                off_after_s: Some(60),
                ..Default::default()
            }),
            "off_after_s"
        );
        assert_eq!(
            bad(PolicyPatch {
                dim_after_s: Some(400),
                ..Default::default()
            }),
            "off_after_s"
        );
        assert_eq!(
            bad(PolicyPatch {
                static_limit_s: Some(59),
                ..Default::default()
            }),
            "static_limit_s"
        );
        assert_eq!(
            bad(PolicyPatch {
                touch_awake_s: Some(3601),
                ..Default::default()
            }),
            "touch_awake_s"
        );
        // boundaries are inclusive
        let edge = PolicyPatch {
            dim_after_s: Some(5),
            off_after_s: Some(5),
            dim_level: Some(100),
            touch_awake_s: Some(3600),
            static_limit_s: Some(86_400),
            ..Default::default()
        };
        assert!(edge.apply(&base).is_ok());
    }

    #[test]
    fn brightness_is_optional_and_checked_after_every_other_key() {
        let base = Policy::default();
        // absent: not encoded, and a patch without it leaves the base's level
        assert_eq!(base.brightness, None);
        assert!(!base.to_value().as_map().unwrap().iter().any(|(k, _)| k.as_text() == Some("brightness")));
        let with = Policy {
            brightness: Some(55),
            ..Policy::default()
        };
        assert_eq!(PolicyPatch::default().apply(&with).unwrap().brightness, Some(55));
        assert_eq!(PolicyPatch::full(&with).encode(), with.encode());
        assert_eq!(Policy::decode(&with.encode()).unwrap(), with);
        // the range is 0–100, inclusive
        for (b, ok) in [(0, true), (100, true), (101, false), (u32::MAX, false)] {
            let r = PolicyPatch {
                brightness: Some(b),
                ..Default::default()
            }
            .apply(&base);
            assert_eq!(r.is_ok(), ok, "{b}");
        }
        // last in the "first offending key" order
        assert_eq!(
            PolicyPatch {
                brightness: Some(101),
                static_limit_s: Some(59),
                ..Default::default()
            }
            .apply(&base),
            Err("static_limit_s")
        );
        assert_eq!(POLICY_KEYS.last(), Some(&"brightness"));
        // on the wire: a negative or textual level is the key's error
        let v = Value::Map(vec![(Value::text("brightness"), Value::from(-1i64))]);
        assert_eq!(decode_policy_patch(&v.to_canonical()), Err("brightness"));
        let v = Value::Map(vec![(Value::text("brightness"), Value::from(101u64))]);
        let patch = decode_policy_patch(&v.to_canonical()).unwrap();
        assert_eq!(patch.apply(&base), Err("brightness"));
    }

    #[test]
    fn refresh_has_no_payload() {
        use crate::msg::Request;
        assert!(RefreshReq.encode().is_empty());
        assert_eq!(RefreshReq::decode(&[0xa0]), Ok(RefreshReq), "a map is ignored");
        assert_eq!((<RefreshReq as Request>::CHAN, RefreshReq::METHOD), (ID, method::REFRESH));
    }

    #[test]
    fn decode_errors_carry_the_key() {
        let v = Value::Map(vec![
            (Value::text("on_lock"), Value::text("sometimes")),
            (Value::text("future"), Value::from(1u64)),
        ]);
        assert_eq!(decode_policy_patch(&v.to_canonical()), Err("on_lock"));
        let v = Value::Map(vec![(Value::text("dim_level"), Value::from(-1i64))]);
        assert_eq!(decode_policy_patch(&v.to_canonical()), Err("dim_level"));
        let v = Value::Map(vec![(Value::text("pixel_shift"), Value::from(1u64))]);
        assert_eq!(decode_policy_patch(&v.to_canonical()), Err("pixel_shift"));
        assert_eq!(
            decode_policy_patch(&Value::from(1u64).to_canonical()),
            Err("")
        );
        // unknown keys are ignored
        let v = Value::Map(vec![(Value::text("future"), Value::from(1u64))]);
        assert_eq!(
            decode_policy_patch(&v.to_canonical()),
            Ok(PolicyPatch::default())
        );
    }

    #[test]
    fn enums_round_trip_and_rank() {
        for s in UserStateKind::ALL {
            assert_eq!(UserStateKind::parse(s.as_str()), Some(*s));
        }
        for s in DisplayState::ALL {
            assert_eq!(DisplayState::parse(s.as_str()), Some(*s));
        }
        for s in OnLock::ALL {
            assert_eq!(OnLock::parse(s.as_str()), Some(*s));
        }
        for s in OverrideMode::ALL {
            assert_eq!(OverrideMode::parse(s.as_str()), Some(*s));
        }
        assert!(UserStateKind::Active.rank() < UserStateKind::Idle.rank());
        assert!(UserStateKind::Idle.rank() < UserStateKind::Locked.rank());
        assert!(UserStateKind::Locked.rank() < UserStateKind::DisplayOff.rank());
        assert!(UserStateKind::DisplayOff.rank() < UserStateKind::Suspending.rank());
        assert_eq!(why::ALL.len(), 13);
    }
}
