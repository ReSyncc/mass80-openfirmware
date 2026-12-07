//! `power.*` and the `power` topic (`host/docs/ipc/power.md`, contract `docs/contracts/power/ipc.md`).

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// Policy, display/user state, override and scope.
    pub const POWER_GET: &str = "power.get";
    /// Validate, apply and persist a (partial) policy; switch scope.
    pub const POWER_SET_POLICY: &str = "power.set_policy";
    /// Keep awake / sleep now / cancel.
    pub const POWER_OVERRIDE: &str = "power.override";
    /// The device's last display transitions.
    pub const POWER_HISTORY: &str = "power.history";
    /// One refresh pass on the device ("clear ghosting"; `docs/contracts/gaps1/` "Row 9").
    pub const POWER_REFRESH: &str = "power.refresh";
}

/// Notification method names.
pub mod notify {
    /// [`super::PowerNote`]: one part (`display`, `user`, `override`, or `policy` with `scope`)
    /// changed. Topic `power`.
    pub const POWER: &str = "power";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["power"];

/// Which policy slot is in effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The global default.
    #[default]
    Global,
    /// This computer's own policy (keyed by its host id).
    ThisComputer,
}

/// `on_lock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnLock {
    /// Display off while locked.
    #[default]
    Off,
    /// Dim while locked.
    Dim,
    /// Keep following the timers.
    Stay,
}

/// The display policy: exactly the keys and ranges of the channel's policy map
/// (`docs/contracts/power/channel.md`; `brightness` from `docs/contracts/gaps1/` "Row 6").
///
/// A result type: unknown keys are ignored (a key added later does not break this client), and
/// `brightness` decodes as `None` from a service before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// Seconds without activity before dimming (5–86400).
    pub dim_after_s: u32,
    /// Seconds without activity before turning off (≥ `dim_after_s`, ≤ 86400).
    pub off_after_s: u32,
    /// Dim brightness, percent (1–100).
    pub dim_level: u32,
    /// Behaviour while the computer is locked.
    pub on_lock: OnLock,
    /// A touch wakes the display.
    pub wake_on_touch: bool,
    /// How long a touch keeps the display on (5–3600).
    pub touch_awake_s: u32,
    /// Ambient clock instead of off.
    pub always_on_clock: bool,
    /// Pixel shift.
    pub pixel_shift: bool,
    /// Static-content watchdog limit, seconds (60–86400).
    pub static_limit_s: u32,
    /// The user's backlight level, percent (0–100); `null`: this slot sets none and the keyboard
    /// keeps its own level (the default for every slot). Always serialised (`null` included).
    #[serde(default)]
    pub brightness: Option<u32>,
}

/// A partial policy (`power.set_policy` params, and a slot as stored in `[power.global]` /
/// `[power.computers.<host_id>]`): only the keys present change. Unknown keys are refused.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartialPolicy {
    /// See [`Policy::dim_after_s`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim_after_s: Option<u32>,
    /// See [`Policy::off_after_s`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_after_s: Option<u32>,
    /// See [`Policy::dim_level`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim_level: Option<u32>,
    /// See [`Policy::on_lock`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_lock: Option<OnLock>,
    /// See [`Policy::wake_on_touch`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_on_touch: Option<bool>,
    /// See [`Policy::touch_awake_s`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touch_awake_s: Option<u32>,
    /// See [`Policy::always_on_clock`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_on_clock: Option<bool>,
    /// See [`Policy::pixel_shift`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_shift: Option<bool>,
    /// See [`Policy::static_limit_s`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_limit_s: Option<u32>,
    /// See [`Policy::brightness`]. In `power.set_policy` a JSON `null` makes the slot set no
    /// brightness again; this type reads that `null` as absent (`None`) and cannot send it, so a
    /// client clearing it sends the JSON itself. In the config file, absent = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u32>,
}

/// The device's display state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// `on` | `dim` | `off` | `ambient`.
    pub state: String,
    /// Reason of the last transition (the channel's `why` values; open text).
    pub why: String,
    /// When the service learned of it: service wall clock, Unix ms.
    pub since_ms: u64,
}

/// What the service reports about the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserInfo {
    /// `active` | `idle` | `display_off` | `locked` | `suspending`.
    pub state: String,
    /// Seconds since the last keyboard/mouse input.
    pub idle_s: u64,
}

/// An override in effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverrideInfo {
    /// `awake` | `sleep`.
    pub mode: String,
    /// End, service wall clock, Unix ms; `null` = until cancelled (`awake` without `for_s`) or
    /// until the next user activity (`sleep`).
    pub until_ms: Option<u64>,
}

/// Params of `power.get`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PowerGetParams {
    /// Read this slot's policy instead of the active one's (the scope does not change).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Result of `power.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerGet {
    /// The policy of [`PowerGet::slot`] (without `slot` in the params: the active scope's slot,
    /// the policy in effect).
    pub policy: Policy,
    /// The device's display state; `null` when no device is linked (or it does not support
    /// `power`).
    pub display: Option<DisplayInfo>,
    /// The user state last reported to the device.
    pub user: UserInfo,
    /// The override in effect, if any.
    #[serde(rename = "override")]
    pub override_: Option<OverrideInfo>,
    /// The active scope.
    pub scope: Scope,
    /// The slot `policy` belongs to (`scope` unless the params named another). `None` only from a
    /// service before `docs/contracts/gaps1/` "Row 7", which would ignore a `slot` param: a client
    /// sends `slot` only when this is present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Params of `power.set_policy`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SetPolicyParams {
    /// Keys to change (may be empty, e.g. to switch scope).
    pub policy: PartialPolicy,
    /// Make this scope active and change its slot (default: the active scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    /// Change this slot without switching the scope (not together with `scope`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Result of `power.set_policy`: the changed slot's full policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetPolicyResult {
    /// The policy of [`SetPolicyResult::slot`] (without `slot` in the params: the policy in
    /// effect).
    pub policy: Policy,
    /// The slot written. `None` only from a service before `docs/contracts/gaps1/` "Row 7".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// `power.override` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrideMode {
    /// Keep the display on.
    Awake,
    /// Display off now, until the next user activity.
    Sleep,
    /// Cancel.
    None,
}

/// Params of `power.override`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverrideParams {
    /// What to do.
    pub mode: OverrideMode,
    /// Seconds (≥ 1); `awake` without it lasts until cancelled; ignored for `sleep`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_s: Option<u64>,
}

/// One display transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEvent {
    /// `on` | `dim` | `off` | `ambient`.
    pub state: String,
    /// Reason.
    pub why: String,
    /// When: service wall clock, Unix ms (converted from the device's uptime).
    pub t_ms: u64,
}

/// Result of `power.history`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PowerHistory {
    /// The device's last transitions (up to 32), newest first.
    pub events: Vec<HistoryEvent>,
}

/// The policy part of a `power` notification: the policy in effect and the active scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyNote {
    /// The policy in effect.
    pub policy: Policy,
    /// The active scope.
    pub scope: Scope,
}

/// Params of a `power` notification: the part that changed — exactly one key
/// (`{"display": DisplayInfo|null}`, `{"user": UserInfo}`, `{"override": OverrideInfo|null}`), or
/// the policy part `{"policy": Policy, "scope": Scope}` (`docs/contracts/gaps1/` "Row 6": the policy
/// in effect or the active scope changed; sent last on subscribe).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerNote {
    /// The display state changed (`null`: no device any more).
    Display(Option<DisplayInfo>),
    /// The reported user state changed.
    User(UserInfo),
    /// The override changed (`null`: none).
    Override(Option<OverrideInfo>),
    /// The policy in effect or the active scope changed (two keys: `policy`, `scope`).
    #[serde(untagged)]
    Policy(PolicyNote),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notes_have_one_key_and_null_parts() {
        let n = PowerNote::Display(None);
        assert_eq!(serde_json::to_value(&n).unwrap(), json!({"display": null}));
        let n = PowerNote::Override(Some(OverrideInfo {
            mode: "sleep".into(),
            until_ms: None,
        }));
        assert_eq!(
            serde_json::to_value(&n).unwrap(),
            json!({"override": {"mode": "sleep", "until_ms": null}})
        );
        let back: PowerNote = serde_json::from_value(json!({"user": {"state": "idle", "idle_s": 3}}))
            .unwrap();
        assert_eq!(
            back,
            PowerNote::User(UserInfo {
                state: "idle".into(),
                idle_s: 3
            })
        );
    }

    #[test]
    fn partial_policy_omits_absent_keys_and_rejects_unknown() {
        let p = PartialPolicy {
            dim_level: Some(5),
            ..Default::default()
        };
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({"dim_level": 5}));
        assert!(serde_json::from_value::<PartialPolicy>(json!({"dim_levle": 5})).is_err());
        let s: SetPolicyParams =
            serde_json::from_value(json!({"policy": {}, "scope": "this_computer"})).unwrap();
        assert_eq!(s.scope, Some(Scope::ThisComputer));
        let s: SetPolicyParams =
            serde_json::from_value(json!({"policy": {"brightness": 55}, "slot": "global"})).unwrap();
        assert_eq!((s.policy.brightness, s.slot), (Some(55), Some(Scope::Global)));
        // null reads as absent here (the service sees the JSON null itself)
        let p: PartialPolicy = serde_json::from_value(json!({"brightness": null})).unwrap();
        assert_eq!(p, PartialPolicy::default());
    }

    fn policy_json(brightness: Value) -> Value {
        json!({"dim_after_s": 60, "off_after_s": 180, "dim_level": 15, "on_lock": "off",
               "wake_on_touch": true, "touch_awake_s": 30, "always_on_clock": false,
               "pixel_shift": true, "static_limit_s": 600, "brightness": brightness})
    }

    use serde_json::Value;

    #[test]
    fn policy_ignores_unknown_keys_and_always_writes_brightness() {
        // a service before the key: brightness absent → None, written back as null
        let mut old = policy_json(Value::Null);
        old.as_object_mut().unwrap().remove("brightness");
        let p: Policy = serde_json::from_value(old).unwrap();
        assert_eq!(p.brightness, None);
        assert_eq!(serde_json::to_value(&p).unwrap(), policy_json(Value::Null));
        // a later key does not break this client
        let mut newer = policy_json(json!(55));
        newer["some_future_key"] = json!(1);
        let p: Policy = serde_json::from_value(newer).unwrap();
        assert_eq!(p.brightness, Some(55));
        assert_eq!(serde_json::to_value(&p).unwrap(), policy_json(json!(55)));
    }

    #[test]
    fn slot_members_are_optional_for_older_services() {
        let get = json!({"policy": policy_json(Value::Null), "display": null,
                         "user": {"state": "active", "idle_s": 0}, "override": null,
                         "scope": "this_computer"});
        let g: PowerGet = serde_json::from_value(get.clone()).unwrap();
        assert_eq!(g.slot, None);
        assert_eq!(serde_json::to_value(&g).unwrap(), get, "no slot written when unknown");
        let mut with = get;
        with["slot"] = json!("global");
        let g: PowerGet = serde_json::from_value(with.clone()).unwrap();
        assert_eq!(g.slot, Some(Scope::Global));
        assert_eq!(serde_json::to_value(&g).unwrap(), with);
        let r: SetPolicyResult =
            serde_json::from_value(json!({"policy": policy_json(json!(70))})).unwrap();
        assert_eq!((r.slot, r.policy.brightness), (None, Some(70)));
        let p: PowerGetParams = serde_json::from_value(json!({})).unwrap();
        assert_eq!(p.slot, None);
        assert_eq!(
            serde_json::to_value(PowerGetParams {
                slot: Some(Scope::ThisComputer)
            })
            .unwrap(),
            json!({"slot": "this_computer"})
        );
    }

    #[test]
    fn the_policy_part_has_two_keys_and_the_others_still_one() {
        let v = json!({"policy": policy_json(json!(55)), "scope": "this_computer"});
        let n: PowerNote = serde_json::from_value(v.clone()).unwrap();
        let PowerNote::Policy(p) = &n else {
            panic!("{n:?}")
        };
        assert_eq!((p.policy.brightness, p.scope), (Some(55), Scope::ThisComputer));
        assert_eq!(serde_json::to_value(&n).unwrap(), v);
        for one in [
            json!({"display": null}),
            json!({"override": null}),
            json!({"user": {"state": "idle", "idle_s": 3}}),
        ] {
            let n: PowerNote = serde_json::from_value(one.clone()).unwrap();
            assert!(!matches!(n, PowerNote::Policy(_)), "{one}");
            assert_eq!(serde_json::to_value(&n).unwrap(), one);
        }
        assert!(
            serde_json::from_value::<PowerNote>(json!({"policy": 1, "scope": "global"})).is_err()
        );
    }
}
