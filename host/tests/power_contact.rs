//! power — "Overrides and lost contact" (`docs/contracts/power/README.md`, wave-2 amendment): the
//! parity scenarios of the service and simulator side (lane power-host2).
//!
//! * **Device runs** (P1–P5, P11): m80-sim driven by a bare host session — the test is the host, as
//!   power-fw2's emulator runs drive m80fw. `policy_default`.
//! * **Service runs** (P4, P6–P10): m80d against m80-sim with a fake idle source.
//!
//! Paused Tokio time throughout: every 90 s rule runs on the virtual clock.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::power::{OverrideInfo, PowerGet, PowerNote};
use m80_link::{Connector, FnConnector, IncomingRequest, Session, SessionConfig, SessionHandle};
use m80_proto::chan::control::{Hello, Ping};
use m80_proto::chan::power::{
    method, DisplayState, Override, OverrideMode, UserState, UserStateKind,
};
use m80_proto::msg::{Bytes, ErrorCode, Message};
use m80_proto::Value;
use m80_sim::chan::power::{self as simpower, PowerState};
use m80_sim::{Faults, Sim, SimConfig, SimState};
use m80d::config::Config;
use m80d::features::power::device_setting::{self, OverrideSetting};
use m80d::features::power::idle::{FakeIdle, IdleSource, SourceCaps};
use m80d::features::power::PowerFeature;
use m80d::features::settings_device::{self, DeviceSettingHandler, Rejection};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister};
use serde_json::{json, Value as Json};
use tempfile::TempDir;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{sleep, sleep_until, timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;
const MS: fn(u64) -> Duration = Duration::from_millis;

use DisplayState::{Dim, Off, On};
use OverrideMode::{Awake, Sleep};

// ---------------------------------------------------------------------------------------------
// shared

fn ps(s: &SimState) -> &PowerState {
    s.ext_ref::<PowerState>().expect("power state")
}

fn with_ps<R>(sim: &Sim, f: impl FnOnce(&PowerState) -> R) -> R {
    sim.with(|s| f(ps(s)))
}

fn display(sim: &Sim) -> (DisplayState, String) {
    simpower::display(sim)
}

fn shown(state: DisplayState, why: &str) -> (DisplayState, String) {
    (state, why.to_string())
}

/// The sim's override: (awake?, origin).
fn ovr(sim: &Sim) -> Option<(bool, &'static str)> {
    with_ps(sim, |p| {
        p.override_mode.map(|o| {
            (
                matches!(o, simpower::ActiveOverride::Awake { .. }),
                p.ovr_origin().unwrap(),
            )
        })
    })
}

async fn until(sim: &Sim, what: &str, pred: impl Fn(&SimState) -> bool) {
    timeout(S(3600), sim.wait_until(pred))
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for: {what}"));
}

// ---------------------------------------------------------------------------------------------
// device runs: the test is the host

struct Device {
    sim: Sim,
    _dir: TempDir,
}

impl Device {
    fn new() -> Device {
        let dir = tempfile::tempdir().unwrap();
        let sim = Sim::new(SimConfig::new(dir.path())).unwrap();
        Device { sim, _dir: dir }
    }

    /// A new host connection (closes the previous one, like a serial port).
    fn attach(&self) -> SessionHandle {
        let (a, b) = tokio::io::duplex(1 << 16);
        self.sim.attach(b);
        let (in_tx, mut in_rx) = mpsc::channel::<IncomingRequest>(4);
        let (ev_tx, _) = broadcast::channel(16);
        tokio::spawn(async move {
            while let Some(r) = in_rx.recv().await {
                r.error(ErrorCode::UnknownMethod, "test host").await;
            }
        });
        Session::spawn(a, SessionConfig::default(), in_tx, ev_tx)
    }

    async fn hello(&self, host: &SessionHandle, host_id: u8) {
        let n = self.sim.with(|s| s.hellos.len());
        host.call(&Hello {
            proto: 1,
            host: "test".into(),
            host_ver: "0".into(),
            max_frame: 4096,
            host_id: Some(Bytes(vec![host_id; 16])),
            ..Hello::default()
        })
        .await
        .unwrap();
        until(&self.sim, "HELLO", |s| s.hellos.len() == n + 1).await;
    }

    async fn user_state(&self, host: &SessionHandle, state: UserStateKind, idle_s: u32) {
        let n = with_ps(&self.sim, |p| p.user_states.len());
        host.notify(6, method::USER_STATE, UserState { state, idle_s }.encode())
            .await
            .unwrap();
        until(&self.sim, "USER_STATE", |s| {
            ps(s).user_states.len() == n + 1
        })
        .await;
    }

    /// The last contact, as the device saw it.
    fn contact(&self) -> Instant {
        with_ps(&self.sim, |p| p.last_host_frame.expect("contact"))
    }

    fn contact_ms(&self) -> Option<u64> {
        with_ps(&self.sim, |p| p.contact_ms(Instant::now()))
    }
}

/// PING every 10 s (a live service's keepalive) until `end`.
async fn pings_until(host: &SessionHandle, end: Instant) {
    loop {
        let next = Instant::now() + S(10);
        if next > end {
            sleep_until(end).await;
            return;
        }
        sleep_until(next).await;
        host.call(&Ping(None)).await.unwrap();
    }
}

fn awake(for_s: Option<u32>) -> Override {
    Override { mode: Awake, for_s }
}

/// P1: `awake` without `for_s`, then only PING every 10 s for 5 min: the override holds and the
/// display stays ON, although the host's user state lapsed after 90 s (D2, D6).
#[tokio::test(start_paused = true)]
async fn p1_awake_holds_while_only_pings_arrive() {
    let d = Device::new();
    let host = d.attach();
    d.hello(&host, 1).await;
    d.user_state(&host, UserStateKind::DisplayOff, 0).await;
    assert_eq!(display(&d.sim), shown(Off, "host_display_off"));
    host.call(&awake(None)).await.unwrap();
    assert_eq!(display(&d.sim), shown(On, "override"));
    let t0 = d.contact();
    for i in 1..=30u64 {
        pings_until(&host, t0 + S(10 * i) + MS(1)).await;
        let ctx = format!("{} s", 10 * i);
        assert_eq!(ovr(&d.sim), Some((true, "link")), "{ctx}");
        assert_eq!(display(&d.sim), shown(On, "override"), "{ctx}");
        assert!(d.contact_ms().unwrap() <= 10_001, "{ctx}");
        let user = with_ps(&d.sim, |p| p.host_state);
        match 10 * i {
            s if s < 90 => assert_eq!(user, Some(UserStateKind::DisplayOff), "{ctx}"),
            s if s > 90 => assert_eq!(user, None, "the user state lapsed: {ctx}"),
            _ => {}
        }
    }
    assert!(!with_ps(&d.sim, |p| p.host_lost));
}

/// P1 with answers only (D2 "any valid frame from the host"): `awake` without `for_s`, then the
/// host sends nothing but its answers to the device's own requests — a CHANGED every 10 s, answered
/// ERR 1 by this host — for 5 min: the override holds, as on m80fw (which counts every valid frame,
/// RSP and ERR included); 90 s after the last answer it has ended.
#[tokio::test(start_paused = true)]
async fn p1_answers_to_the_devices_own_requests_are_contact() {
    let d = Device::new();
    let host = d.attach();
    d.hello(&host, 1).await;
    d.user_state(&host, UserStateKind::DisplayOff, 0).await;
    host.call(&awake(None)).await.unwrap();
    assert_eq!(display(&d.sim), shown(On, "override"));
    let payload = changed_value_bytes("settings_device_changed_brightness_req");
    let t0 = d.contact();
    for i in 1..=30u64 {
        sleep_until(t0 + S(10 * i)).await;
        let n = d.sim.with(|s| s.answers);
        let r = d.sim.request_raw(0, 8, payload.clone()).await;
        assert!(
            matches!(
                r,
                Err(m80_link::LinkError::Remote {
                    code: ErrorCode::UnknownMethod,
                    ..
                })
            ),
            "{r:?}"
        );
        assert_eq!(
            d.sim.with(|s| s.answers),
            n + 1,
            "the ERR counted as an answer"
        );
        sleep(MS(1)).await; // the device's timer task takes it in
        let ctx = format!("{} s", 10 * i);
        assert_eq!(ovr(&d.sim), Some((true, "link")), "{ctx}");
        assert_eq!(display(&d.sim), shown(On, "override"), "{ctx}");
        assert!(
            d.contact_ms().unwrap() <= 2,
            "{ctx}: the answer was contact"
        );
    }
    let last = d.contact();
    sleep_until(last + S(89)).await;
    assert_eq!(
        ovr(&d.sim),
        Some((true, "link")),
        "89 s after the last answer"
    );
    until(&d.sim, "the override ended", |s| {
        ps(s).override_mode.is_none()
    })
    .await;
    assert_eq!(Instant::now() - last, S(90));
}

/// P2: `awake` without `for_s`, then no frame at all: ON with `why` `override` at 89 s; the override
/// has ended at 90 s; DIM at 90 + 120 s with `why` `host_lost`; OFF at 90 + 300 s.
#[tokio::test(start_paused = true)]
async fn p2_awake_ends_90_s_after_the_last_frame() {
    let d = Device::new();
    let host = d.attach();
    d.hello(&host, 1).await;
    d.user_state(&host, UserStateKind::DisplayOff, 0).await;
    host.call(&awake(None)).await.unwrap();
    let t0 = d.contact();
    sleep_until(t0 + S(89)).await;
    assert_eq!(display(&d.sim), shown(On, "override"));
    assert_eq!(ovr(&d.sim), Some((true, "link")));
    assert_eq!(d.contact_ms(), Some(89_000));
    sleep_until(t0 + S(90) + MS(1)).await;
    assert_eq!(ovr(&d.sim), None, "ended at 90 s");
    assert!(with_ps(&d.sim, |p| p.host_lost));
    assert_eq!(
        display(&d.sim),
        shown(On, "override"),
        "no transition at the end"
    );
    sleep_until(t0 + S(210) - MS(1)).await;
    assert_eq!(display(&d.sim).0, On);
    sleep_until(t0 + S(210) + MS(1)).await;
    assert_eq!(display(&d.sim), shown(Dim, "host_lost"));
    sleep_until(t0 + S(390) - MS(1)).await;
    assert_eq!(display(&d.sim).0, Dim);
    sleep_until(t0 + S(390) + MS(1)).await;
    assert_eq!(display(&d.sim).0, Off);
    let at: Vec<Duration> = with_ps(&d.sim, |p| {
        p.transitions
            .iter()
            .rev()
            .take(2)
            .map(|r| r.at - t0)
            .collect()
    });
    assert_eq!(at, [S(390), S(210)]);
}

/// P3: `sleep`, then no frame at all: the override ends at 90 s and the display stays OFF; a touch
/// wakes it as usual.
#[tokio::test(start_paused = true)]
async fn p3_sleep_ends_90_s_after_the_last_frame_and_the_display_stays_off() {
    let d = Device::new();
    let host = d.attach();
    d.hello(&host, 1).await;
    d.user_state(&host, UserStateKind::Active, 0).await;
    host.call(&Override {
        mode: Sleep,
        for_s: None,
    })
    .await
    .unwrap();
    assert_eq!(display(&d.sim), shown(Off, "override"));
    let t0 = d.contact();
    let transitions = with_ps(&d.sim, |p| p.transitions.len());
    sleep_until(t0 + S(89)).await;
    assert_eq!(ovr(&d.sim), Some((false, "link")));
    sleep_until(t0 + S(90) + MS(1)).await;
    assert_eq!(ovr(&d.sim), None, "ended at 90 s");
    // The timers alone would say ON (the last input was 90 s ago): ending never brightens.
    sleep_until(t0 + S(400)).await;
    assert_eq!(display(&d.sim), shown(Off, "override"));
    assert_eq!(with_ps(&d.sim, |p| p.transitions.len()), transitions);
    let t = simpower::touch(&d.sim);
    assert!(t.woke && !t.delivered);
    assert_eq!(display(&d.sim), shown(On, "touch"));
}

/// P4, device run: `awake` for 3600 s, then a HELLO (same `host_id`; and another computer) with
/// nothing re-sent: the override has ended and the display stays ON until DIM 120 s after the
/// HELLO.
#[tokio::test(start_paused = true)]
async fn p4_device_run_a_hello_ends_the_override() {
    for other_computer in [false, true] {
        let d = Device::new();
        let host = d.attach();
        d.hello(&host, 1).await;
        d.user_state(&host, UserStateKind::DisplayOff, 0).await;
        host.call(&awake(Some(3600))).await.unwrap();
        assert_eq!(display(&d.sim), shown(On, "override"));
        pings_until(&host, Instant::now() + S(100)).await;
        assert_eq!(ovr(&d.sim), Some((true, "link")));
        let host = if other_computer {
            let h2 = d.attach();
            d.hello(&h2, 2).await;
            h2
        } else {
            d.hello(&host, 1).await;
            host
        };
        let th = Instant::now();
        let ctx = format!("other computer: {other_computer}");
        assert_eq!(ovr(&d.sim), None, "{ctx}");
        assert_eq!(with_ps(&d.sim, |p| p.host_state), None, "{ctx}");
        assert_eq!(display(&d.sim), shown(On, "override"), "{ctx}");
        pings_until(&host, th + S(120) - MS(1)).await;
        assert_eq!(display(&d.sim).0, On, "{ctx}");
        sleep_until(th + S(120) + MS(1)).await;
        assert_eq!(display(&d.sim), shown(Dim, "timer"), "{ctx}");
    }
}

/// P5: a `keyboard` `awake` with no link holds through 5 min without any frame; ends at the next
/// HELLO; ends at its 3600 s. P11: `ovr_origin` / `contact_ms` (sim state).
#[tokio::test(start_paused = true)]
async fn p5_keyboard_awake_holds_without_a_link_and_ends_at_hello_or_its_end() {
    let d = Device::new();
    simpower::start(&d.sim);
    sleep(S(300) + MS(1)).await;
    assert_eq!(display(&d.sim), shown(Off, "timer"), "local timers");
    simpower::keyboard_override(&d.sim, Awake, Some(3600));
    assert_eq!(display(&d.sim), shown(On, "override"));
    assert_eq!(ovr(&d.sim), Some((true, "keyboard")));
    assert_eq!(d.contact_ms(), None, "no host frame since boot");
    sleep(S(300)).await;
    assert_eq!(ovr(&d.sim), Some((true, "keyboard")));
    assert_eq!(display(&d.sim), shown(On, "override"));
    // ends at the next HELLO
    let host = d.attach();
    d.hello(&host, 1).await;
    assert_eq!(ovr(&d.sim), None);
    assert_eq!(d.contact_ms(), Some(0));
    assert_eq!(display(&d.sim).0, On);
    // ends at its 3600 s (the link went quiet meanwhile: no effect on a keyboard override)
    simpower::keyboard_override(&d.sim, Awake, Some(3600));
    let tk = Instant::now();
    sleep_until(tk + S(3600) - MS(1)).await;
    assert!(with_ps(&d.sim, |p| p.host_lost));
    assert_eq!(ovr(&d.sim), Some((true, "keyboard")));
    sleep_until(tk + S(3600) + MS(1)).await;
    assert_eq!(ovr(&d.sim), None);
    assert_eq!(display(&d.sim).0, On, "activity until its end");
    sleep_until(tk + S(3720) + MS(1)).await;
    assert_eq!(display(&d.sim).0, Dim);
    // The keyboard's requests are recorded apart from the link's OVERRIDEs.
    assert_eq!(
        with_ps(&d.sim, |p| (p.keyboard_overrides.len(), p.overrides.len())),
        (2, 0)
    );
}

// ---------------------------------------------------------------------------------------------
// service runs: m80d against m80-sim

const POLLED: SourceCaps = SourceCaps {
    suspend_events: true,
    display_events: false,
    lock_events: false,
};

struct T {
    t: Harness,
    fake: FakeIdle,
    cfg_dir: TempDir,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.toml")
}

fn config_dir(text: &str) -> TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(config_path(d.path()), text).unwrap();
    d
}

/// A service for `sim` through `connector`, with a fake idle source and the config in `cfg_dir`.
fn service(sim: &Sim, connector: Arc<dyn Connector>, cfg_dir: TempDir) -> T {
    let path = config_path(cfg_dir.path());
    let store = tempfile::tempdir().unwrap();
    let mut config = Config::load(&path).unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let (fake, source) = FakeIdle::new(POLLED);
    let mut extensions = Extensions::default();
    extensions.insert::<Box<dyn IdleSource>>(source);
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config,
            config_path: path,
            connector,
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions,
        },
        &private,
    );
    let h = service.handle();
    T {
        t: Harness {
            sim: sim.clone(),
            service: Some(service),
            h,
            sd: tempfile::tempdir().unwrap(),
            store,
            private,
        },
        fake,
        cfg_dir,
    }
}

/// Sim + service (default config).
fn start() -> (T, TempDir) {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    (service(&sim, sim.connector(), config_dir("")), sd)
}

fn feature(t: &T) -> &PowerFeature {
    t.h.feature::<PowerFeature>().unwrap()
}

async fn call(t: &T, method: &str, params: Json) -> Json {
    m80d::ipc::dispatch(&t.h, method, Some(params))
        .await
        .unwrap_or_else(|e| panic!("{method}: {e:?}"))
}

async fn get(t: &T) -> PowerGet {
    serde_json::from_value(call(t, "power.get", json!({})).await).unwrap()
}

/// Linked (generation `generation`) and the device has had a USER_STATE of this session (its HELLO
/// dropped the previous host's user state, D6).
async fn linked(t: &T, generation: u64) {
    t.linked(generation).await;
    t.sim_until("USER_STATE of the session", |s| ps(s).host_state.is_some())
        .await;
}

async fn unlinked(t: &T) -> Instant {
    let mut rx = t.h.watch_link();
    timeout(S(60), rx.wait_for(|s| s.linked().is_none()))
        .await
        .expect("unlinked")
        .unwrap();
    Instant::now()
}

async fn next_note(
    rx: &mut broadcast::Receiver<PowerNote>,
    pred: impl Fn(&PowerNote) -> bool,
) -> PowerNote {
    timeout(S(3600), async {
        loop {
            let n = rx.recv().await.expect("notes");
            if pred(&n) {
                return n;
            }
        }
    })
    .await
    .expect("notification")
}

fn is_override_null(n: &PowerNote) -> bool {
    matches!(n, PowerNote::Override(None))
}

fn sim_overrides(t: &T) -> Vec<(OverrideMode, Option<u32>)> {
    t.sim.with(|s| {
        ps(s)
            .overrides
            .iter()
            .map(|o| (o.msg.mode, o.msg.for_s))
            .collect()
    })
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// The `value` of a settings-device CHANGED request vector (`fixtures/vectors.json`).
/// The payload of a CHANGED request vector (settings-device fixtures).
fn changed_value_bytes(name: &str) -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/settings-device/fixtures/vectors.json");
    let v: Json = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let vec = v
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("vector {name}"));
    m80_proto::from_hex(vec["payload_hex"].as_str().unwrap()).unwrap()
}

fn changed_value(name: &str) -> Value {
    let payload = changed_value_bytes(name);
    let report = Value::decode(&payload).unwrap();
    assert_eq!(
        report.get("key").and_then(Value::as_text),
        Some(device_setting::KEY)
    );
    report.get("value").cloned().unwrap()
}

fn cbor(j: Json) -> Value {
    m80d::convert::json_to_cbor(&j).unwrap()
}

/// P4, service run: `awake` for 3600 s, then a HELLO: S1 re-sends `{"mode": "awake", "for_s":
/// <left>}` after the handshake, the display stays ON with `why` `override`, and `power.get` keeps
/// the same `until_ms`.
#[tokio::test(start_paused = true)]
async fn p4_service_run_resends_the_awake_after_the_handshake() {
    let (t, _sd) = start();
    linked(&t, 1).await;
    t.fake.set_idle(S(1000));
    t.sim_until("dark", |s| ps(s).display != On).await;
    call(
        &t,
        "power.override",
        json!({"mode": "awake", "for_s": 3600}),
    )
    .await;
    t.sim_until("on by override", |s| ps(s).display == On).await;
    assert_eq!(display(&t.sim), shown(On, "override"));
    let until_ms = get(&t).await.override_.unwrap().until_ms;
    let transitions = t.sim.with(|s| ps(s).transitions.len());
    sleep(S(100)).await;
    let n = sim_overrides(&t).len();
    t.sim.drop_connection(); // the same computer reconnects: a new HELLO
    linked(&t, 2).await;
    t.sim_until("re-sent", |s| ps(s).overrides.len() == n + 1)
        .await;
    let (mode, left) = *sim_overrides(&t).last().unwrap();
    assert_eq!(mode, Awake);
    assert!((3495..=3500).contains(&left.unwrap()), "{left:?}");
    assert_eq!(ovr(&t.sim), Some((true, "link")));
    assert_eq!(display(&t.sim), shown(On, "override"));
    assert_eq!(
        t.sim.with(|s| ps(s).transitions.len()),
        transitions,
        "the display never left ON"
    );
    assert_eq!(get(&t).await.override_.unwrap().until_ms, until_ms);
    t.t.shutdown().await;
}

/// The handler is registered at start, through `settings_device::device_settings(h)`.
#[tokio::test(start_paused = true)]
async fn power_override_handler_is_registered_at_start() {
    let (t, _sd) = start();
    let reg = settings_device::device_settings(&t.h).expect("settings_device feature");
    assert!(reg.keys().contains(&"power.override"), "{:?}", reg.keys());
    assert_eq!(OverrideSetting.key(), "power.override");
    t.t.shutdown().await;
}

/// P6, service run: a `keyboard` `awake` with a computer attached — the `power.override` handler's
/// `apply`, called with the vector's value, sends OVERRIDE `awake` (the device's override becomes
/// a `link` one) and records it; then P2 holds (the computer goes away: the device ends it 90 s
/// after the last frame, the service's record 90 s after the session ended, S2).
#[tokio::test(start_paused = true)]
async fn p6_keyboard_awake_applied_like_power_override() {
    let (t, _sd) = start();
    let mut notes = feature(&t).subscribe_notes();
    linked(&t, 1).await;
    simpower::keyboard_override(&t.sim, Awake, Some(3600));
    assert_eq!(ovr(&t.sim), Some((true, "keyboard")));
    let value = changed_value("settings_device_changed_awake_req");
    let wall = wall_ms();
    OverrideSetting.apply(&t.h, value).await.unwrap();
    assert_eq!(*sim_overrides(&t).last().unwrap(), (Awake, Some(3600)));
    assert_eq!(
        ovr(&t.sim),
        Some((true, "link")),
        "OVERRIDE replaced the keyboard's"
    );
    let n = next_note(&mut notes, |n| matches!(n, PowerNote::Override(Some(_)))).await;
    let PowerNote::Override(Some(o)) = n else {
        unreachable!()
    };
    assert_eq!(o.mode, "awake");
    assert!(o.until_ms.unwrap().abs_diff(wall + 3_600_000) < 5_000);
    assert_eq!(get(&t).await.override_, Some(o));

    // P2 holds: the computer goes away.
    t.sim.set_online(false);
    let gone = unlinked(&t).await;
    t.sim_until("the device ended it", |s| ps(s).override_mode.is_none())
        .await;
    let device_end = Instant::now() - gone;
    assert!(device_end > S(75) && device_end <= S(90), "{device_end:?}");
    next_note(&mut notes, is_override_null).await;
    let record_end = Instant::now() - gone;
    assert!(record_end >= S(90) && record_end < S(91), "{record_end:?}");
    assert!(get(&t).await.override_.is_none());
    t.t.shutdown().await;
}

/// The handler applies the keyboard's report exactly as `power.override`: what the IPC refuses is
/// `not supported`, an OVERRIDE the device refuses is `not accepted`, one that gets no answer (or is
/// not sent) is `no reply` — nothing is recorded then. `sleep` and `none` from the vectors.
#[tokio::test(start_paused = true)]
async fn p6_power_override_handler_rejects_what_the_ipc_path_rejects() {
    let (t, _sd) = start();
    linked(&t, 1).await;
    let h = OverrideSetting;
    let not = || Err(Rejection(device_setting::NOT_SUPPORTED.into()));
    for v in [
        cbor(json!({"mode": "nap"})),
        cbor(json!({"for_s": 60})),
        cbor(json!({"mode": "awake", "for_s": 0})),
        cbor(json!({"mode": "awake", "for_s": -1})),
        cbor(json!({"mode": "awake", "for_s": 1.5})),
        cbor(json!({"mode": "awake", "for_s": "1h"})),
        cbor(json!({"mode": "awake", "for_s": 4_294_967_296u64})),
        cbor(json!({"mode": "awake", "for_s": {"$bytes": "0e10"}})),
        cbor(json!("awake")),
        cbor(json!(["awake"])),
        Value::Null,
    ] {
        assert_eq!(h.apply(&t.h, v.clone()).await, not(), "{v:?}");
    }
    assert!(sim_overrides(&t).is_empty(), "nothing sent");
    assert!(get(&t).await.override_.is_none());
    // Extra keys are ignored, as by the IPC call; `for_s` is dropped for `sleep`.
    h.apply(&t.h, cbor(json!({"mode": "sleep", "for_s": 5, "x": 1})))
        .await
        .unwrap();
    assert_eq!(*sim_overrides(&t).last().unwrap(), (Sleep, None));

    // The device refuses `for_s` above 30 days (ERR 2): not accepted, nothing recorded.
    call(&t, "power.override", json!({"mode": "none"})).await;
    let refused = h
        .apply(
            &t.h,
            cbor(json!({"mode": "awake", "for_s": 30 * 86_400 + 1})),
        )
        .await;
    assert_eq!(refused, Err(Rejection(device_setting::NOT_ACCEPTED.into())));
    assert!(get(&t).await.override_.is_none());
    assert_eq!(ovr(&t.sim), None);
    // ... exactly 30 days is fine.
    h.apply(&t.h, cbor(json!({"mode": "awake", "for_s": 30 * 86_400})))
        .await
        .unwrap();
    assert!(get(&t).await.override_.is_some());

    // The vectors' `sleep` and `none`.
    h.apply(&t.h, changed_value("settings_device_changed_sleep_req"))
        .await
        .unwrap();
    assert_eq!(
        get(&t).await.override_,
        Some(OverrideInfo {
            mode: "sleep".into(),
            until_ms: None
        })
    );
    t.sim_until("off", |s| ps(s).display == Off).await;
    let none = m80d::convert::json_to_cbor(&json!({"mode": "none"})).unwrap();
    h.apply(&t.h, none).await.unwrap();
    assert!(get(&t).await.override_.is_none());
    assert_eq!(
        *sim_overrides(&t).last().unwrap(),
        (OverrideMode::None, None)
    );

    // An OVERRIDE that is not answered: no reply, nothing recorded.
    t.sim.set_faults(Faults {
        slow_requests: vec![(6, method::OVERRIDE, S(60))],
        ..Faults::default()
    });
    let r = h
        .apply(&t.h, cbor(json!({"mode": "awake", "for_s": 60})))
        .await;
    assert_eq!(r, Err(Rejection(device_setting::NO_REPLY.into())));
    assert!(get(&t).await.override_.is_none());
    t.sim.set_faults(Faults::default());
    // Not linked: no reply.
    t.sim.set_online(false);
    unlinked(&t).await;
    let r = h
        .apply(&t.h, changed_value("settings_device_changed_awake_req"))
        .await;
    assert_eq!(r, Err(Rejection(device_setting::NO_REPLY.into())));
    assert!(get(&t).await.override_.is_none());
    t.t.shutdown().await;
}

/// P7: unlinked for 60 s then linked again → the `awake` is re-sent; unlinked for 100 s →
/// `{"override": null}` notified at 90 s and nothing is re-sent at the next handshake (S1, S2).
#[tokio::test(start_paused = true)]
async fn p7_no_session_for_90_s_ends_the_record() {
    let (t, _sd) = start();
    let mut notes = feature(&t).subscribe_notes();
    linked(&t, 1).await;
    call(&t, "power.override", json!({"mode": "awake"})).await;
    let rec = get(&t).await.override_;
    assert_eq!(rec.as_ref().map(|o| o.until_ms), Some(None));

    // 60 s without a session, then linked again: S1.
    t.sim.set_online(false);
    let gone = unlinked(&t).await;
    sleep_until(gone + S(60)).await;
    t.sim.set_online(true);
    linked(&t, 2).await;
    assert!(Instant::now() - gone < S(90));
    t.sim_until("re-sent", |s| ps(s).overrides.len() == 2).await;
    assert_eq!(sim_overrides(&t)[1], (Awake, None));
    assert_eq!(ovr(&t.sim), Some((true, "link")));
    assert_eq!(get(&t).await.override_, rec);

    // 100 s: the record ends at 90 s, and nothing is re-sent.
    t.sim.set_online(false);
    let gone = unlinked(&t).await;
    next_note(&mut notes, is_override_null).await;
    let end = Instant::now() - gone;
    assert!(end >= S(90) && end < S(91), "{end:?}");
    assert!(get(&t).await.override_.is_none());
    sleep_until(gone + S(100)).await;
    t.sim.set_online(true);
    let histories = t.sim.with(|s| s.count(6, 6));
    linked(&t, 3).await;
    t.sim_until("the link-time exchange is over (HISTORY)", |s| {
        s.count(6, 6) > histories
    })
    .await;
    assert_eq!(sim_overrides(&t).len(), 2, "nothing re-sent");
    assert_eq!(ovr(&t.sim), None);
    t.t.shutdown().await;
}

/// P8: with a fake idle source — a 120 s computer sleep → the record ends at the resume; a 30 s
/// sleep → kept and the `awake` re-sent with the time left (S3).
#[tokio::test(start_paused = true)]
async fn p8_a_long_computer_sleep_ends_the_record() {
    let (t, _sd) = start();
    let mut notes = feature(&t).subscribe_notes();
    linked(&t, 1).await;
    call(
        &t,
        "power.override",
        json!({"mode": "awake", "for_s": 3600}),
    )
    .await;

    // 120 s: ends at the wake (the link stayed up here, so S2 does not apply).
    t.fake.suspend().await;
    sleep(S(120)).await;
    assert!(get(&t).await.override_.is_some(), "kept while asleep");
    let sent = sim_overrides(&t).len();
    let users = t.sim.with(|s| ps(s).user_states.len());
    let woke = Instant::now();
    t.fake.resume();
    next_note(&mut notes, is_override_null).await;
    assert!(Instant::now() - woke < S(1));
    assert!(get(&t).await.override_.is_none());
    t.sim_until("the fresh state after the wake", |s| {
        ps(s).user_states.len() > users
    })
    .await;
    sleep(S(5)).await;
    assert_eq!(sim_overrides(&t).len(), sent, "nothing re-sent");

    // 30 s: kept, and re-sent with the time left.
    call(
        &t,
        "power.override",
        json!({"mode": "awake", "for_s": 3600}),
    )
    .await;
    let rec = get(&t).await.override_;
    let set = Instant::now();
    t.fake.suspend().await;
    sleep(S(30)).await;
    let sent = sim_overrides(&t).len();
    t.fake.resume();
    t.sim_until("re-sent", |s| ps(s).overrides.len() == sent + 1)
        .await;
    let (mode, left) = *sim_overrides(&t).last().unwrap();
    let elapsed = (Instant::now() - set).as_secs() as u32;
    assert_eq!(mode, Awake);
    assert!(
        left.unwrap().abs_diff(3600 - elapsed) <= 1,
        "{left:?} after {elapsed} s"
    );
    assert_eq!(get(&t).await.override_, rec);
    t.t.shutdown().await;
}

const HOST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HOST_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn host_config(host_id: &str) -> TempDir {
    config_dir(&format!("[link]\nhost_id = \"{host_id}\"\n"))
}

/// A KVM switch: `me` reaches the device only while the switch is on it.
fn kvm(sim: &Sim, me: u8, switch: &Arc<AtomicU8>) -> Arc<dyn Connector> {
    let inner = sim.connector();
    let switch = switch.clone();
    Arc::new(FnConnector::new(format!("kvm-{me}"), move || {
        let inner = inner.clone();
        let on_me = switch.load(Ordering::SeqCst) == me;
        Box::pin(async move {
            if !on_me {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    "the KVM is on the other computer",
                ));
            }
            inner.connect().await
        })
    }))
}

/// P9, KVM: m80d A sets `awake` until cancelled; m80d B (another config dir and `host_id`)
/// handshakes with the same device → the device has no override, B's `power.get` `override` is
/// null, A's record ends 90 s after its session ended.
#[tokio::test(start_paused = true)]
async fn p9_kvm_switch_to_another_computer() {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let switch = Arc::new(AtomicU8::new(1));
    let a = service(&sim, kvm(&sim, 1, &switch), host_config(HOST_A));
    let mut notes_a = feature(&a).subscribe_notes();
    linked(&a, 1).await;
    call(&a, "power.override", json!({"mode": "awake"})).await;
    assert_eq!(ovr(&sim), Some((true, "link")));

    switch.store(2, Ordering::SeqCst);
    sim.drop_connection();
    let gone = unlinked(&a).await;
    let b = service(&sim, kvm(&sim, 2, &switch), host_config(HOST_B));
    linked(&b, 1).await;
    let ids: Vec<Option<String>> = sim.with(|s| {
        s.hellos
            .iter()
            .map(|h| h.host_id.as_ref().map(|b| m80_proto::to_hex(&b.0)))
            .collect()
    });
    assert_eq!(ids, [Some(HOST_A.into()), Some(HOST_B.into())]);
    assert_eq!(ovr(&sim), None, "B's HELLO ended it");
    assert!(get(&b).await.override_.is_none());
    assert!(
        get(&a).await.override_.is_some(),
        "A still shows it (< 90 s)"
    );
    next_note(&mut notes_a, is_override_null).await;
    let end = Instant::now() - gone;
    assert!(end >= S(90) && end < S(91), "{end:?}");
    assert!(get(&a).await.override_.is_none());
    assert_eq!(ovr(&sim), None);
    assert_eq!(sim_overrides(&a).len(), 1, "B sent none, A could not");
    b.t.shutdown().await;
    a.t.shutdown().await;
}

/// P10, service restart: a new m80d process with A's config handshakes → the device's override
/// has ended, `power.get` `override` null.
#[tokio::test(start_paused = true)]
async fn p10_a_restarted_service_has_no_override() {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let a = service(&sim, sim.connector(), host_config(HOST_A));
    linked(&a, 1).await;
    call(&a, "power.override", json!({"mode": "awake"})).await;
    assert_eq!(ovr(&sim), Some((true, "link")));
    let T { t, cfg_dir, .. } = a;
    t.shutdown().await;
    let a2 = service(&sim, sim.connector(), cfg_dir);
    linked(&a2, 1).await;
    assert_eq!(sim.with(|s| s.hellos.len()), 2);
    assert_eq!(
        sim.with(|s| s.hellos[1].host_id.clone()),
        sim.with(|s| s.hellos[0].host_id.clone()),
        "the same computer"
    );
    assert_eq!(ovr(&sim), None, "the HELLO ended it");
    assert!(get(&a2).await.override_.is_none());
    assert_eq!(sim_overrides(&a2).len(), 1, "nothing re-sent");
    a2.t.shutdown().await;
}
