//! power — display sleep (`docs/contracts/power/`, behaviour `docs/DESIGN-sleep.md`, IPC
//! `host/docs/ipc/power.md`).
//!
//! The computer knows whether its user is active; the device owns the display. This feature:
//!
//! * samples an [`idle::IdleSource`] (macOS / Windows; tests inject [`idle::FakeIdle`] as
//!   `Box<dyn IdleSource>` through `ServiceOptions::extensions`) and sends channel-6 USER_STATE on
//!   every change and every 30 s ([`tracker`]: debounced towards "asleep", immediate towards
//!   "active", `suspending` before the system is allowed to sleep, a fresh state after resume);
//! * keeps the policy in two slots (global, this computer) with one active scope in the `[power]`
//!   config section ([`store`]); reads and writes either slot without switching the scope
//!   (`power.get` / `power.set_policy` `slot`, gaps1 "Row 7"); after every HELLO sends POLICY_GET,
//!   then POLICY_SET (and on every change of the policy in effect), and tells a firmware without the
//!   policy key `brightness` (no `brightness` in its POLICY_GET answer) the slot's brightness with
//!   control SET `brightness` after each POLICY_SET that has one (gaps1 "Row 6"); notifies the
//!   policy in effect and the scope (`{"policy", "scope"}`) whenever either changes;
//! * owns the user's brightness (policy key `brightness`, 0–100 or null per slot): the keyboard's
//!   Brightness row is applied to the active slot through the settings-device key `brightness`
//!   ([`device_setting::BrightnessSetting`]) exactly as `power.set_policy {"policy":
//!   {"brightness"}}`;
//! * starts a refresh pass on the device (`power.refresh`, channel 6 REFRESH, gaps1 "Row 9");
//! * records in the activity history (kind `display`, gaps1 "Row 4") when the screen woke (to `on`
//!   from `off` or `ambient`) and when the screen protector took over (to `ambient` by the static
//!   watchdog);
//! * relays overrides (`awake` for a while or until cancelled, `sleep` until the next user
//!   activity), re-sends a running `awake` override after a reconnect and expires it; ends its
//!   record when it had no device session for 90 s or the computer slept 90 s or more (contract
//!   "Overrides and lost contact", S1–S3); applies the keyboard's Sleep now / Keep awake reported
//!   through the settings-device key `power.override` ([`device_setting`]) exactly as
//!   `power.override`;
//! * tracks the device's DISPLAY events, and serves `power.get`, `power.set_policy`,
//!   `power.override`, `power.history`, `power.refresh` and the `power` notification topic.
//!
//! Everything device-facing runs on the feature's own task (one sample per poll, no busy loops);
//! IPC calls change shared state and nudge it.

pub mod device_setting;
pub mod idle;
pub mod store;
pub mod tracker;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_ipc::api::power::{
    self as api, method, notify, DisplayInfo, OverrideInfo, PolicyNote, PowerNote, Scope,
    UserInfo,
};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::{LinkError, LinkInfo};
use m80_proto::chan::control::{InfoReq, Set};
use m80_proto::chan::power::{
    self as chan, DisplayEvt, HistoryReq, Override, OverrideMode, Policy, PolicyGet, RefreshReq,
    UserState, UserStateKind, BRIGHTNESS_MAX,
};
use m80_proto::msg::{ErrorCode, Message};
use m80_proto::Frame;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::error::ServiceError;
use crate::features::activity::{activity, ActivitySink, NewEntry};
use crate::features::settings_device::{self, Rejection};
use crate::feature::{
    method_not_found, notification_line, rpc_err, to_json, BoxFuture, ConfigSection, Feature,
    FeatureInit, NotifySink, RpcResult,
};
use crate::service::ServiceHandle;
use idle::{IdleSample, IdleSource, SystemEvent};
use store::{IdleSourceKind, PowerSection, Store};
use tracker::Tracker;

/// The `[power]` config section ([`store`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "power",
    validate: store::validate_section,
});

/// Input within this long after a `sleep` override does not end it (the click that asked for it).
const SLEEP_GRACE: Duration = Duration::from_secs(1);

/// The override record ends after this long without a device session (S2), and at the wake from a
/// computer sleep at least this long (S3): the device's `link` override has ended by then (no
/// contact for 90 s, `POWER_CONTACT_MS`).
pub const RECORD_WITHOUT_SESSION: Duration = Duration::from_secs(chan::HOST_LOST_S);

/// The activity kind this feature records (gaps1 "Row 4", "Activity kinds").
pub const ACTIVITY_KIND: &str = "display";
/// Its title when the display came on from `off` or `ambient`.
pub const SCREEN_WOKE: &str = "Screen woke";
/// Its title when the static watchdog put the display in `ambient`.
pub const SCREEN_PROTECTOR: &str = "Screen protector took over";
/// `power.refresh` against a firmware that answers REFRESH with ERR 1 (-32003).
pub const REFRESH_UNSUPPORTED: &str = "the keyboard's firmware cannot clear ghosting";
/// The control setting a firmware before the policy key `brightness` is told the level with.
const BRIGHTNESS_SETTING: &str = "brightness";

/// Which slot [`PowerFeature::apply_policy`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The active scope's slot (`power.set_policy` without `scope` or `slot`).
    Active,
    /// Make this scope active and write its slot (`scope`).
    Scope(Scope),
    /// Write this slot and leave the scope as it is (`slot`, gaps1 "Row 7").
    Slot(Scope),
}

/// Why [`PowerFeature::apply_policy`] changed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// A bad value, or an unknown key: the first offending key.
    Invalid(String),
    /// The configuration file could not be written.
    Save(String),
    /// The device refused the POLICY_SET (the file was put back).
    Device {
        /// Device error code.
        code: ErrorCode,
        /// Device message.
        msg: String,
    },
}

/// Builds the feature: an injected `Box<dyn IdleSource>` wins, else `[power] idle_source`
/// (`system`: [`idle::platform`], `none`: no source).
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let section: PowerSection = init.config.section("power").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[power]: using defaults");
        PowerSection::default()
    });
    let source = match init.extensions.take::<Box<dyn IdleSource>>() {
        Some(s) => Some(s),
        None => match section.idle_source {
            IdleSourceKind::System => idle::platform(),
            IdleSourceKind::None => None,
        },
    };
    let host_key = match init.config.link.host_id.trim() {
        "" => "local".to_string(),
        id => id.to_ascii_lowercase(),
    };
    Arc::new(PowerFeature::new(Store::from_section(section, host_key), source))
}

#[derive(Debug, Clone)]
struct OverrideRec {
    mode: OverrideMode,
    until: Option<Instant>,
    until_ms: Option<u64>,
    set_at: Instant,
}

impl OverrideRec {
    fn info(&self) -> OverrideInfo {
        OverrideInfo {
            mode: self.mode.as_str().into(),
            until_ms: self.until_ms,
        }
    }
}

#[derive(Debug)]
struct Shared {
    store: Store,
    display: Option<DisplayInfo>,
    user: UserInfo,
    override_rec: Option<OverrideRec>,
    /// A device with the `power` capability is linked.
    device: bool,
    /// When the last device session ended (None while one is linked): S2's clock.
    unlinked_at: Option<Instant>,
    /// The linked firmware's POLICY_GET reported no `brightness` (or failed): it is told the
    /// slot's brightness with control SET `brightness` after each POLICY_SET.
    legacy: bool,
}

#[derive(Debug)]
enum Cmd {
    Linked(Arc<LinkInfo>),
    Unlinked,
    Wake,
}

type TaskInit = (mpsc::UnboundedReceiver<Cmd>, Option<Box<dyn IdleSource>>);

/// The power feature.
pub struct PowerFeature {
    shared: Mutex<Shared>,
    notes: broadcast::Sender<PowerNote>,
    cmd_tx: mpsc::UnboundedSender<Cmd>,
    task_init: Mutex<Option<TaskInit>>,
    /// Serialises POLICY_SET (link-time push vs `power.set_policy`).
    policy_lock: tokio::sync::Mutex<()>,
    source_name: Option<&'static str>,
    /// The activity sink of the kind `display` (claimed at start; none without the activity
    /// feature).
    activity: OnceLock<Arc<dyn ActivitySink>>,
}

impl std::fmt::Debug for PowerFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PowerFeature")
            .field("source", &self.source_name)
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Service wall clock, Unix ms.
fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn threshold(p: &Policy) -> Duration {
    Duration::from_secs(u64::from(p.dim_after_s))
}

/// How long the computer slept, from the suspend notification to the wake: the wall clock keeps
/// counting through a system sleep (the monotonic clock stops on macOS); the monotonic clock covers
/// a wall clock set back meanwhile (and is the virtual clock in tests).
fn slept(suspended: (Instant, SystemTime), resumed: (Instant, SystemTime)) -> Duration {
    let mono = resumed.0.saturating_duration_since(suspended.0);
    let wall = resumed.1.duration_since(suspended.1).unwrap_or_default();
    mono.max(wall)
}

/// `power.override` params → mode and `for_s`, validated as the IPC call does (`for_s` is dropped
/// for `sleep`).
fn parse_override(p: Option<Value>) -> Result<(OverrideMode, Option<u32>), ErrorObject> {
    let obj = params_object(p)?;
    let mode = obj
        .get("mode")
        .and_then(Value::as_str)
        .and_then(OverrideMode::parse)
        .ok_or_else(|| invalid_key("mode"))?;
    let for_s = match obj.get("for_s") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .filter(|n| (1..=u64::from(u32::MAX)).contains(n))
                .ok_or_else(|| invalid_key("for_s"))? as u32,
        ),
    };
    // `for_s` is ignored for `sleep`: it ends at the next user activity.
    Ok((mode, for_s.filter(|_| mode == OverrideMode::Awake)))
}

/// A `Scope` param (`scope`, `slot`): absent or null = None; anything else but a scope →
/// `-32602` naming `key`.
fn scope_param(
    obj: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<Scope>, ErrorObject> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value::<Scope>(v.clone())
            .map(Some)
            .map_err(|_| invalid_key(key)),
    }
}

/// `-32602` naming the offending key in `data.key`.
fn invalid_key(key: &str) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, format!("invalid value for {key:?}"))
        .with_data(json!({ "key": key }))
}

fn params_object(p: Option<Value>) -> Result<serde_json::Map<String, Value>, ErrorObject> {
    match p {
        None | Some(Value::Null) => Ok(serde_json::Map::new()),
        Some(Value::Object(m)) => Ok(m),
        Some(_) => Err(ErrorObject::new(
            code::INVALID_PARAMS,
            "params must be an object",
        )),
    }
}

impl PowerFeature {
    fn new(store: Store, source: Option<Box<dyn IdleSource>>) -> PowerFeature {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (notes, _) = broadcast::channel(64);
        PowerFeature {
            shared: Mutex::new(Shared {
                store,
                display: None,
                user: UserInfo {
                    state: UserStateKind::Active.as_str().into(),
                    idle_s: 0,
                },
                override_rec: None,
                device: false,
                unlinked_at: None,
                legacy: false,
            }),
            notes,
            cmd_tx,
            source_name: source.as_ref().map(|s| s.name()),
            task_init: Mutex::new(Some((cmd_rx, source))),
            policy_lock: tokio::sync::Mutex::new(()),
            activity: OnceLock::new(),
        }
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        lock(&self.shared)
    }

    fn note(&self, n: PowerNote) {
        let _ = self.notes.send(n);
    }

    fn wake(&self) {
        let _ = self.cmd_tx.send(Cmd::Wake);
    }

    /// The policy in effect.
    pub fn policy(&self) -> Policy {
        self.shared().store.effective()
    }

    /// The name of the idle source in use (`None`: no source, the device follows its timers).
    pub fn source_name(&self) -> Option<&'static str> {
        self.source_name
    }

    /// `power.get` (the policy in effect).
    pub fn get(&self) -> api::PowerGet {
        self.get_slot(None)
    }

    /// `power.get {"slot"}`: `slot`'s policy (None: the active scope's), the rest as it is.
    pub fn get_slot(&self, slot: Option<Scope>) -> api::PowerGet {
        let s = self.shared();
        let slot = slot.unwrap_or(s.store.scope);
        api::PowerGet {
            policy: store::to_ipc(&s.store.slot(slot)),
            display: s.display.clone(),
            user: s.user.clone(),
            override_: s.override_rec.as_ref().map(OverrideRec::info),
            scope: s.store.scope,
            slot: Some(slot),
        }
    }

    /// The policy part of the `power` notification: the policy in effect and the active scope.
    fn policy_note(&self) -> PolicyNote {
        let s = self.shared();
        PolicyNote {
            policy: store::to_ipc(&s.store.effective()),
            scope: s.store.scope,
        }
    }

    /// Subscribes to `power` notifications (each part as it changes).
    pub fn subscribe_notes(&self) -> broadcast::Receiver<PowerNote> {
        self.notes.subscribe()
    }

    fn set_override(&self, rec: Option<OverrideRec>) {
        let changed = {
            let mut s = self.shared();
            let before = s.override_rec.as_ref().map(OverrideRec::info);
            s.override_rec = rec;
            let after = s.override_rec.as_ref().map(OverrideRec::info);
            (before != after).then_some(after)
        };
        if let Some(after) = changed {
            self.note(PowerNote::Override(after));
        }
    }

    fn set_display(&self, d: Option<DisplayInfo>) {
        let changed = {
            let mut s = self.shared();
            let c = s.display != d;
            s.display = d.clone();
            c
        };
        if changed {
            self.note(PowerNote::Display(d));
        }
    }

    // ---- IPC ----------------------------------------------------------------------------

    async fn set_policy(&self, h: &ServiceHandle, p: Option<Value>) -> RpcResult {
        let obj = params_object(p)?;
        let scope = scope_param(&obj, "scope")?;
        let slot = scope_param(&obj, "slot")?;
        let target = match (scope, slot) {
            (Some(_), Some(_)) => {
                return Err(ErrorObject::new(
                    code::INVALID_PARAMS,
                    "give either scope or slot, not both",
                )
                .with_data(json!({ "key": "slot" })))
            }
            (Some(s), None) => Target::Scope(s),
            (None, Some(s)) => Target::Slot(s),
            (None, None) => Target::Active,
        };
        let patch = match obj.get("policy") {
            None | Some(Value::Null) => serde_json::Map::new(),
            Some(Value::Object(m)) => m.clone(),
            Some(_) => return Err(invalid_key("policy")),
        };
        match self.apply_policy(h, target, &patch).await {
            Ok((policy, slot)) => to_json(api::SetPolicyResult {
                policy: store::to_ipc(&policy),
                slot: Some(slot),
            }),
            Err(PolicyError::Invalid(key)) => Err(invalid_key(&key)),
            Err(PolicyError::Save(e)) => Err(ServiceError::Io(e).to_rpc()),
            Err(PolicyError::Device { code: c, msg }) => Err(if c == ErrorCode::BadPayload {
                invalid_key(&msg)
            } else {
                ServiceError::Device { code: c, msg }.to_rpc()
            }),
        }
    }

    /// `power.set_policy`'s work, all-or-nothing: validates `patch` (a JSON partial policy)
    /// against the target slot, writes the `[power]` section, sends POLICY_SET when a power device
    /// is linked and the policy in effect changed (and, to a firmware without the policy key
    /// `brightness`, control SET `brightness` after it), then keeps the new slots and notifies
    /// `{"policy", "scope"}` if the policy in effect or the scope changed. Writing the inactive
    /// slot changes nothing on the device and notifies nothing. Returns the written slot's full
    /// policy and the slot.
    pub async fn apply_policy(
        &self,
        h: &ServiceHandle,
        target: Target,
        patch: &serde_json::Map<String, Value>,
    ) -> Result<(Policy, Scope), PolicyError> {
        let _g = self.policy_lock.lock().await;
        let (old, device, legacy) = {
            let s = self.shared();
            (s.store.clone(), s.device, s.legacy)
        };
        let slot = match target {
            Target::Active => old.scope,
            Target::Scope(s) | Target::Slot(s) => s,
        };
        let policy = store::parse_partial(patch, &old.slot(slot)).map_err(PolicyError::Invalid)?;
        let new = match target {
            Target::Slot(s) => old.with_slot(s, policy.clone()),
            Target::Active | Target::Scope(_) => old.with(slot, policy.clone()),
        };
        let path = PathBuf::from(h.status().service.config_path);
        let previous = store::write_section(&path, &new.section).map_err(PolicyError::Save)?;
        let effective = new.effective();
        let changed = effective != old.effective();
        if device && changed {
            match h.link().call(&effective).await {
                Ok(_) => {
                    if legacy {
                        self.legacy_brightness(h, &effective).await;
                    }
                }
                Err(LinkError::Remote { code: c, msg }) => {
                    store::restore(&path, previous);
                    return Err(PolicyError::Device { code: c, msg });
                }
                // Not delivered now: it is sent after the next HELLO like every time.
                Err(e) => tracing::info!(error = %e, "POLICY_SET deferred to the next link"),
            }
        }
        let scope = new.scope;
        self.shared().store = new;
        if changed || scope != old.scope {
            self.note(PowerNote::Policy(PolicyNote {
                policy: store::to_ipc(&effective),
                scope,
            }));
        }
        self.wake();
        Ok((policy, slot))
    }

    /// After a POLICY_SET to a firmware that has no policy key `brightness`: the policy's
    /// brightness, if it has one, with the built control setting.
    async fn legacy_brightness(&self, h: &ServiceHandle, p: &Policy) {
        let Some(b) = p.brightness else {
            return;
        };
        let set = Set {
            key: BRIGHTNESS_SETTING.into(),
            value: m80_proto::Value::from(u64::from(b)),
        };
        if let Err(e) = h.link().call(&set).await {
            tracing::warn!(error = %e, level = b, "control SET brightness failed");
        }
    }

    /// The keyboard's Brightness row (settings-device key `brightness`): exactly
    /// `power.set_policy {"policy": {"brightness": value}}` on the active scope. An integer 0–100
    /// is applied (ok also when nothing changed); anything else → `not a brightness`; the config
    /// file could not be written → `could not save`; the device refused the POLICY_SET →
    /// `refused`.
    pub async fn apply_reported_brightness(
        &self,
        h: &ServiceHandle,
        value: m80_proto::Value,
    ) -> Result<(), Rejection> {
        let rejected = |r: &str| Rejection(r.into());
        let level = value
            .as_integer()
            .filter(|n| (0..=i128::from(BRIGHTNESS_MAX)).contains(n))
            .ok_or_else(|| rejected(device_setting::NOT_A_BRIGHTNESS))?;
        tracing::info!(level = level as u64, "brightness set on the keyboard");
        let mut patch = serde_json::Map::new();
        patch.insert("brightness".into(), json!(level as u64));
        self.apply_policy(h, Target::Active, &patch)
            .await
            .map(|_| ())
            .map_err(|e| {
                tracing::info!(error = ?e, "keyboard brightness not applied");
                rejected(match e {
                    PolicyError::Invalid(_) => device_setting::NOT_A_BRIGHTNESS,
                    PolicyError::Save(_) => device_setting::COULD_NOT_SAVE,
                    PolicyError::Device { .. } => device_setting::REFUSED,
                })
            })
    }

    /// `power.refresh`: one refresh pass on the device.
    async fn refresh(&self, h: &ServiceHandle) -> RpcResult {
        let (session, info) = h.linked().map_err(rpc_err)?;
        if !info.device.has_cap(chan::CAP) {
            return Err(rpc_err(ServiceError::Unsupported("power".into())));
        }
        match session.call(&RefreshReq).await {
            Ok(_) => to_json(m80_ipc::api::Empty {}),
            Err(LinkError::Remote {
                code: ErrorCode::UnknownMethod,
                ..
            }) => Err(ErrorObject::new(code::UNSUPPORTED, REFRESH_UNSUPPORTED)),
            Err(e) => Err(rpc_err(e.into())),
        }
    }

    /// Kind `display` in the activity history: the screen woke (`on` from `off` or `ambient`), or
    /// the screen protector took over (`ambient` by the static watchdog). Dim and the other
    /// transitions are not recorded.
    fn record_display(&self, from: Option<&str>, e: &DisplayEvt) {
        let Some(sink) = self.activity.get() else {
            return;
        };
        let title = match e.state {
            chan::DisplayState::On if matches!(from, Some("off" | "ambient")) => SCREEN_WOKE,
            chan::DisplayState::Ambient if e.why == chan::why::STATIC_WATCHDOG => SCREEN_PROTECTOR,
            _ => return,
        };
        sink.record(NewEntry {
            kind: ACTIVITY_KIND,
            title: title.into(),
            detail: e.why.clone(),
            data: Some(json!({ "state": e.state.as_str(), "from": from, "why": e.why })),
        });
    }

    async fn override_call(&self, h: &ServiceHandle, p: Option<Value>) -> RpcResult {
        let (mode, for_s) = parse_override(p)?;
        self.apply_override(h, mode, for_s).await.map_err(rpc_err)?;
        to_json(m80_ipc::api::Empty {})
    }

    /// A `power.override` value reported by the keyboard (settings-device key `power.override`):
    /// exactly the IPC path — the same validation, OVERRIDE, then the record and its notification.
    /// A value `power.override` would refuse → `not supported`; an OVERRIDE the device refuses
    /// (ERR, e.g. `for_s` above 30 days; or no `power` capability) → `not accepted`; one that is not
    /// answered or not sent (timeout, link lost, not linked) → `no reply`. Nothing is recorded then.
    pub async fn apply_reported(
        &self,
        h: &ServiceHandle,
        value: m80_proto::Value,
    ) -> Result<(), Rejection> {
        let params = crate::convert::cbor_to_json(&value);
        let (mode, for_s) = parse_override(Some(params))
            .map_err(|_| Rejection(device_setting::NOT_SUPPORTED.into()))?;
        tracing::info!(mode = %mode, for_s, "override set on the keyboard");
        self.apply_override(h, mode, for_s).await.map_err(|e| {
            tracing::info!(error = %e, "keyboard override not applied");
            Rejection(
                match e {
                    ServiceError::Device { .. } | ServiceError::Unsupported(_) => {
                        device_setting::NOT_ACCEPTED
                    }
                    _ => device_setting::NO_REPLY,
                }
                .into(),
            )
        })
    }

    /// Sends OVERRIDE, then records the override and notifies (nothing is recorded if it fails).
    async fn apply_override(
        &self,
        h: &ServiceHandle,
        mode: OverrideMode,
        for_s: Option<u32>,
    ) -> Result<(), ServiceError> {
        let (session, info) = h.linked()?;
        if !info.device.has_cap(chan::CAP) {
            return Err(ServiceError::Unsupported("power".into()));
        }
        session.call(&Override { mode, for_s }).await?;
        let now = Instant::now();
        let rec = (mode != OverrideMode::None).then(|| OverrideRec {
            mode,
            until: for_s.map(|s| now + Duration::from_secs(u64::from(s))),
            until_ms: for_s.map(|s| wall_ms() + u64::from(s) * 1000),
            set_at: now,
        });
        self.set_override(rec);
        self.wake();
        Ok(())
    }

    async fn history(&self, h: &ServiceHandle) -> RpcResult {
        let (session, info) = h.linked().map_err(rpc_err)?;
        if !info.device.has_cap(chan::CAP) {
            return Err(rpc_err(ServiceError::Unsupported("power".into())));
        }
        let uptime = session
            .call(&InfoReq)
            .await
            .map_err(|e| rpc_err(e.into()))?
            .uptime_ms;
        let rsp = session
            .call(&HistoryReq)
            .await
            .map_err(|e| rpc_err(e.into()))?;
        let now = wall_ms();
        to_json(api::PowerHistory {
            events: rsp
                .events
                .into_iter()
                .map(|e| api::HistoryEvent {
                    state: e.state.as_str().into(),
                    why: e.why,
                    t_ms: now.saturating_sub(uptime.saturating_sub(e.t_ms)),
                })
                .collect(),
        })
    }

    // ---- the task -----------------------------------------------------------------------

    fn device(&self) -> bool {
        self.shared().device
    }

    /// Sends USER_STATE (when a power-capable device is linked) and restarts the heartbeat.
    async fn send(&self, h: &ServiceHandle, tr: &mut Tracker, u: UserState) {
        if !self.device() {
            return;
        }
        match h
            .link()
            .notify(chan::ID, chan::method::USER_STATE, u.encode())
            .await
        {
            Ok(()) => tr.sent(Instant::now()),
            Err(e) => tracing::debug!(error = %e, "USER_STATE not sent"),
        }
    }

    /// A new reported state: UI notification + USER_STATE.
    async fn report(&self, h: &ServiceHandle, tr: &mut Tracker, u: UserState) {
        let info = UserInfo {
            state: u.state.as_str().into(),
            idle_s: u64::from(u.idle_s),
        };
        self.shared().user = info.clone();
        self.note(PowerNote::User(info));
        tracing::debug!(state = %u.state, idle_s = u.idle_s, "user state");
        self.send(h, tr, u).await;
    }

    /// True (and the override cleared) if a `sleep` override saw user input after it began.
    fn sleep_ended_by_input(&self, now: Instant, s: &IdleSample) -> bool {
        let ended = {
            let sh = self.shared();
            match &sh.override_rec {
                Some(o) if o.mode == OverrideMode::Sleep => {
                    s.idle + SLEEP_GRACE < now.saturating_duration_since(o.set_at)
                }
                _ => false,
            }
        };
        if ended {
            self.set_override(None);
        }
        ended
    }

    async fn on_sample(
        &self,
        h: &ServiceHandle,
        tr: &mut Tracker,
        now: Instant,
        s: IdleSample,
        heartbeat: bool,
    ) {
        self.shared().user.idle_s = s.idle.as_secs();
        let woke = self.sleep_ended_by_input(now, &s);
        if woke && self.device() {
            let none = Override {
                mode: OverrideMode::None,
                for_s: None,
            };
            if let Err(e) = h.link().call(&none).await {
                tracing::debug!(error = %e, "OVERRIDE none not sent");
            }
        }
        match tr.observe(now, s) {
            Some(u) => self.report(h, tr, u).await,
            None if woke || heartbeat => {
                if let Some(u) = tr.report() {
                    self.send(h, tr, u).await;
                }
            }
            None => {}
        }
    }

    /// A new device session: POLICY_GET and POLICY_SET (and control SET `brightness` for a
    /// firmware without the policy key), the current USER_STATE, a running `awake` override, and
    /// the display state from HISTORY.
    async fn on_link(
        &self,
        h: &ServiceHandle,
        info: &LinkInfo,
        tr: &mut Tracker,
        source: &mut Option<Box<dyn IdleSource>>,
    ) {
        // Stale (the session already ended or was replaced): its own Linked command follows.
        let current = || h.linked().ok().map(|(_, i)| i.generation) == Some(info.generation);
        if !current() {
            return;
        }
        let has = info.device.has_cap(chan::CAP);
        {
            let _g = self.policy_lock.lock().await;
            // The session may have ended while a `power.set_policy` held the lock.
            if !current() {
                return;
            }
            self.shared().device = has;
            if !has {
                tracing::info!(
                    "device has no `power` capability: display sleep is the device's own"
                );
                return;
            }
            // POLICY_GET first: a firmware that knows the policy key `brightness` always reports
            // it; one that does not (or a failed POLICY_GET) is told the level with control SET.
            let legacy = match h.link().call(&PolicyGet).await {
                Ok(p) => p.brightness.is_none(),
                Err(e) => {
                    tracing::info!(error = %e, "POLICY_GET failed");
                    true
                }
            };
            if legacy {
                tracing::info!("the keyboard's firmware has no policy brightness: control SET follows POLICY_SET");
            }
            self.shared().legacy = legacy;
            let policy = self.policy();
            match h.link().call(&policy).await {
                Ok(_) => {
                    if legacy {
                        self.legacy_brightness(h, &policy).await;
                    }
                }
                Err(e) => tracing::warn!(error = %e, "POLICY_SET failed"),
            }
        }
        if let Some(src) = source.as_mut() {
            let now = Instant::now();
            let s = src.sample();
            self.shared().user.idle_s = s.idle.as_secs();
            match tr.observe(now, s) {
                Some(u) => self.report(h, tr, u).await,
                None => {
                    if let Some(u) = tr.report() {
                        self.send(h, tr, u).await;
                    }
                }
            }
        }
        self.resend_override(h).await;
        self.display_from_history(h, info).await;
    }

    async fn resend_override(&self, h: &ServiceHandle) {
        let now = Instant::now();
        let rec = self.shared().override_rec.clone();
        let Some(rec) = rec.filter(|r| r.mode == OverrideMode::Awake) else {
            return;
        };
        let for_s = match rec.until {
            None => None,
            Some(t) if t > now => Some(
                (t - now).as_secs_f64().ceil().clamp(1.0, f64::from(u32::MAX)) as u32,
            ),
            Some(_) => {
                self.set_override(None);
                return;
            }
        };
        let msg = Override {
            mode: OverrideMode::Awake,
            for_s,
        };
        if let Err(e) = h.link().call(&msg).await {
            tracing::warn!(error = %e, "OVERRIDE not re-sent");
        }
    }

    async fn display_from_history(&self, h: &ServiceHandle, info: &LinkInfo) {
        let rsp = match h.link().call(&HistoryReq).await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!(error = %e, "HISTORY failed");
                return;
            }
        };
        let Some(newest) = rsp.events.first() else {
            return;
        };
        // Device uptime → service wall clock, through the INFO taken right after HELLO.
        let linked_ms = info
            .linked_at
            .duration_since(UNIX_EPOCH)
            .map_or_else(|_| wall_ms(), |d| d.as_millis() as u64);
        let since_ms = match &info.info {
            Some(i) => linked_ms.saturating_sub(i.uptime_ms.saturating_sub(newest.t_ms)),
            None => wall_ms(),
        };
        let known = self.shared().display.is_some();
        if !known {
            self.set_display(Some(DisplayInfo {
                state: newest.state.as_str().into(),
                why: newest.why.clone(),
                since_ms,
            }));
        }
    }

    fn expire_override(&self, now: Instant) {
        let expired = self
            .shared()
            .override_rec
            .as_ref()
            .and_then(|r| r.until)
            .is_some_and(|t| t <= now);
        if expired {
            self.set_override(None);
        }
    }

    fn override_until(&self) -> Option<Instant> {
        self.shared().override_rec.as_ref().and_then(|r| r.until)
    }

    /// When the record ends for want of a device session (S2), if it will.
    fn record_without_session_until(&self) -> Option<Instant> {
        let s = self.shared();
        s.override_rec.as_ref()?;
        s.unlinked_at.map(|t| t + RECORD_WITHOUT_SESSION)
    }

    /// S2: no device session for 90 s ends the record (a session within 90 s gets S1 instead).
    fn expire_without_session(&self, now: Instant) {
        if self.record_without_session_until().is_some_and(|t| t <= now) {
            tracing::info!("override ended: no device session for 90 s");
            self.set_override(None);
        }
    }

    fn watching_input(&self) -> bool {
        matches!(&self.shared().override_rec, Some(o) if o.mode == OverrideMode::Sleep)
    }

    async fn run(
        self: Arc<Self>,
        h: ServiceHandle,
        mut cmds: mpsc::UnboundedReceiver<Cmd>,
        mut source: Option<Box<dyn IdleSource>>,
    ) {
        let shutdown = h.shutdown_token();
        let caps = source.as_ref().map(|s| s.caps()).unwrap_or_default();
        let mut events = source.as_mut().and_then(|s| s.events());
        let mut tr = Tracker::new(threshold(&self.policy()));
        if let Some(name) = self.source_name {
            tracing::info!(source = name, "power: idle source");
        } else {
            tracing::info!("power: no idle source; the device follows its own timers");
        }
        // Sample right away (the first sample is reported as is).
        let mut force = source.is_some();
        let mut next_poll: Option<Instant> = None;
        // The system's suspend notification (monotonic and wall clock), for S3 at the wake.
        let mut suspended_at: Option<(Instant, SystemTime)> = None;
        loop {
            let now = Instant::now();
            if force {
                force = false;
                if let Some(src) = source.as_mut() {
                    tr.set_threshold(threshold(&self.policy()));
                    let s = src.sample();
                    let hb = self.device() && tr.heartbeat_at().is_some_and(|t| t <= now);
                    self.on_sample(&h, &mut tr, now, s, hb).await;
                }
            }
            let now = Instant::now();
            self.expire_override(now);
            self.expire_without_session(now);
            if source.is_some() {
                next_poll = tracker::poll_after(&tr, caps, self.watching_input(), now);
            }
            let heartbeat = if self.device() { tr.heartbeat_at() } else { None };
            let wake = [
                next_poll,
                heartbeat,
                self.override_until(),
                self.record_without_session_until(),
            ]
            .into_iter()
            .flatten()
            .min();
            tokio::select! {
                _ = shutdown.cancelled() => break,
                c = cmds.recv() => match c {
                    None => break,
                    Some(Cmd::Linked(info)) => {
                        // Device round trips (retries against a silent device take seconds):
                        // shutdown does not wait for them.
                        tokio::select! {
                            _ = shutdown.cancelled() => break,
                            _ = self.on_link(&h, &info, &mut tr, &mut source) => {}
                        }
                    }
                    Some(Cmd::Unlinked) => {
                        self.shared().device = false;
                        tr.unsent();
                    }
                    Some(Cmd::Wake) => {
                        let t = threshold(&self.policy());
                        if t != tr.threshold() {
                            tr.set_threshold(t);
                            force = true;
                        }
                        // A new sleep override watches for input from now on.
                        if self.watching_input() {
                            force = true;
                        }
                    }
                },
                e = next_event(&mut events) => match e {
                    Some(SystemEvent::Suspending(ack)) => {
                        suspended_at = Some((Instant::now(), SystemTime::now()));
                        let u = tr.suspend(Instant::now());
                        tracing::info!("system suspending");
                        self.report(&h, &mut tr, u).await;
                        ack.ack();
                    }
                    Some(SystemEvent::Resumed) => {
                        let slept = suspended_at
                            .take()
                            .map(|at| slept(at, (Instant::now(), SystemTime::now())));
                        tracing::info!(slept_s = slept.map(|d| d.as_secs()), "system resumed");
                        // S3: after a sleep of 90 s or more the device has ended its `link`
                        // override (no contact), so the record ends too.
                        let long = slept.is_some_and(|d| d >= RECORD_WITHOUT_SESSION);
                        if long && self.shared().override_rec.is_some() {
                            tracing::info!("override ended: the computer slept 90 s or more");
                            self.set_override(None);
                        }
                        if let Some(src) = source.as_mut() {
                            let now = Instant::now();
                            let s = src.sample();
                            self.shared().user.idle_s = s.idle.as_secs();
                            let u = tr.resume(now, s);
                            self.report(&h, &mut tr, u).await;
                        }
                        // S3, a shorter sleep: the record stays; a running `awake` is re-sent.
                        if slept.is_some() && !long && self.device() {
                            self.resend_override(&h).await;
                        }
                    }
                    Some(SystemEvent::Changed) => force = true,
                    None => events = None,
                },
                _ = sleep_until(wake) => {
                    let now = Instant::now();
                    if next_poll.is_some_and(|t| t <= now)
                        || heartbeat.is_some_and(|t| t <= now)
                    {
                        force = true;
                    }
                }
            }
        }
    }
}

async fn next_event(
    events: &mut Option<mpsc::UnboundedReceiver<SystemEvent>>,
) -> Option<SystemEvent> {
    match events {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn sleep_until(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t).await,
        None => std::future::pending().await,
    }
}

impl Feature for PowerFeature {
    fn name(&self) -> &'static str {
        "power"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        // Sleep now / Keep awake and Brightness on the keyboard (an Err is logged by `register`).
        if let Some(reg) = settings_device::device_settings(&h) {
            let _ = reg.register(Arc::new(device_setting::OverrideSetting));
            let _ = reg.register(Arc::new(device_setting::BrightnessSetting));
        }
        if let Some(log) = activity(&h) {
            match log.register("power", &[ACTIVITY_KIND]) {
                Ok(sink) => {
                    let _ = self.activity.set(sink);
                }
                Err(e) => tracing::warn!(
                    error = %e,
                    "power: display changes are not recorded in the activity history"
                ),
            }
        }
        let (cmds, source) = lock(&self.task_init).take()?;
        Some(tokio::spawn(self.run(h, cmds, source)))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        if info.device.has_cap(chan::CAP) {
            // A session within 90 s: S1 (the task re-sends a running `awake`), not S2.
            self.shared().unlinked_at = None;
        }
        let _ = self.cmd_tx.send(Cmd::Linked(info.clone()));
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        {
            let mut s = self.shared();
            s.device = false;
            s.unlinked_at.get_or_insert_with(Instant::now);
        }
        self.set_display(None);
        // A sleep override belongs to the session it was set in (a reconnect is activity).
        if self.watching_input() {
            self.set_override(None);
        }
        let _ = self.cmd_tx.send(Cmd::Unlinked);
    }

    fn on_event(&self, _h: &ServiceHandle, f: &Frame) {
        if f.chan != chan::ID || f.method != chan::method::DISPLAY {
            return;
        }
        let e = match DisplayEvt::decode(&f.payload) {
            Ok(e) => e,
            Err(err) => {
                tracing::warn!(error = %err, "bad DISPLAY event");
                return;
            }
        };
        tracing::debug!(state = %e.state, why = %e.why, "display");
        let from = self.shared().display.as_ref().map(|d| d.state.clone());
        self.record_display(from.as_deref(), &e);
        // The device ended a sleep override (touch, activity): the display is visible again.
        let visible = matches!(e.state, chan::DisplayState::On | chan::DisplayState::Dim);
        if visible && self.watching_input() {
            self.set_override(None);
        }
        self.set_display(Some(DisplayInfo {
            state: e.state.as_str().into(),
            why: e.why,
            since_ms: wall_ms(),
        }));
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::POWER_GET,
            method::POWER_SET_POLICY,
            method::POWER_OVERRIDE,
            method::POWER_HISTORY,
            method::POWER_REFRESH,
        ]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::POWER_GET => {
                    // Params other than an object are ignored, as before `slot`.
                    let slot = match &p {
                        Some(Value::Object(m)) => scope_param(m, "slot")?,
                        _ => None,
                    };
                    to_json(self.get_slot(slot))
                }
                method::POWER_SET_POLICY => self.set_policy(h, p).await,
                method::POWER_OVERRIDE => self.override_call(h, p).await,
                method::POWER_HISTORY => self.history(h).await,
                method::POWER_REFRESH => self.refresh(h).await,
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        // Subscribe first so nothing between the snapshot and the stream is lost.
        let rx = self.notes.subscribe();
        let g = self.get();
        for n in [
            PowerNote::Display(g.display),
            PowerNote::User(g.user),
            PowerNote::Override(g.override_),
            // last (gaps1 "Row 6")
            PowerNote::Policy(self.policy_note()),
        ] {
            let _ = out.try_send(notification_line(notify::POWER, n));
        }
        Some(crate::feature::forward(rx, notify::POWER, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn slept_counts_the_wall_clock_through_a_system_sleep() {
        let s = Duration::from_secs;
        let mono = Instant::now();
        let wall = SystemTime::UNIX_EPOCH + s(1_800_000_000);
        let at = (mono, wall);
        // macOS: the monotonic clock stood still while the computer slept for 2 minutes.
        assert_eq!(slept(at, (mono + s(1), wall + s(121))), s(121));
        // The wall clock was set back meanwhile: the monotonic time still counts.
        assert_eq!(slept(at, (mono + s(95), wall - s(3600))), s(95));
        assert!(slept(at, (mono, wall + s(89))) < RECORD_WITHOUT_SESSION);
        assert!(slept(at, (mono, wall + s(90))) >= RECORD_WITHOUT_SESSION);
    }

    #[test]
    fn parse_override_is_the_ipc_validation() {
        use OverrideMode::{Awake, None as Cancel, Sleep};
        let ok = |v: Value| parse_override(Some(v)).unwrap();
        assert_eq!(ok(json!({"mode": "awake"})), (Awake, None));
        assert_eq!(ok(json!({"mode": "awake", "for_s": 3600})), (Awake, Some(3600)));
        assert_eq!(ok(json!({"mode": "sleep", "for_s": 5})), (Sleep, None));
        assert_eq!(ok(json!({"mode": "none", "x": 1})), (Cancel, None));
        for (v, key) in [
            (json!({}), "mode"),
            (json!({"mode": "nap"}), "mode"),
            (json!({"mode": "awake", "for_s": 0}), "for_s"),
            (json!({"mode": "awake", "for_s": 4_294_967_296u64}), "for_s"),
        ] {
            let e = parse_override(Some(v.clone())).unwrap_err();
            assert_eq!(e.data.unwrap()["key"], key, "{v}");
        }
        assert!(parse_override(Some(json!("awake"))).is_err());
    }
}
