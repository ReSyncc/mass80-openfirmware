//! Channel 6 — power: the simulated device side (`docs/contracts/power/`, behaviour
//! `docs/DESIGN-sleep.md`, overrides and host loss: README "Overrides and lost contact"). State
//! lives in `SimState::ext::<PowerState>()`.
//!
//! The display follows the contract's state table, driven by the simulated (Tokio) clock, host
//! USER_STATE events, touches ([`touch`]), USB bus events ([`usb_suspend`] / [`usb_resume`]) and
//! overrides set over the link (OVERRIDE) or on the keyboard ([`keyboard_override`]).
//! What decides the display, highest priority first:
//!
//! 1. a touch in the last `touch_awake_s` (when `wake_on_touch`) → ON (`touch`) — touch always wakes;
//! 2. USB suspend → OFF (`usb_suspend`); after USB resume the display stays dark until the next
//!    USER_STATE (or touch);
//! 3. USER_STATE `suspending` → OFF (`host_suspending`) — before a `sleep` override, so with both in
//!    force the why is `host_suspending`, as on m80fw (README "What the firmware decided", priority);
//! 4. override `sleep` → OFF (`override`), until a touch, an override `none` / `awake`, or the
//!    override's end by lost contact or a HELLO (below); a USER_STATE `active` does not end it (m80d
//!    sends `none` at the next input, as on m80fw);
//! 5. override `awake` → ON (`override`), until `for_s` elapses (absent or 0: until `none`), or its
//!    end by lost contact or a HELLO;
//! 6. USER_STATE `display_off` → OFF (`host_display_off`); `locked` → per `on_lock` (`off` → OFF,
//!    `dim` → DIM, `stay` → timers; why `host_locked`);
//! 7. timers from the last activity — the newest of a touch, the end of an `awake` override and the
//!    host's last input (`now - idle_s` of the latest USER_STATE; the boot until the host has reported
//!    one): DIM after `dim_after_s`, OFF after `off_after_s`. Why: `host_active` / `host_idle` when a
//!    USER_STATE caused it; `host_lost` once the host's user state lapsed or a lost contact ended an
//!    override (until the next USER_STATE or HELLO); else `timer`.
//!
//! With `always_on_clock`, OFF from rules 6–7 is `ambient` instead. **Monotonic** (as m80fw): without
//! new activity since the last transition the display never gets brighter (OFF < AMBIENT < DIM <
//! ON); activity is a touch, a fresh USER_STATE `active` (continuous while it is the live host's
//! latest word), an `awake` override (continuous while in force) and the boot.
//!
//! **Host state and contact** (README "Overrides and lost contact", D1–D6):
//! * *Contact* is any host frame, on any channel (requests, STATS, USER_STATE, and the host's RSP /
//!   ERR answers to the device's own requests, `SimState::answers`). An override set by
//!   OVERRIDE has the origin `link` and ends after 90 s without contact (`host_lost`); one set on
//!   the keyboard ([`keyboard_override`]) has the origin `keyboard` and does not.
//! * A HELLO ends every override (an `awake` counts as activity until then) and drops the previous
//!   host's user state.
//! * The host's user state counts while a USER_STATE arrived within 90 s (other traffic does not
//!   refresh it); then only the local timers apply.
//!
//! Boot = ON (`boot`), following local timers until a host says HELLO. The policy persists across
//! reboots (NVS); history, overrides and host state do not. Every transition is a DISPLAY EVT and a
//! HISTORY entry (last 32, newest first). The first touch while not ON wakes and is not delivered to
//! the UI ([`Touch::delivered`]). OVERRIDE `for_s` above 30 days → ERR 2 `for_s` (m80fw). Not
//! simulated: the static-content watchdog (no frame content), pixel shift. Contact is counted from
//! what the simulator records (requests, STATS, USER_STATE, answers to the device's own requests),
//! as m80fw counts every valid frame from the host.
//!
//! **Brightness and REFRESH** (`docs/contracts/gaps1/` "Row 6", "Row 9"):
//! * POLICY_SET `brightness` sets the device's `brightness` setting (the control channel's: INFO,
//!   GET; its only store, as on m80fw: the policy keeps none), checked after every other key (a bad
//!   one is ERR 2 `brightness` and nothing of the request is applied); without the key the level is
//!   left as it is. POLICY_GET reports the setting as `brightness`.
//! * REFRESH starts one refresh pass of 1.5 s (12 × 125 ms, counted by [`refresh_count`]) while the
//!   display is ON and answers at once; ERR 3 `display not on` otherwise, ERR 3 `busy` while a pass
//!   runs. The pass itself draws nothing here.
//! * [`set_legacy`] makes the simulator a firmware before that contract: no `brightness` in
//!   POLICY_GET, the key ignored in POLICY_SET, ERR 1 for REFRESH. [`refuse_policy_set`] makes it
//!   answer POLICY_SET with an ERR of the test's choosing.

use std::collections::VecDeque;
use std::time::Duration;

use m80_link::IncomingRequest;
use m80_proto::chan::power::{
    self, decode_policy_patch, method, why, DisplayEvt, DisplayState, HistoryRsp, OnLock,
    Override, OverrideMode, Policy, PolicyPatch, UserState, UserStateKind,
};
use m80_proto::msg::{Ack, ErrorCode, Message};
use m80_proto::Frame;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::{dec, Ctx, SimChannel};
use crate::sd::{DevErr, Reply};
use crate::{lock, Sim, SimState};

/// A `link` override ends after this long without any host frame (`POWER_CONTACT_MS`, D2).
pub const CONTACT: Duration = Duration::from_secs(power::HOST_LOST_S);
/// The host's user state counts for this long after its USER_STATE (`POWER_HEARTBEAT_MS`, D6).
pub const USER_STATE_LIFE: Duration = Duration::from_secs(power::HOST_LOST_S);
/// OVERRIDE `for_s` above this is refused (ERR 2 `for_s`), as on m80fw.
pub const MAX_OVERRIDE_S: u32 = 30 * 86_400;
/// One refresh pass: 12 phases of 125 ms (the protect component's).
pub const REFRESH_PASS: Duration = Duration::from_millis(12 * 125);
/// The control setting that holds the user's backlight level.
const BRIGHTNESS: &str = "brightness";

/// A received USER_STATE.
#[derive(Debug, Clone, PartialEq)]
pub struct UserStateRecord {
    /// Arrival (Tokio clock).
    pub at: Instant,
    /// Decoded payload.
    pub msg: UserState,
}

/// A display transition (also sent as DISPLAY when a host is attached).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayRecord {
    /// When (Tokio clock).
    pub at: Instant,
    /// The event.
    pub evt: DisplayEvt,
}

/// A received request (POLICY_SET patch or OVERRIDE).
#[derive(Debug, Clone, PartialEq)]
pub struct Received<T> {
    /// Arrival (Tokio clock).
    pub at: Instant,
    /// Decoded payload.
    pub msg: T,
}

/// An override in effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveOverride {
    /// Display on; `until` None = until cancelled.
    Awake {
        /// End (Tokio clock).
        until: Option<Instant>,
    },
    /// Display off since `at`, until the next touch (or `none`, `awake`, its end by D2 / D3).
    Sleep {
        /// When it was set.
        at: Instant,
    },
}

/// Who set the override in effect (README D1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverrideOrigin {
    /// OVERRIDE on channel 6: ends after [`CONTACT`] without a host frame (D2).
    Link,
    /// The keyboard's Settings page ([`keyboard_override`]): does not end by lost contact (D5).
    Keyboard,
}

impl OverrideOrigin {
    /// `dbg.power` `ovr_origin` text (P11).
    pub const fn as_str(self) -> &'static str {
        match self {
            OverrideOrigin::Link => "link",
            OverrideOrigin::Keyboard => "keyboard",
        }
    }
}

/// The result of a [`touch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Touch {
    /// The display was not ON and the touch woke it.
    pub woke: bool,
    /// The touch reached the UI (false for a waking touch: no accidental presses).
    pub delivered: bool,
}

/// Why the state is being re-evaluated (decides `why` for timer-derived transitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Timer,
    Host(UserStateKind),
    Touch,
    Override,
    HostLost,
    Usb,
}

/// Brightness rank: OFF 0 < AMBIENT 1 < DIM 2 < ON 3.
fn rank(s: DisplayState) -> u8 {
    match s {
        DisplayState::Off => 0,
        DisplayState::Ambient => 1,
        DisplayState::Dim => 2,
        DisplayState::On => 3,
    }
}

/// Simulated power state.
#[derive(Debug)]
pub struct PowerState {
    // ---- persistent (NVS)
    /// The applied policy.
    pub policy: Policy,
    // ---- volatile (reset at boot)
    /// Current display state.
    pub display: DisplayState,
    /// Reason of the last transition.
    pub why: String,
    /// Time of the last transition.
    pub since: Instant,
    /// Last [`power::HISTORY_LEN`] transitions, newest first.
    pub history: VecDeque<DisplayEvt>,
    /// The host's user state while it counts (D6): the last USER_STATE `state`; None at boot, once
    /// no USER_STATE arrived for [`USER_STATE_LIFE`], and after a HELLO.
    pub host_state: Option<UserStateKind>,
    /// Arrival of the USER_STATE behind [`PowerState::host_state`].
    pub last_user_state: Option<Instant>,
    /// The host's last input, `now - idle_s` of the latest USER_STATE.
    pub host_input_at: Option<Instant>,
    /// Last touch.
    pub last_touch: Option<Instant>,
    /// A touch keeps the display on until then.
    pub touch_until: Option<Instant>,
    /// Override in effect.
    pub override_mode: Option<ActiveOverride>,
    /// Who set [`PowerState::override_mode`] (None without an override).
    pub override_origin: Option<OverrideOrigin>,
    /// USB bus suspended.
    pub usb_suspended: bool,
    /// After a USB resume: hold the display state until the host sends USER_STATE.
    pub await_host: bool,
    /// No contact (a host frame of any channel) for [`CONTACT`]; also true from boot until the
    /// first host frame.
    pub host_lost: bool,
    /// Last contact: the last frame from the host, any channel (None from boot until the first).
    pub last_host_frame: Option<Instant>,
    boot_at: Instant,
    frames_seen: u64,
    /// The end of the last `awake` override (activity until then, D4).
    awake_end: Option<Instant>,
    /// Bumped on every activity; brightening needs a new one since the last transition.
    activity_gen: u64,
    state_gen: u64,
    /// Timer-derived transitions say `host_lost` (the user state lapsed, or a lost contact ended an
    /// override) until the next USER_STATE or HELLO.
    lost_why: bool,
    // ---- observability (kept across boots)
    /// Every USER_STATE received.
    pub user_states: Vec<UserStateRecord>,
    /// Every decodable POLICY_SET received (as a patch; also ones rejected for a range).
    pub policy_sets: Vec<Received<PolicyPatch>>,
    /// Every decodable OVERRIDE received over the link (also ones refused for `for_s`).
    pub overrides: Vec<Received<Override>>,
    /// Every override set on the keyboard ([`keyboard_override`]).
    pub keyboard_overrides: Vec<Received<Override>>,
    /// Every display transition.
    pub transitions: Vec<DisplayRecord>,
    /// Every touch and whether it reached the UI.
    pub touches: Vec<(Instant, Touch)>,
    /// Every channel-6 request received (its method), in arrival order.
    pub methods: Vec<Received<u16>>,
    /// Refresh passes started by REFRESH.
    pub refresh_passes: u64,
    /// The refresh pass running ends then (volatile).
    pub refresh_until: Option<Instant>,
    // ---- test switches (kept across boots)
    /// A firmware before `docs/contracts/gaps1/` "Row 6" / "Row 9" ([`set_legacy`]).
    pub legacy: bool,
    /// POLICY_SET is answered with this ERR ([`refuse_policy_set`]).
    pub policy_refusal: Option<(ErrorCode, String)>,
    outbox: Option<mpsc::UnboundedSender<DisplayEvt>>,
}

impl Default for PowerState {
    fn default() -> Self {
        let now = Instant::now();
        let mut s = PowerState {
            policy: Policy::default(),
            display: DisplayState::On,
            why: why::BOOT.into(),
            since: now,
            history: VecDeque::new(),
            host_state: None,
            last_user_state: None,
            host_input_at: None,
            last_touch: None,
            touch_until: None,
            override_mode: None,
            override_origin: None,
            usb_suspended: false,
            await_host: false,
            host_lost: true,
            last_host_frame: None,
            boot_at: now,
            frames_seen: 0,
            awake_end: None,
            activity_gen: 0,
            state_gen: 0,
            lost_why: false,
            user_states: vec![],
            policy_sets: vec![],
            overrides: vec![],
            keyboard_overrides: vec![],
            transitions: vec![],
            touches: vec![],
            methods: vec![],
            refresh_passes: 0,
            refresh_until: None,
            legacy: false,
            policy_refusal: None,
            outbox: None,
        };
        s.boot(now);
        s
    }
}

impl PowerState {
    /// The display state and why.
    pub fn display(&self) -> (DisplayState, &str) {
        (self.display, &self.why)
    }

    /// The `why` of every transition so far, oldest first.
    pub fn whys(&self) -> Vec<(DisplayState, String)> {
        self.transitions
            .iter()
            .map(|r| (r.evt.state, r.evt.why.clone()))
            .collect()
    }

    /// `dbg.power` `ovr_origin` (P11): `"link"`, `"keyboard"`, or None without an override.
    pub fn ovr_origin(&self) -> Option<&'static str> {
        self.override_origin.map(OverrideOrigin::as_str)
    }

    /// `dbg.power` `contact_ms` (P11): ms since the last host frame, None before any since boot.
    pub fn contact_ms(&self, now: Instant) -> Option<u64> {
        self.last_host_frame
            .map(|t| now.saturating_duration_since(t).as_millis() as u64)
    }

    fn boot(&mut self, now: Instant) {
        self.display = DisplayState::On;
        self.why = why::BOOT.into();
        self.since = now;
        self.boot_at = now;
        self.history.clear();
        self.history.push_front(DisplayEvt {
            state: DisplayState::On,
            why: why::BOOT.into(),
            t_ms: 0,
        });
        self.host_state = None;
        self.last_user_state = None;
        self.host_input_at = None;
        self.last_touch = None;
        self.touch_until = None;
        self.override_mode = None;
        self.override_origin = None;
        self.usb_suspended = false;
        self.await_host = false;
        self.host_lost = true;
        self.last_host_frame = None;
        self.awake_end = None;
        self.refresh_until = None;
        // The boot is activity; the boot transition consumes it.
        self.activity_gen += 1;
        self.state_gen = self.activity_gen;
        self.lost_why = false;
    }

    fn t_ms(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.boot_at).as_millis() as u64
    }

    fn secs(n: u32) -> Duration {
        Duration::from_secs(u64::from(n))
    }

    /// The newest activity: a touch, the end of an `awake` override or the host's last input; until
    /// the host has reported one, the boot.
    fn last_activity(&self) -> Instant {
        let host = self.host_input_at.unwrap_or(self.boot_at);
        [self.last_touch, self.awake_end]
            .into_iter()
            .flatten()
            .fold(host, Instant::max)
    }

    /// The live host's latest word is `active` (activity for as long as it lasts).
    fn host_active_now(&self) -> bool {
        self.host_state == Some(UserStateKind::Active) && !self.await_host
    }

    /// Activity that lasts as long as its condition holds: the host's live `active`, an `awake`
    /// override in force.
    fn continuous_activity(&self) -> bool {
        self.host_active_now() || matches!(self.override_mode, Some(ActiveOverride::Awake { .. }))
    }

    fn offish(&self) -> DisplayState {
        if self.policy.always_on_clock {
            DisplayState::Ambient
        } else {
            DisplayState::Off
        }
    }

    /// Ends the override in effect at `at`; an `awake` counts as activity until then (D4).
    fn end_override(&mut self, at: Instant) {
        if matches!(self.override_mode, Some(ActiveOverride::Awake { .. })) {
            self.awake_end = Some(self.awake_end.map_or(at, |t| t.max(at)));
        }
        self.override_mode = None;
        self.override_origin = None;
    }

    /// Sets (or with `none` ends) the override; `for_s` 0 or absent = until cancelled.
    fn set_override(
        &mut self,
        now: Instant,
        mode: OverrideMode,
        for_s: Option<u32>,
        origin: OverrideOrigin,
    ) {
        self.end_override(now);
        match mode {
            OverrideMode::Awake => {
                self.override_mode = Some(ActiveOverride::Awake {
                    until: for_s
                        .filter(|s| *s > 0)
                        .map(|s| now + Duration::from_secs(u64::from(s))),
                });
                self.override_origin = Some(origin);
                self.activity_gen += 1;
            }
            OverrideMode::Sleep => {
                self.override_mode = Some(ActiveOverride::Sleep { at: now });
                self.override_origin = Some(origin);
                // "sleep now" also ends a touch window.
                self.touch_until = None;
            }
            OverrideMode::None => {}
        }
        self.evaluate(now, Cause::Override);
    }

    /// Expires timed things (touch window, awake override).
    fn expire(&mut self, now: Instant) -> Option<Cause> {
        let mut cause = None;
        if self.touch_until.is_some_and(|t| t <= now) {
            self.touch_until = None;
            cause = Some(Cause::Timer);
        }
        if let Some(ActiveOverride::Awake { until: Some(t) }) = self.override_mode {
            if t <= now {
                self.end_override(t);
                cause = Some(Cause::Override);
            }
        }
        cause
    }

    /// The display state the rules ask for now, with its intrinsic `why` (None: timer-derived).
    fn target(&self, now: Instant) -> (DisplayState, Option<&'static str>) {
        if self.touch_until.is_some_and(|t| t > now) {
            return (DisplayState::On, Some(why::TOUCH));
        }
        if self.usb_suspended {
            return (DisplayState::Off, Some(why::USB_SUSPEND));
        }
        if self.await_host {
            // Hold the dark state until the host speaks (a touch window that ended meanwhile
            // does not leave the display on).
            let held = if self.display == DisplayState::On {
                self.offish()
            } else {
                self.display
            };
            return (held, None);
        }
        if self.host_state == Some(UserStateKind::Suspending) {
            return (DisplayState::Off, Some(why::HOST_SUSPENDING));
        }
        if matches!(self.override_mode, Some(ActiveOverride::Sleep { .. })) {
            return (DisplayState::Off, Some(why::OVERRIDE));
        }
        if matches!(self.override_mode, Some(ActiveOverride::Awake { .. })) {
            return (DisplayState::On, Some(why::OVERRIDE));
        }
        match self.host_state {
            Some(UserStateKind::DisplayOff) => return (self.offish(), Some(why::HOST_DISPLAY_OFF)),
            Some(UserStateKind::Locked) => match self.policy.on_lock {
                OnLock::Off => return (self.offish(), Some(why::HOST_LOCKED)),
                OnLock::Dim => return (DisplayState::Dim, Some(why::HOST_LOCKED)),
                OnLock::Stay => {}
            },
            _ => {}
        }
        let since = now.saturating_duration_since(self.last_activity());
        if since >= Self::secs(self.policy.off_after_s) {
            (self.offish(), None)
        } else if since >= Self::secs(self.policy.dim_after_s) {
            (DisplayState::Dim, None)
        } else {
            (DisplayState::On, None)
        }
    }

    /// Applies the rules; a transition is recorded and queued as a DISPLAY EVT.
    fn evaluate(&mut self, now: Instant, cause: Cause) {
        let cause = self.expire(now).filter(|_| cause == Cause::Timer).unwrap_or(cause);
        let (state, intrinsic) = self.target(now);
        if state == self.display {
            return;
        }
        // Monotonic: only activity makes the display brighter.
        if rank(state) > rank(self.display)
            && !self.continuous_activity()
            && self.activity_gen == self.state_gen
        {
            return;
        }
        let timer = if self.lost_why {
            why::HOST_LOST
        } else {
            why::TIMER
        };
        let why = intrinsic.unwrap_or(match cause {
            Cause::Host(UserStateKind::Active) if state == DisplayState::On => why::HOST_ACTIVE,
            Cause::Host(UserStateKind::Idle) if state != DisplayState::On => why::HOST_IDLE,
            Cause::Override => why::OVERRIDE,
            Cause::HostLost => why::HOST_LOST,
            Cause::Touch => why::TOUCH,
            Cause::Usb => why::USB_RESUME,
            Cause::Host(_) | Cause::Timer => timer,
        });
        let evt = DisplayEvt {
            state,
            why: why.into(),
            t_ms: self.t_ms(now),
        };
        self.display = state;
        self.why = why.into();
        self.since = now;
        self.state_gen = self.activity_gen;
        self.history.push_front(evt.clone());
        self.history.truncate(power::HISTORY_LEN);
        self.transitions.push(DisplayRecord {
            at: now,
            evt: evt.clone(),
        });
        if let Some(tx) = &self.outbox {
            let _ = tx.send(evt);
        }
    }

    /// When the rules may next change their answer without any input.
    fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let a = self.last_activity();
        let mut v = vec![
            self.touch_until,
            Some(a + Self::secs(self.policy.dim_after_s)),
            Some(a + Self::secs(self.policy.off_after_s)),
        ];
        if let Some(ActiveOverride::Awake { until }) = self.override_mode {
            v.push(until);
        }
        if self.host_state.is_some() {
            v.push(self.last_user_state.map(|t| t + USER_STATE_LIFE));
        }
        if !self.host_lost {
            v.push(self.last_host_frame.map(|t| t + CONTACT));
        }
        v.into_iter().flatten().filter(|t| *t > now).min()
    }

    /// Frames received from the host so far (requests on any channel, STATS, USER_STATE and the
    /// answers to the device's own requests).
    fn host_frames(s: &SimState) -> u64 {
        s.requests.values().sum::<u64>()
            + s.stats_total
            + s.answers
            + s.ext_ref::<PowerState>()
                .map_or(0, |p| p.user_states.len() as u64)
    }

    /// A frame from the host arrived (contact, D2).
    fn contact(&mut self, now: Instant) {
        self.last_host_frame = Some(now);
        self.host_lost = false;
    }

    /// One timer step: contact tracking, the user state's and the contact's lapse, expiry, timers.
    fn tick(&mut self, now: Instant, frames: u64) {
        if frames != self.frames_seen {
            self.frames_seen = frames;
            self.contact(now);
        }
        let mut lost = false;
        // D6: the host's user state counts while a USER_STATE arrived within 90 s.
        if self.host_state.is_some()
            && self
                .last_user_state
                .is_none_or(|t| now.saturating_duration_since(t) >= USER_STATE_LIFE)
        {
            self.host_state = None;
            self.await_host = false;
            self.lost_why = true;
            lost = true;
        }
        // D2: a `link` override ends after 90 s without contact.
        if let Some(t) = self.last_host_frame.filter(|_| !self.host_lost) {
            if now.saturating_duration_since(t) >= CONTACT {
                self.host_lost = true;
                self.await_host = false;
                if self.override_origin == Some(OverrideOrigin::Link) {
                    self.end_override(t + CONTACT);
                    self.lost_why = true;
                    lost = true;
                }
            }
        }
        if lost {
            self.evaluate(now, Cause::HostLost);
        }
        self.evaluate(now, Cause::Timer);
    }

    /// A HELLO was accepted (D3, D6): every override ends and the previous host's user state no
    /// longer counts; local timers until the new host sends USER_STATE.
    fn on_hello(&mut self, now: Instant) {
        self.contact(now);
        self.end_override(now);
        self.host_state = None;
        self.last_user_state = None;
        self.lost_why = false;
        self.evaluate(now, Cause::Timer);
    }

    fn on_user_state(&mut self, now: Instant, u: &UserState) {
        self.user_states.push(UserStateRecord {
            at: now,
            msg: u.clone(),
        });
        self.contact(now);
        // A new spell of host activity (heartbeats of the same spell are not new).
        if u.state == UserStateKind::Active && !self.host_active_now() {
            self.activity_gen += 1;
        }
        // The host's input may predate this boot (KVM switch, device restart): it still counts.
        let input_at = now
            .checked_sub(Duration::from_secs(u64::from(u.idle_s)))
            .unwrap_or(self.boot_at);
        self.host_state = Some(u.state);
        self.last_user_state = Some(now);
        self.host_input_at = Some(input_at);
        self.await_host = false;
        self.lost_why = false;
        self.evaluate(now, Cause::Host(u.state));
    }

    fn on_touch(&mut self, now: Instant) -> Touch {
        let was_on = self.display == DisplayState::On;
        let t = if self.policy.wake_on_touch {
            self.last_touch = Some(now);
            self.activity_gen += 1;
            self.touch_until = Some(now + Self::secs(self.policy.touch_awake_s));
            if matches!(self.override_mode, Some(ActiveOverride::Sleep { .. })) {
                self.end_override(now);
            }
            // A touch is activity: local timers apply again after a USB resume.
            self.await_host = false;
            self.evaluate(now, Cause::Touch);
            Touch {
                woke: !was_on,
                delivered: was_on,
            }
        } else {
            if was_on {
                self.last_touch = Some(now);
                self.activity_gen += 1;
            }
            Touch {
                woke: false,
                delivered: was_on,
            }
        };
        self.touches.push((now, t));
        t
    }

    fn on_override(&mut self, now: Instant, o: &Override) {
        self.set_override(now, o.mode, o.for_s, OverrideOrigin::Link);
    }
}

/// Runs `f` on the power state at the simulated clock's `now` and wakes the timer task and
/// `wait_until` callers.
fn with_power<R>(sim: &Sim, f: impl FnOnce(&mut PowerState, Instant) -> R) -> R {
    with_state(sim, |s, now| f(s.ext::<PowerState>(), now))
}

/// [`with_power`] with the whole simulator state (the power state is `s.ext::<PowerState>()`,
/// already stepped to `now`).
fn with_state<R>(sim: &Sim, f: impl FnOnce(&mut SimState, Instant) -> R) -> R {
    start(sim);
    let now = Instant::now();
    sim.update(|s| {
        let frames = PowerState::host_frames(s);
        s.ext::<PowerState>().tick(now, frames);
        f(s, now)
    })
}

/// Starts the device's timer task for this simulator (idempotent; every entry point of this
/// module calls it, so it runs from the first request, event or touch).
pub fn start(sim: &Sim) {
    let rx = {
        let mut s = lock(&sim.inner.state);
        let p = s.ext::<PowerState>();
        if p.outbox.is_some() {
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        p.outbox = Some(tx);
        rx
    };
    tokio::spawn(driver(sim.clone(), rx));
}

/// The timer task: re-evaluates at every deadline and whenever the simulator state changes
/// (a host frame), and sends queued DISPLAY events in order.
async fn driver(sim: Sim, mut outbox: mpsc::UnboundedReceiver<DisplayEvt>) {
    let mut changed = sim.inner.version.subscribe();
    loop {
        // Step without bumping the version unless something observable changed.
        let now = Instant::now();
        let (next, changed_state) = {
            let mut s = lock(&sim.inner.state);
            let frames = PowerState::host_frames(&s);
            let p = s.ext::<PowerState>();
            let before = (
                p.display,
                p.host_lost,
                p.host_state,
                p.override_mode,
                p.transitions.len(),
            );
            p.tick(now, frames);
            let after = (
                p.display,
                p.host_lost,
                p.host_state,
                p.override_mode,
                p.transitions.len(),
            );
            (p.next_deadline(now), before != after)
        };
        if changed_state {
            sim.inner.version.send_modify(|v| *v += 1);
        }
        changed.borrow_and_update();
        let sleep = async {
            match next {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = sleep => {}
            r = changed.changed() => if r.is_err() { return },
            e = outbox.recv() => match e {
                Some(evt) => send_display(&sim, evt).await,
                None => return,
            },
        }
    }
}

async fn send_display(sim: &Sim, evt: DisplayEvt) {
    if let Some(s) = sim.session() {
        if let Err(e) = s.notify(power::ID, method::DISPLAY, evt.encode()).await {
            tracing::debug!(error = %e, "sim: DISPLAY not sent");
        }
    }
}

/// A touch on the screen (see the module docs). Returns whether it woke the display and whether
/// the UI received it.
pub fn touch(sim: &Sim) -> Touch {
    with_power(sim, |p, now| p.on_touch(now))
}

/// The person sets an override on the keyboard's Settings page (README "Keyboard overrides"):
/// Sleep now (`sleep`), Keep awake (`awake` for `for_s`; the keyboard's row asks for 3600 s), or the
/// Keep awake switch turned off (`none`: ends the override in effect, whatever its origin). The
/// override has the origin `keyboard`: it does not end by lost contact (D5), only at its end, by a
/// touch (`sleep`), another override, or the next HELLO (D3). The keyboard's report to the computer
/// (CHANGED, settings-device key `power.override`) is not sent here: a test sends it itself with
/// [`Sim::request_raw`]; the service's OVERRIDE then replaces this override by a `link` one.
pub fn keyboard_override(sim: &Sim, mode: OverrideMode, for_s: Option<u32>) {
    with_power(sim, |p, now| {
        let for_s = for_s.filter(|_| mode == OverrideMode::Awake);
        p.keyboard_overrides.push(Received {
            at: now,
            msg: Override { mode, for_s },
        });
        p.set_override(now, mode, for_s, OverrideOrigin::Keyboard);
    })
}

/// The USB bus suspends (the computer went to sleep): display OFF (`usb_suspend`).
pub fn usb_suspend(sim: &Sim) {
    with_power(sim, |p, now| {
        p.usb_suspended = true;
        p.evaluate(now, Cause::Usb);
    })
}

/// The USB bus resumes: the display stays as it is until the host sends USER_STATE (or a touch).
pub fn usb_resume(sim: &Sim) {
    with_power(sim, |p, now| {
        p.usb_suspended = false;
        p.await_host = true;
        p.evaluate(now, Cause::Usb);
    })
}

/// Makes the simulator a firmware before `docs/contracts/gaps1/` "Row 6" / "Row 9" (`true`) or
/// one that knows them (`false`, the default): POLICY_GET without `brightness`, the key ignored in
/// POLICY_SET, ERR 1 `unknown method` for REFRESH. Kept across reboots (it is the firmware).
pub fn set_legacy(sim: &Sim, legacy: bool) {
    with_power(sim, |p, _| p.legacy = legacy);
}

/// Refresh passes REFRESH started so far.
pub fn refresh_count(sim: &Sim) -> u64 {
    sim.with(|s| s.ext_ref::<PowerState>().map_or(0, |p| p.refresh_passes))
}

/// Answers every POLICY_SET from now on with ERR `code` `msg` (nothing applied), or as usual again
/// (`None`).
pub fn refuse_policy_set(sim: &Sim, refusal: Option<(ErrorCode, &str)>) {
    with_power(sim, |p, _| {
        p.policy_refusal = refusal.map(|(c, m)| (c, m.to_owned()));
    });
}

/// The device's `brightness` setting (control GET / INFO).
pub fn brightness(sim: &Sim) -> Option<u32> {
    sim.with(|s| {
        s.settings
            .get(BRIGHTNESS)
            .and_then(m80_proto::Value::as_integer)
            .and_then(|n| u32::try_from(n).ok())
    })
}

/// Current display state and why.
pub fn display(sim: &Sim) -> (DisplayState, String) {
    sim.with(|s| {
        s.ext_ref::<PowerState>()
            .map_or((DisplayState::On, why::BOOT.to_string()), |p| {
                (p.display, p.why.clone())
            })
    })
}

/// The power channel.
#[derive(Debug)]
pub struct Channel;

impl SimChannel for Channel {
    const ID: u8 = power::ID;
    const CAPS: &'static [&'static str] = &[power::CAP];

    fn init(s: &mut SimState) {
        s.ext::<PowerState>();
    }

    fn on_boot(s: &mut SimState) {
        let now = Instant::now();
        let frames = PowerState::host_frames(s);
        let p = s.ext::<PowerState>();
        p.boot(now);
        p.frames_seen = frames;
    }

    fn on_hello(s: &mut SimState) {
        let now = Instant::now();
        let frames = PowerState::host_frames(s);
        let p = s.ext::<PowerState>();
        // Timers due before the HELLO first (the HELLO itself is contact).
        p.tick(now, frames);
        p.on_hello(now);
    }

    fn request(ctx: &mut Ctx<'_>, req: &IncomingRequest) -> Reply {
        let sim = ctx.sim;
        with_power(sim, |p, now| {
            p.methods.push(Received {
                at: now,
                msg: req.method,
            })
        });
        match req.method {
            method::POLICY_SET => {
                let patch = decode_policy_patch(&req.payload);
                with_state(sim, |s, now| {
                    let p = s.ext::<PowerState>();
                    let mut patch =
                        patch.map_err(|key| bad(if key.is_empty() { "policy" } else { key }))?;
                    p.policy_sets.push(Received {
                        at: now,
                        msg: patch.clone(),
                    });
                    if let Some((code, msg)) = &p.policy_refusal {
                        return Err(DevErr::new(*code, msg.clone()));
                    }
                    if p.legacy {
                        // an unknown key to that firmware
                        patch.brightness = None;
                    }
                    // `brightness` is checked after every other key (`Policy::validate`); the
                    // policy keeps none (its store is the setting).
                    let applied = patch.apply(&p.policy).map_err(bad)?;
                    p.policy = Policy {
                        brightness: None,
                        ..applied.clone()
                    };
                    p.evaluate(now, Cause::Timer);
                    if let Some(b) = applied.brightness {
                        s.settings
                            .insert(BRIGHTNESS.into(), m80_proto::Value::from(u64::from(b)));
                    }
                    Ok(Ack {}.encode())
                })
            }
            method::POLICY_GET => Ok(with_state(sim, |s, _| {
                let level = s
                    .settings
                    .get(BRIGHTNESS)
                    .and_then(m80_proto::Value::as_integer)
                    .and_then(|n| u32::try_from(n).ok());
                let p = s.ext::<PowerState>();
                Policy {
                    brightness: level.filter(|_| !p.legacy),
                    ..p.policy.clone()
                }
                .encode()
            })),
            method::REFRESH => with_power(sim, |p, now| {
                if p.legacy {
                    return Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method"));
                }
                if p.display != DisplayState::On {
                    return Err(DevErr::new(ErrorCode::Busy, power::refresh::NOT_ON));
                }
                if p.refresh_until.is_some_and(|t| t > now) {
                    return Err(DevErr::new(ErrorCode::Busy, power::refresh::BUSY));
                }
                p.refresh_until = Some(now + REFRESH_PASS);
                p.refresh_passes += 1;
                Ok(Ack {}.encode())
            }),
            method::OVERRIDE => {
                let o: Override = req
                    .decode()
                    .map_err(|e| bad(power::error_key(&e).unwrap_or("mode")))?;
                with_power(sim, |p, now| {
                    p.overrides.push(Received {
                        at: now,
                        msg: o.clone(),
                    });
                    if o.for_s.is_some_and(|s| s > MAX_OVERRIDE_S) {
                        return Err(bad("for_s"));
                    }
                    p.on_override(now, &o);
                    Ok(Ack {}.encode())
                })
            }
            method::HISTORY => {
                let _: m80_proto::chan::power::HistoryReq = dec(req)?;
                Ok(with_power(sim, |p, _| HistoryRsp {
                    events: p.history.iter().cloned().collect(),
                })
                .encode())
            }
            _ => Err(DevErr::new(ErrorCode::UnknownMethod, "unknown method")),
        }
    }

    fn event(sim: &Sim, f: &Frame) {
        if f.method != method::USER_STATE {
            return;
        }
        match UserState::decode(&f.payload) {
            Ok(u) => with_power(sim, |p, now| p.on_user_state(now, &u)),
            Err(e) => tracing::warn!(error = %e, "sim: bad USER_STATE"),
        }
    }
}

/// ERR 2 naming the key (the contract's error shape for a bad policy value).
fn bad(key: &str) -> DevErr {
    DevErr::new(ErrorCode::BadPayload, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ps() -> PowerState {
        PowerState::default()
    }

    fn user(state: UserStateKind, idle_s: u32) -> UserState {
        UserState { state, idle_s }
    }

    fn awake(for_s: Option<u32>) -> Override {
        Override {
            mode: OverrideMode::Awake,
            for_s,
        }
    }

    fn mode(m: OverrideMode) -> Override {
        Override {
            mode: m,
            for_s: None,
        }
    }

    /// A timer step with a host frame (not USER_STATE) seen since the last one: contact.
    fn alive(p: &mut PowerState, t: Instant) {
        let f = p.frames_seen + 1;
        p.tick(t, f);
    }

    /// A timer step without any host frame.
    fn silent(p: &mut PowerState, t: Instant) {
        let f = p.frames_seen;
        p.tick(t, f);
    }

    /// A HELLO accepted at `t` (as `Channel::on_hello`: a frame, then D3 / D6).
    fn hello(p: &mut PowerState, t: Instant) {
        alive(p, t);
        p.on_hello(t);
    }

    #[tokio::test(start_paused = true)]
    async fn timers_dim_then_off_from_the_last_host_input() {
        let mut p = ps();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        p.on_user_state(t0, &user(UserStateKind::Active, 0));
        assert_eq!(p.display, DisplayState::On);
        // A heartbeat 30 s later with idle_s 30: the activity anchor stays at t0.
        p.on_user_state(at(30), &user(UserStateKind::Active, 30));
        assert_eq!(p.next_deadline(at(30)), Some(at(120)));
        // Heartbeats (USER_STATE every 30 s) keep the host's user state; timers decide.
        p.on_user_state(at(90), &user(UserStateKind::Active, 90));
        silent(&mut p, at(120));
        assert_eq!(p.display(), (DisplayState::Dim, "timer"));
        p.on_user_state(at(121), &user(UserStateKind::Idle, 121));
        assert_eq!(p.display(), (DisplayState::Dim, "timer"));
        for s in [151, 181, 211, 241, 271] {
            p.on_user_state(at(s), &user(UserStateKind::Idle, s as u32));
        }
        silent(&mut p, at(300));
        assert_eq!(p.display(), (DisplayState::Off, "timer"));
        p.on_user_state(at(400), &user(UserStateKind::Active, 0));
        assert_eq!(p.display(), (DisplayState::On, "host_active"));
        assert_eq!(p.history.len(), 4);
        assert_eq!(p.history[0].why, "host_active");
        assert_eq!(p.history[3].why, "boot");
    }

    #[tokio::test(start_paused = true)]
    async fn idle_report_past_the_thresholds_is_host_idle() {
        let mut p = ps();
        let t0 = Instant::now() + Duration::from_secs(1000);
        p.on_user_state(t0, &user(UserStateKind::Idle, 180));
        assert_eq!(p.display(), (DisplayState::Dim, "host_idle"));
        p.on_user_state(t0, &user(UserStateKind::DisplayOff, 600));
        assert_eq!(p.display(), (DisplayState::Off, "host_display_off"));
    }

    #[tokio::test(start_paused = true)]
    async fn on_lock_and_always_on_clock() {
        let t0 = Instant::now();
        for (on_lock, aoc, want) in [
            (OnLock::Off, false, DisplayState::Off),
            (OnLock::Off, true, DisplayState::Ambient),
            (OnLock::Dim, false, DisplayState::Dim),
            (OnLock::Stay, false, DisplayState::On),
        ] {
            let mut p = ps();
            p.policy.on_lock = on_lock;
            p.policy.always_on_clock = aoc;
            p.on_user_state(t0, &user(UserStateKind::Locked, 5));
            assert_eq!(p.display, want, "{on_lock:?} {aoc}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn touch_wakes_for_touch_awake_s_and_is_swallowed() {
        let mut p = ps();
        let t0 = Instant::now();
        p.on_user_state(t0, &user(UserStateKind::DisplayOff, 600));
        assert_eq!(p.display, DisplayState::Off);
        let t = p.on_touch(t0 + Duration::from_secs(1));
        assert_eq!(t, Touch { woke: true, delivered: false });
        assert_eq!(p.display(), (DisplayState::On, "touch"));
        let t = p.on_touch(t0 + Duration::from_secs(2));
        assert_eq!(t, Touch { woke: false, delivered: true });
        alive(&mut p, t0 + Duration::from_secs(31));
        assert_eq!(p.display, DisplayState::On);
        alive(&mut p, t0 + Duration::from_secs(32));
        assert_eq!(p.display(), (DisplayState::Off, "host_display_off"));
        // wake_on_touch off: no wake, not delivered
        p.policy.wake_on_touch = false;
        let t = p.on_touch(t0 + Duration::from_secs(40));
        assert_eq!(t, Touch { woke: false, delivered: false });
        assert_eq!(p.display, DisplayState::Off);
    }

    /// D4 / D5: an `awake` that ends at its `for_s` counts as activity until then — the policy
    /// resumes from there (m80fw's expiry rule; wave 1 of the simulator went dark at once).
    #[tokio::test(start_paused = true)]
    async fn awake_expiry_counts_as_activity_until_its_end() {
        let mut p = ps();
        let t0 = Instant::now() + Duration::from_secs(1000);
        let at = |s: u64| t0 + Duration::from_secs(s);
        p.on_user_state(t0, &user(UserStateKind::Idle, 400));
        assert_eq!(p.display, DisplayState::Off);
        p.on_override(t0, &awake(Some(60)));
        assert_eq!(p.display(), (DisplayState::On, "override"));
        assert_eq!(p.override_origin, Some(OverrideOrigin::Link));
        // The host keeps saying idle (heartbeats): ON until dim_after_s after the end.
        p.on_user_state(at(30), &user(UserStateKind::Idle, 430));
        alive(&mut p, at(60));
        assert_eq!(p.override_mode, None);
        assert_eq!(p.override_origin, None);
        assert_eq!(p.display(), (DisplayState::On, "override"));
        for s in [90, 120, 150] {
            p.on_user_state(at(s), &user(UserStateKind::Idle, 400 + s as u32));
        }
        silent(&mut p, at(179));
        assert_eq!(p.display, DisplayState::On);
        silent(&mut p, at(180));
        assert_eq!(p.display(), (DisplayState::Dim, "timer"));
        for s in [180, 210, 240, 270, 300, 330] {
            p.on_user_state(at(s), &user(UserStateKind::Idle, 400 + s as u32));
        }
        silent(&mut p, at(359));
        assert_eq!(p.display, DisplayState::Dim);
        silent(&mut p, at(360));
        assert_eq!(p.display(), (DisplayState::Off, "timer"));
        // `for_s` 0 is "until cancelled" (as m80fw), not an override that is over at once.
        p.on_override(at(400), &awake(Some(0)));
        assert_eq!(p.override_mode, Some(ActiveOverride::Awake { until: None }));
        assert_eq!(p.display(), (DisplayState::On, "override"));
    }

    /// D5: a `sleep` ends by a touch, OVERRIDE `none` / `awake` — not by a USER_STATE `active`
    /// (m80d sends `none` at the next input; wave 1 of the simulator ended it on `active`).
    #[tokio::test(start_paused = true)]
    async fn sleep_ends_by_touch_or_none_not_by_host_active() {
        let mut p = ps();
        let t0 = Instant::now() + Duration::from_secs(1000);
        let at = |s: u64| t0 + Duration::from_secs(s);
        p.on_user_state(t0, &user(UserStateKind::Active, 0));
        p.on_override(at(10), &mode(OverrideMode::Sleep));
        assert_eq!(p.display(), (DisplayState::Off, "override"));
        p.on_user_state(at(40), &user(UserStateKind::Active, 30));
        assert_eq!(p.display, DisplayState::Off, "input before the override");
        p.on_user_state(at(50), &user(UserStateKind::Active, 0));
        assert_eq!(p.display(), (DisplayState::Off, "override"), "fresh input");
        assert!(matches!(p.override_mode, Some(ActiveOverride::Sleep { .. })));
        // OVERRIDE none (what m80d sends at that input): the host is active, so it brightens.
        p.on_override(at(51), &mode(OverrideMode::None));
        assert_eq!(p.display(), (DisplayState::On, "override"));
        // A touch ends it too.
        p.on_override(at(60), &mode(OverrideMode::Sleep));
        assert_eq!(p.display, DisplayState::Off);
        p.on_touch(at(70));
        assert_eq!(p.override_mode, None);
        assert_eq!(p.display(), (DisplayState::On, "touch"));
        // ... and so does an `awake`.
        p.on_override(at(80), &mode(OverrideMode::Sleep));
        assert_eq!(p.display(), (DisplayState::Off, "override"), "sleep ends the touch window");
        p.on_override(at(81), &awake(None));
        assert_eq!(p.display(), (DisplayState::On, "override"));
    }

    #[tokio::test(start_paused = true)]
    async fn host_loss_falls_back_to_local_timers() {
        let mut p = ps();
        let t0 = Instant::now();
        p.tick(t0, 1);
        assert!(!p.host_lost);
        p.policy.on_lock = OnLock::Dim;
        p.on_user_state(t0, &user(UserStateKind::Locked, 0));
        assert_eq!(p.display, DisplayState::Dim);
        p.tick(t0 + Duration::from_secs(89), 2);
        assert!(!p.host_lost);
        p.tick(t0 + Duration::from_secs(89 + 90), 2);
        assert!(p.host_lost);
        // Only the local timers remain: the last input was at t0, so OFF at t0 + 300 s.
        assert_eq!(p.host_state, None);
        p.tick(t0 + Duration::from_secs(300), 2);
        assert_eq!(p.display, DisplayState::Off);
    }

    /// USER_STATE `suspending` and a `sleep` override both in force: OFF with `why`
    /// `host_suspending` (suspending ranks above the sleep override, as on m80fw: README "What the
    /// firmware decided"). The transition that shows it: a touch wakes the display while the host
    /// is suspending, then the sleep override (which ends the touch window) turns it off again.
    #[tokio::test(start_paused = true)]
    async fn suspending_ranks_above_a_sleep_override() {
        let mut p = ps();
        let t0 = Instant::now(); // just booted: ON
        let at = |s: u64| t0 + Duration::from_secs(s);
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::Suspending, 0));
        assert_eq!(p.display(), (DisplayState::Off, "host_suspending"));
        p.on_touch(at(1));
        assert_eq!(p.display(), (DisplayState::On, "touch"));
        p.on_override(at(2), &mode(OverrideMode::Sleep));
        assert_eq!(p.display(), (DisplayState::Off, "host_suspending"));
        assert!(matches!(p.override_mode, Some(ActiveOverride::Sleep { .. })));
    }

    /// D2 / D6: contact (any frame) and the host's user state (USER_STATE only) lapse separately.
    /// P1 in unit form: only PINGs after the override — it holds, the user state lapses at 90 s.
    #[tokio::test(start_paused = true)]
    async fn contact_and_user_state_lapse_separately() {
        let mut p = ps();
        let t0 = Instant::now() + Duration::from_secs(1000);
        let at = |s: u64| t0 + Duration::from_secs(s);
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::Idle, 1000));
        assert_eq!(p.display, DisplayState::Off);
        p.on_override(t0, &awake(None));
        assert_eq!(p.display(), (DisplayState::On, "override"));
        for s in (10..=300).step_by(10) {
            alive(&mut p, at(s));
            if s < 90 {
                assert_eq!(p.host_state, Some(UserStateKind::Idle), "{s}");
            } else {
                assert_eq!(p.host_state, None, "user state lapsed: {s}");
            }
            assert!(!p.host_lost, "{s}");
            assert_eq!(p.override_origin, Some(OverrideOrigin::Link), "{s}");
            assert_eq!(p.display(), (DisplayState::On, "override"), "{s}");
        }
        assert_eq!(p.contact_ms(at(305)), Some(5000));
        assert_eq!(p.ovr_origin(), Some("link"));
        // A frame that is not USER_STATE never brings the user state back; a USER_STATE does.
        p.on_user_state(at(301), &user(UserStateKind::Locked, 0));
        assert_eq!(p.host_state, Some(UserStateKind::Locked));
        assert_eq!(p.display(), (DisplayState::On, "override"), "awake beats locked");
    }

    /// D2 / D4, P2 and P3 in unit form: a `link` override ends after 90 s without any frame.
    #[tokio::test(start_paused = true)]
    async fn link_override_ends_after_90_s_without_contact() {
        // P2: awake until cancelled, then silence.
        let mut p = ps();
        let t0 = Instant::now() + Duration::from_secs(1000);
        let at = |s: u64| t0 + Duration::from_secs(s);
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::Idle, 1000));
        assert_eq!(p.display, DisplayState::Off);
        p.on_override(t0, &awake(None));
        assert_eq!(p.next_deadline(t0), Some(at(90)), "contact deadline");
        silent(&mut p, at(89));
        assert_eq!(p.display(), (DisplayState::On, "override"));
        assert!(p.override_mode.is_some());
        silent(&mut p, at(90));
        assert!(p.host_lost);
        assert_eq!((p.override_mode, p.ovr_origin()), (None, None));
        assert_eq!(p.display, DisplayState::On, "ending never brightens or darkens at once");
        silent(&mut p, at(209));
        assert_eq!(p.display, DisplayState::On);
        silent(&mut p, at(210));
        assert_eq!(p.display(), (DisplayState::Dim, "host_lost"));
        silent(&mut p, at(390));
        assert_eq!(p.display(), (DisplayState::Off, "host_lost"));
        assert_eq!(p.contact_ms(at(390)), Some(390_000));

        // P3: sleep, then silence: ends at 90 s and the display stays OFF (the timers alone would
        // say ON: the host's last input was only 90 s ago); a touch wakes it as usual.
        let mut p = ps();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::Active, 0));
        p.on_override(t0, &mode(OverrideMode::Sleep));
        assert_eq!(p.display(), (DisplayState::Off, "override"));
        silent(&mut p, at(90));
        assert_eq!(p.override_mode, None);
        assert_eq!(p.display(), (DisplayState::Off, "override"));
        silent(&mut p, at(100));
        assert_eq!(p.display, DisplayState::Off);
        p.on_touch(at(101));
        assert_eq!(p.display(), (DisplayState::On, "touch"));
    }

    /// D3 / D6: a HELLO ends every override (an `awake` counts as activity until then) and drops the
    /// previous host's user state; nothing brightens by itself.
    #[tokio::test(start_paused = true)]
    async fn hello_ends_every_override_and_drops_the_user_state() {
        let mut p = ps();
        let t0 = Instant::now() + Duration::from_secs(1000);
        let at = |s: u64| t0 + Duration::from_secs(s);
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::Idle, 1000));
        assert_eq!(p.display, DisplayState::Off);
        p.on_override(t0, &awake(Some(3600)));
        assert_eq!(p.display(), (DisplayState::On, "override"));
        // P4 device run: a HELLO, nothing re-sent → ended; ON until DIM 120 s after the HELLO.
        hello(&mut p, at(100));
        assert_eq!((p.override_mode, p.host_state), (None, None));
        assert_eq!(p.display, DisplayState::On);
        p.on_user_state(at(101), &user(UserStateKind::Idle, 1101));
        assert_eq!(p.display, DisplayState::On, "the awake's end is the newest activity");
        for s in [131, 161, 191] {
            p.on_user_state(at(s), &user(UserStateKind::Idle, 1000 + s as u32));
        }
        silent(&mut p, at(219));
        assert_eq!(p.display, DisplayState::On);
        silent(&mut p, at(220));
        assert_eq!(p.display(), (DisplayState::Dim, "timer"));

        // A sleep and a keyboard awake end too; dropping `display_off` does not brighten.
        let mut p = ps();
        let t0 = Instant::now();
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::DisplayOff, 0));
        assert_eq!(p.display, DisplayState::Off);
        hello(&mut p, t0 + Duration::from_secs(5));
        assert_eq!(p.host_state, None);
        assert_eq!(p.display(), (DisplayState::Off, "host_display_off"), "monotonic");
        p.on_override(t0 + Duration::from_secs(6), &mode(OverrideMode::Sleep));
        hello(&mut p, t0 + Duration::from_secs(7));
        assert_eq!(p.override_mode, None);
        assert_eq!(p.display, DisplayState::Off);
        p.set_override(
            t0 + Duration::from_secs(8),
            OverrideMode::Awake,
            Some(3600),
            OverrideOrigin::Keyboard,
        );
        assert_eq!(p.display(), (DisplayState::On, "override"));
        hello(&mut p, t0 + Duration::from_secs(9));
        assert_eq!(p.override_mode, None);
        assert_eq!(p.display, DisplayState::On);
    }

    /// D1 / D5, P5 in unit form: a `keyboard` override does not end by lost contact; it ends at its
    /// time, at a HELLO, or when an OVERRIDE from the link replaces it (which D2 then applies to).
    #[tokio::test(start_paused = true)]
    async fn keyboard_override_survives_lost_contact_only() {
        let mut p = ps();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        // No host at all (contact_ms null): OFF by the local timers, then Keep awake on the
        // keyboard, then five minutes of silence.
        silent(&mut p, at(300));
        assert_eq!(p.display(), (DisplayState::Off, "timer"));
        p.set_override(at(300), OverrideMode::Awake, Some(3600), OverrideOrigin::Keyboard);
        assert_eq!(p.ovr_origin(), Some("keyboard"));
        assert_eq!(p.contact_ms(at(300)), None);
        assert_eq!(p.display(), (DisplayState::On, "override"));
        silent(&mut p, at(600));
        assert_eq!(p.display(), (DisplayState::On, "override"));
        assert_eq!(p.ovr_origin(), Some("keyboard"));
        // Linked, then contact lost: still the keyboard's.
        hello(&mut p, at(601));
        assert_eq!(p.override_mode, None, "a HELLO ends it");
        p.set_override(at(602), OverrideMode::Awake, Some(3600), OverrideOrigin::Keyboard);
        silent(&mut p, at(602 + 200));
        assert!(p.host_lost);
        assert_eq!(p.ovr_origin(), Some("keyboard"));
        // Ends at its 3600 s; activity until then.
        silent(&mut p, at(602 + 3599));
        assert!(p.override_mode.is_some());
        silent(&mut p, at(602 + 3600));
        assert_eq!(p.override_mode, None);
        assert_eq!(p.display(), (DisplayState::On, "override"));
        silent(&mut p, at(602 + 3600 + 120));
        assert_eq!(p.display, DisplayState::Dim);

        // The service applies the keyboard's report: its OVERRIDE replaces the keyboard override by
        // a `link` one with the same end, and D2 applies from then on.
        let mut p = ps();
        let t0 = Instant::now();
        hello(&mut p, t0);
        p.set_override(t0, OverrideMode::Awake, Some(3600), OverrideOrigin::Keyboard);
        p.on_override(t0, &awake(Some(3600)));
        assert_eq!(p.ovr_origin(), Some("link"));
        silent(&mut p, t0 + Duration::from_secs(90));
        assert_eq!(p.override_mode, None);
        // A keyboard sleep ends at a touch; the keyboard's `none` ends a link awake.
        let kb = OverrideOrigin::Keyboard;
        p.set_override(t0 + Duration::from_secs(91), OverrideMode::Sleep, None, kb);
        assert_eq!(p.display(), (DisplayState::Off, "override"));
        p.on_touch(t0 + Duration::from_secs(92));
        assert_eq!(p.override_mode, None);
        p.on_override(t0 + Duration::from_secs(93), &awake(None));
        p.set_override(t0 + Duration::from_secs(94), OverrideMode::None, None, kb);
        assert_eq!((p.override_mode, p.override_origin), (None, None));
    }

    /// The monotonic rule (as m80fw): only activity makes the display brighter.
    #[tokio::test(start_paused = true)]
    async fn nothing_brightens_without_activity() {
        let mut p = ps();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        hello(&mut p, t0);
        p.on_user_state(t0, &user(UserStateKind::Idle, 0));
        alive(&mut p, at(120));
        assert_eq!(p.display, DisplayState::Dim);
        // A longer dim_after_s would put the timers back at ON: not without activity.
        p.policy.dim_after_s = 600;
        p.policy.off_after_s = 900;
        p.evaluate(at(121), Cause::Timer);
        assert_eq!(p.display, DisplayState::Dim);
        // A locked → idle change with recent input is not activity either.
        p.on_user_state(at(122), &user(UserStateKind::Idle, 1));
        assert_eq!(p.display, DisplayState::Dim);
        // A fresh `active` is.
        p.on_user_state(at(123), &user(UserStateKind::Active, 0));
        assert_eq!(p.display(), (DisplayState::On, "host_active"));
    }

    /// xorshift64*: deterministic randomness for the property test.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// DESIGN-sleep.md's property: for any interleaving of host states, touches, USB suspend /
    /// resume and host silence (link drops), the display is never OFF with a touch in the last
    /// `touch_awake_s`, and never ON without activity (host input or touch) in the last
    /// `dim_after_s` (so never ON longer than `off_after_s` without activity). No overrides.
    #[tokio::test(start_paused = true)]
    async fn property_touch_wakes_and_nothing_stays_on_without_activity() {
        let kinds = UserStateKind::ALL;
        for seed in 1..=300u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut p = ps();
            p.policy.dim_after_s = 5 + r.below(200) as u32;
            p.policy.off_after_s = p.policy.dim_after_s + r.below(300) as u32;
            p.policy.touch_awake_s = 5 + r.below(60) as u32;
            p.policy.on_lock = OnLock::ALL[r.below(3) as usize];
            let pol = p.policy.clone();
            let mut now = Instant::now();
            let boot = now;
            let mut frames = 0u64;
            let mut host_input: Option<Instant> = None;
            let mut touch: Option<Instant> = None;
            for step in 0..80 {
                now += Duration::from_millis(r.below(90_000));
                match r.below(10) {
                    0..=3 => {
                        let idle_s = r.below(700) as u32;
                        let u = user(kinds[r.below(kinds.len() as u64) as usize], idle_s);
                        frames += 1;
                        p.tick(now, frames);
                        p.on_user_state(now, &u);
                        host_input = Some(now - Duration::from_secs(u64::from(idle_s)));
                    }
                    4 | 5 => {
                        p.tick(now, frames);
                        p.on_touch(now);
                        touch = Some(now);
                    }
                    6 => {
                        p.tick(now, frames);
                        p.usb_suspended = true;
                        p.evaluate(now, Cause::Usb);
                    }
                    7 => {
                        p.tick(now, frames);
                        p.usb_suspended = false;
                        p.await_host = true;
                        p.evaluate(now, Cause::Usb);
                    }
                    8 => {
                        // a heartbeat-only frame (keepalive), no new state
                        frames += 1;
                        p.tick(now, frames);
                    }
                    _ => p.tick(now, frames), // silence: maybe host_lost
                }
                let ctx = format!("seed {seed} step {step} {pol:?} display {:?} why {}", p.display, p.why);
                let touched = touch.is_some_and(|t| now - t < Duration::from_secs(u64::from(pol.touch_awake_s)));
                if touched {
                    assert_eq!(p.display, DisplayState::On, "touch must wake: {ctx}");
                }
                if p.display == DisplayState::On && !touched {
                    let activity = [touch, Some(host_input.unwrap_or(boot))]
                        .into_iter()
                        .flatten()
                        .max()
                        .unwrap();
                    assert!(
                        now - activity < Duration::from_secs(u64::from(pol.dim_after_s)),
                        "on without recent activity: {ctx}"
                    );
                }
            }
        }
    }

    /// "Overrides and lost contact" as a property: for any interleaving of link and keyboard
    /// overrides, USER_STATEs, keepalive-only frames, HELLOs, touches and silence —
    /// * a `link` override never outlives 90 s without contact (D2), a `keyboard` one may (D5);
    /// * right after a HELLO there is no override and no host user state (D3, D6);
    /// * the host's user state is only there with a USER_STATE in the last 90 s since the last HELLO;
    /// * a `sleep` is never ended by a USER_STATE (D5);
    /// * the display only gets brighter with activity since the last transition (a touch, a USER_STATE
    ///   `active`, an `awake`) or continuous activity (the live host's `active`, an `awake` in force).
    #[tokio::test(start_paused = true)]
    async fn property_overrides_and_lost_contact() {
        use OverrideMode::{Awake, None as Off, Sleep};
        let mut keyboard_held = 0;
        for seed in 1..=400u64 {
            let mut r = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
            let mut p = ps();
            p.policy.dim_after_s = 5 + r.below(200) as u32;
            p.policy.off_after_s = p.policy.dim_after_s + r.below(300) as u32;
            p.policy.on_lock = OnLock::ALL[r.below(3) as usize];
            let mut now = Instant::now();
            let mut frames = 0u64;
            let mut last_frame: Option<Instant> = None;
            let mut last_user: Option<Instant> = None;
            let mut pending_activity = false;
            let mut trace: Vec<String> = vec![];
            for step in 0..120 {
                now += Duration::from_millis(r.below(60_000));
                let before = p.display;
                let transitions = p.transitions.len();
                let sleeping = matches!(p.override_mode, Some(ActiveOverride::Sleep { .. }));
                // The step's tick runs first: an `awake` still in force (or the live host's `active`)
                // may brighten the display before the step's action ends it.
                let continuous_before = matches!(
                    p.override_mode,
                    Some(ActiveOverride::Awake { until }) if until.is_none_or(|t| t > now)
                ) || (p.host_active_now()
                    && p.last_user_state.is_some_and(|t| now - t < USER_STATE_LIFE));
                let mut activity = false;
                let mut after_hello = false;
                let mut user_state = false;
                let label = match r.below(12) {
                    0..=2 => {
                        let kinds = UserStateKind::ALL;
                        let u = user(kinds[r.below(kinds.len() as u64) as usize], r.below(400) as u32);
                        frames += 1;
                        p.tick(now, frames);
                        p.on_user_state(now, &u);
                        activity = u.state == UserStateKind::Active;
                        last_frame = Some(now);
                        last_user = Some(now);
                        user_state = true;
                        format!("USER_STATE {} {}", u.state, u.idle_s)
                    }
                    3 | 4 => {
                        let m = [Awake, Sleep, Off][r.below(3) as usize];
                        let for_s = [None, Some(30), Some(3600)][r.below(3) as usize];
                        frames += 1;
                        p.tick(now, frames);
                        p.on_override(now, &Override { mode: m, for_s });
                        activity = m == Awake;
                        last_frame = Some(now);
                        format!("OVERRIDE {m} {for_s:?}")
                    }
                    5 => {
                        let m = [Awake, Sleep, Off][r.below(3) as usize];
                        p.tick(now, frames);
                        let for_s = (m == Awake).then_some(3600);
                        p.set_override(now, m, for_s, OverrideOrigin::Keyboard);
                        activity = m == Awake;
                        format!("keyboard {m}")
                    }
                    6 => {
                        frames += 1;
                        p.tick(now, frames);
                        p.on_hello(now);
                        last_frame = Some(now);
                        last_user = None;
                        after_hello = true;
                        "HELLO".into()
                    }
                    7 => {
                        p.tick(now, frames);
                        p.on_touch(now);
                        activity = true;
                        "touch".into()
                    }
                    8 | 9 => {
                        frames += 1;
                        p.tick(now, frames);
                        last_frame = Some(now);
                        "PING".into()
                    }
                    _ => {
                        p.tick(now, frames);
                        "silence".into()
                    }
                };
                pending_activity |= activity;
                trace.push(format!(
                    "{step}: +{:?} {label} -> {:?} {} awake {:?} {:?} host {:?}",
                    now - p.boot_at,
                    p.display,
                    p.why,
                    p.override_mode.map(|o| matches!(o, ActiveOverride::Awake { .. })),
                    p.override_origin,
                    p.host_state
                ));
                let ctx = format!(
                    "seed {seed} step {step} display {:?} why {} ovr {:?} {:?}\n{}",
                    p.display,
                    p.why,
                    p.override_mode,
                    p.override_origin,
                    trace[trace.len().saturating_sub(8)..].join("\n")
                );
                match p.override_origin {
                    Some(OverrideOrigin::Link) => {
                        let f = last_frame.expect("a link override needs a frame");
                        assert!(now - f < CONTACT, "link override without contact: {ctx}");
                    }
                    Some(OverrideOrigin::Keyboard)
                        if last_frame.is_none_or(|f| now - f >= CONTACT) =>
                    {
                        keyboard_held += 1;
                    }
                    _ => {}
                }
                if after_hello {
                    assert_eq!((p.override_mode, p.host_state), (None, None), "{ctx}");
                }
                if p.host_state.is_some() {
                    let u = last_user.expect("user state needs a USER_STATE");
                    assert!(now - u < USER_STATE_LIFE, "stale user state: {ctx}");
                }
                if sleeping && user_state {
                    assert!(
                        matches!(p.override_mode, Some(ActiveOverride::Sleep { .. })),
                        "a USER_STATE ended a sleep: {ctx}"
                    );
                }
                if rank(p.display) > rank(before) {
                    assert!(
                        pending_activity || continuous_before || p.continuous_activity(),
                        "brighter without activity ({before:?}): {ctx}"
                    );
                }
                if p.transitions.len() != transitions {
                    pending_activity = activity;
                }
            }
        }
        assert!(keyboard_held > 0, "the runs include keyboard overrides outliving lost contact");
    }

    // ---- brightness and REFRESH over the wire (gaps1 "Row 6", "Row 9"), with a bare host session

    mod wire {
        use super::*;
        use crate::{Sim, SimConfig};
        use m80_link::{LinkError, Session, SessionConfig, SessionHandle};
        use m80_proto::chan::control::{Get, Hello, InfoReq};
        use m80_proto::chan::power::{PolicyGet, RefreshReq};
        use tokio::sync::broadcast;

        struct W {
            sim: Sim,
            host: SessionHandle,
            _dir: tempfile::TempDir,
        }

        async fn linked() -> W {
            let dir = tempfile::tempdir().unwrap();
            let sim = Sim::new(SimConfig::new(dir.path())).unwrap();
            let (a, b) = tokio::io::duplex(1 << 16);
            sim.attach(b);
            let (in_tx, mut in_rx) = mpsc::channel::<IncomingRequest>(4);
            let (ev_tx, _) = broadcast::channel(16);
            tokio::spawn(async move {
                while let Some(r) = in_rx.recv().await {
                    r.error(ErrorCode::UnknownMethod, "test host").await;
                }
            });
            let host = Session::spawn(a, SessionConfig::default(), in_tx, ev_tx);
            host.call(&Hello {
                proto: 1,
                host: "test".into(),
                host_ver: "0".into(),
                max_frame: 4096,
                ..Hello::default()
            })
            .await
            .unwrap();
            W {
                sim,
                host,
                _dir: dir,
            }
        }

        fn err(r: Result<impl std::fmt::Debug, LinkError>) -> (ErrorCode, String) {
            match r {
                Err(LinkError::Remote { code, msg }) => (code, msg),
                other => panic!("expected ERR, got {other:?}"),
            }
        }

        fn with(b: u32) -> Policy {
            Policy {
                brightness: Some(b),
                ..Policy::default()
            }
        }

        async fn level(w: &W) -> (u32, Value) {
            let info = w.host.call(&InfoReq).await.unwrap().brightness;
            let get = w
                .host
                .call(&Get {
                    key: "brightness".into(),
                })
                .await
                .unwrap()
                .value;
            (info, get)
        }

        use m80_proto::Value;

        #[tokio::test(start_paused = true)]
        async fn policy_brightness_is_the_brightness_setting() {
            let w = linked().await;
            // POLICY_GET always reports the level in force (the setting starts at 80)
            assert_eq!(w.host.call(&PolicyGet).await.unwrap(), with(80));
            // POLICY_SET with brightness: the setting (INFO, GET), not the policy
            w.host.call(&with(55)).await.unwrap();
            assert_eq!(level(&w).await, (55, Value::from(55u64)));
            assert_eq!(brightness(&w.sim), Some(55));
            assert_eq!(w.sim.with(|s| s.ext_ref::<PowerState>().unwrap().policy.brightness), None);
            assert_eq!(w.host.call(&PolicyGet).await.unwrap(), with(55));
            // without the key the level is left as it is
            w.host
                .call(&Policy {
                    dim_level: 20,
                    ..Policy::default()
                })
                .await
                .unwrap();
            assert_eq!(level(&w).await.0, 55);
            assert_eq!(w.host.call(&PolicyGet).await.unwrap().dim_level, 20);
            // a bad level: ERR 2 "brightness", nothing of the request applied
            let bad = Policy {
                dim_level: 30,
                brightness: Some(101),
                ..Policy::default()
            };
            assert_eq!(err(w.host.call(&bad).await), (ErrorCode::BadPayload, "brightness".into()));
            assert_eq!(level(&w).await.0, 55);
            assert_eq!(w.host.call(&PolicyGet).await.unwrap().dim_level, 20);
            // ... checked after every other key
            let worse = Policy {
                static_limit_s: 1,
                brightness: Some(101),
                ..Policy::default()
            };
            assert_eq!(err(w.host.call(&worse).await).1, "static_limit_s");
            // the level survives a reboot (it is the setting's NVS key)
            w.sim.reboot_in_place();
            assert_eq!(brightness(&w.sim), Some(55));
            let methods: Vec<u16> = w.sim.with(|s| {
                s.ext_ref::<PowerState>()
                    .unwrap()
                    .methods
                    .iter()
                    .map(|r| r.msg)
                    .collect()
            });
            assert_eq!(methods[..3], [method::POLICY_GET, method::POLICY_SET, method::POLICY_GET]);
        }

        #[tokio::test(start_paused = true)]
        async fn a_legacy_firmware_knows_no_brightness_and_no_refresh() {
            let w = linked().await;
            set_legacy(&w.sim, true);
            let got = w.host.call(&PolicyGet).await.unwrap();
            assert_eq!((got.brightness, got), (None, Policy::default()));
            w.host.call(&with(30)).await.unwrap();
            assert_eq!(level(&w).await.0, 80, "the key is ignored");
            assert_eq!(err(w.host.call(&RefreshReq).await), (ErrorCode::UnknownMethod, "unknown method".into()));
            assert_eq!(refresh_count(&w.sim), 0);
            set_legacy(&w.sim, false);
            w.host.call(&with(30)).await.unwrap();
            assert_eq!(level(&w).await.0, 30);
        }

        #[tokio::test(start_paused = true)]
        async fn refresh_runs_one_pass_while_on() {
            let w = linked().await;
            assert_eq!(display(&w.sim).0, DisplayState::On);
            w.host.call(&RefreshReq).await.unwrap();
            assert_eq!(refresh_count(&w.sim), 1);
            // while the pass runs: busy, nothing started
            tokio::time::sleep(REFRESH_PASS - Duration::from_millis(10)).await;
            assert_eq!(err(w.host.call(&RefreshReq).await), (ErrorCode::Busy, "busy".into()));
            assert_eq!(refresh_count(&w.sim), 1);
            tokio::time::sleep(Duration::from_millis(20)).await;
            w.host.call(&RefreshReq).await.unwrap();
            assert_eq!(refresh_count(&w.sim), 2);
            // not ON (sleep now): display not on
            tokio::time::sleep(REFRESH_PASS).await;
            w.host
                .call(&Override {
                    mode: OverrideMode::Sleep,
                    for_s: None,
                })
                .await
                .unwrap();
            assert_eq!(display(&w.sim).0, DisplayState::Off);
            assert_eq!(err(w.host.call(&RefreshReq).await), (ErrorCode::Busy, "display not on".into()));
            assert_eq!(refresh_count(&w.sim), 2);
        }

        #[tokio::test(start_paused = true)]
        async fn policy_set_can_be_refused_for_a_test() {
            let w = linked().await;
            refuse_policy_set(&w.sim, Some((ErrorCode::Denied, "no")));
            assert_eq!(err(w.host.call(&with(10)).await), (ErrorCode::Denied, "no".into()));
            assert_eq!(level(&w).await.0, 80);
            refuse_policy_set(&w.sim, None);
            w.host.call(&with(10)).await.unwrap();
            assert_eq!(level(&w).await.0, 10);
        }
    }
}
