//! power: the m80d feature against m80-sim's channel 6 with a fake IdleSource (paused Tokio time
//! unless noted). Covers the service-lane acceptance tests of `docs/contracts/power/README.md`
//! plus the IPC clarifications in `docs/contracts/power/ipc.md`, and loads the contract fixtures.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::power::{PowerGet, PowerNote};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::Connector;
use m80_proto::chan::power::{DisplayState, OverrideMode, Policy, UserStateKind, HEARTBEAT_S};
use m80_sim::chan::power::{self as simpower, PowerState};
use m80_sim::{Sim, SimConfig, SimState};
use m80d::config::Config;
use m80d::features::power::idle::{FakeIdle, IdleSource, SourceCaps};
use m80d::features::power::PowerFeature;
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::time::{sleep, timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;

/// A pushing source (Windows-like): display and lock changes arrive as events.
const PUSH: SourceCaps = SourceCaps {
    suspend_events: true,
    display_events: true,
    lock_events: true,
};
/// A polled source (macOS-like): only suspend/resume is pushed.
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

/// Sim + service with a fake idle source; `config` is the initial config.toml text.
fn start(caps: SourceCaps, config: &str, sim_cfg: impl FnOnce(&mut SimConfig)) -> T {
    let cfg_dir = tempfile::tempdir().unwrap();
    std::fs::write(config_path(cfg_dir.path()), config).unwrap();
    start_in(caps, cfg_dir, sim_cfg)
}

fn start_in(caps: SourceCaps, cfg_dir: TempDir, sim_cfg: impl FnOnce(&mut SimConfig)) -> T {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let mut sc = SimConfig::new(sd.path());
    sim_cfg(&mut sc);
    let sim = Sim::new(sc).unwrap();
    let (fake, source) = FakeIdle::new(caps);
    let t = service(sim, source, &cfg_dir, sd, store);
    T { t, fake, cfg_dir }
}

fn service(
    sim: Sim,
    source: Box<dyn IdleSource>,
    cfg_dir: &TempDir,
    sd: TempDir,
    store: TempDir,
) -> Harness {
    let path = config_path(cfg_dir.path());
    let mut config = Config::load(&path).unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let mut extensions = Extensions::default();
    extensions.insert::<Box<dyn IdleSource>>(source);
    let connector: Arc<dyn Connector> = sim.connector();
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
    Harness {
        sim,
        service: Some(service),
        h,
        sd,
        store,
        private,
    }
}

fn ps(s: &SimState) -> &PowerState {
    s.ext_ref::<PowerState>().expect("power state")
}

fn feature(t: &T) -> &PowerFeature {
    t.h.feature::<PowerFeature>().unwrap()
}

/// USER_STATEs the device received: (state, idle_s, at).
fn user_states(t: &T) -> Vec<(UserStateKind, u32, Instant)> {
    t.sim.with(|s| {
        ps(s)
            .user_states
            .iter()
            .map(|r| (r.msg.state, r.msg.idle_s, r.at))
            .collect()
    })
}

fn display(t: &T) -> (DisplayState, String) {
    simpower::display(&t.sim)
}

async fn call(t: &T, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &T) -> PowerGet {
    serde_json::from_value(call(t, "power.get", json!({})).await.unwrap()).unwrap()
}

/// `power.get` once the display state is known (HISTORY, sent after the link's first USER_STATE,
/// was answered).
async fn display_known(t: &T) -> PowerGet {
    timeout(S(300), async {
        loop {
            let g = get(t).await;
            if g.display.is_some() {
                return g;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the display state from HISTORY")
}

/// Links and waits until the device has the first USER_STATE.
async fn linked(t: &T) {
    t.linked(1).await;
    t.sim_until("first USER_STATE", |s| {
        s.ext_ref::<PowerState>()
            .is_some_and(|p| !p.user_states.is_empty())
    })
    .await;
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

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/power/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn policy_fixture() -> Value {
    fixture("policy_default.json")["payload"].clone()
}

/// A fixture of `docs/contracts/gaps1/fixtures/` (the power rows 6, 7, 9 extend this contract).
fn gaps1_fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/gaps1/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// Same keys at every level, same JSON types (values may differ).
fn same_shape(a: &Value, b: &Value, path: &str) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let kx: Vec<_> = x.keys().collect();
            let ky: Vec<_> = y.keys().collect();
            assert_eq!(kx, ky, "keys at {path}");
            for k in x.keys() {
                same_shape(&x[k], &y[k], &format!("{path}.{k}"));
            }
        }
        (Value::Number(_), Value::Number(_))
        | (Value::String(_), Value::String(_))
        | (Value::Bool(_), Value::Bool(_))
        | (Value::Null, Value::Null) => {}
        _ => panic!("type mismatch at {path}: {a} vs {b}"),
    }
}

// ---------------------------------------------------------------------------------------------
// link: POLICY_SET after HELLO, USER_STATE, display, power.get vs the fixture

#[tokio::test(start_paused = true)]
async fn policy_set_after_every_hello_then_user_state() {
    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    let (sets, first_user) = t.sim.with(|s| {
        let p = ps(s);
        (p.policy_sets.clone(), p.user_states[0].clone())
    });
    assert_eq!(sets.len(), 1);
    assert!(sets[0].at <= first_user.at, "POLICY_SET before USER_STATE");
    // The pushed policy is the contract default, byte for byte the fixture's payload (no
    // `brightness`: no slot sets one by default, gaps1 "Row 6"; the IPC policy reports it null).
    let pushed = sets[0].msg.apply(&Policy::default()).unwrap();
    assert_eq!(pushed, Policy::default());
    assert_eq!(
        sets[0].msg.brightness, None,
        "no brightness sent while null"
    );
    let mut ipc = serde_json::to_value(m80d::features::power::store::to_ipc(&pushed)).unwrap();
    assert_eq!(
        ipc.as_object_mut().unwrap().remove("brightness"),
        Some(Value::Null)
    );
    assert_eq!(ipc, policy_fixture());
    assert_eq!(first_user.msg.state, UserStateKind::Active);
    // The display state comes from HISTORY (boot), the last of the link-time exchange (after the
    // USER_STATE: wait for its answer).
    let g = display_known(&t).await;
    assert_eq!(g.display.as_ref().map(|d| d.state.as_str()), Some("on"));
    assert_eq!(g.display.as_ref().map(|d| d.why.as_str()), Some("boot"));

    // A new session (device restart behind a new connection): POLICY_SET again, then USER_STATE.
    t.sim.restart();
    t.linked(2).await;
    t.sim_until("second POLICY_SET", |s| ps(s).policy_sets.len() == 2)
        .await;
    t.sim_until("USER_STATE after relink", |s| {
        let p = ps(s);
        p.user_states.last().unwrap().at >= p.policy_sets[1].at
    })
    .await;
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn power_get_matches_the_contract_fixture() {
    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    display_known(&t).await;
    let v = call(&t, "power.get", json!({})).await.unwrap();
    let fx = fixture("ipc_power_get.json");
    // The shape is the gaps1 contract's (`slot`, `policy.brightness`: gaps1 "Row 6", "Row 7"; its
    // fixture is in the this-computer scope, so only the shape is compared); the values are the
    // power contract's fixture's, which predates those members.
    let gaps1 = gaps1_fixture("ipc_power_get.json")["result"].clone();
    same_shape(&v, &gaps1, "power.get");
    let mut policy = fx["policy"].clone();
    policy["brightness"] = Value::Null;
    assert_eq!(v["policy"], policy);
    assert_eq!(v["user"], fx["user"]);
    assert_eq!(v["override"], Value::Null);
    assert_eq!(
        (&v["scope"], &v["slot"]),
        (&json!("global"), &json!("global"))
    );
    // since_ms is service wall clock
    let since = v["display"]["since_ms"].as_u64().unwrap();
    assert!(since.abs_diff(wall_ms()) < 60_000, "{since}");
    // The typed result parses the gaps1 fixture exactly, and the older one (a service before
    // `slot` and `brightness`: both absent).
    let typed: PowerGet = serde_json::from_value(gaps1.clone()).unwrap();
    assert_eq!(serde_json::to_value(&typed).unwrap(), gaps1);
    let old: PowerGet = serde_json::from_value(fx.clone()).unwrap();
    assert_eq!((old.slot, old.policy.brightness), (None, None));
    for f in [
        "ipc_power_notification_display.json",
        "ipc_power_notification_user.json",
        "ipc_power_notification_override.json",
    ] {
        let fx = fixture(f);
        let n: PowerNote = serde_json::from_value(fx.clone()).unwrap();
        assert_eq!(serde_json::to_value(&n).unwrap(), fx, "{f}");
    }
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// USER_STATE: heartbeat, idle threshold + debounce, immediate active

#[tokio::test(start_paused = true)]
async fn heartbeat_every_30_s_while_nothing_changes() {
    let t = start(
        POLLED,
        "[power.global]\ndim_after_s = 3600\noff_after_s = 3600\n",
        |_| {},
    );
    linked(&t).await;
    let t0 = user_states(&t)[0].2;
    sleep(S(100)).await;
    let us = user_states(&t);
    let times: Vec<Duration> = us.iter().map(|u| u.2 - t0).collect();
    assert_eq!(us.len(), 4, "link + 3 heartbeats in 100 s: {times:?}");
    for w in us.windows(2) {
        let gap = w[1].2 - w[0].2;
        assert!(gap <= S(HEARTBEAT_S) + Duration::from_millis(50), "{gap:?}");
        assert!(gap >= S(HEARTBEAT_S) - Duration::from_millis(50), "{gap:?}");
        assert_eq!(w[1].0, UserStateKind::Active);
    }
    // heartbeats carry the growing idle time
    assert_eq!(
        us.iter().map(|u| u.1).collect::<Vec<_>>(),
        vec![0, 30, 60, 90]
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn idle_after_dim_after_s_debounced_and_active_at_first_input() {
    let t = start(POLLED, "", |_| {});
    let mut notes = feature(&t).subscribe_notes();
    let mut dnotes = feature(&t).subscribe_notes();
    linked(&t).await;
    let t0 = user_states(&t)[0].2;
    // Idle is reported once seen in two samples a second apart: idle_s 121 (fixture).
    let n = next_note(
        &mut notes,
        |n| matches!(n, PowerNote::User(u) if u.state == "idle"),
    )
    .await;
    assert_eq!(
        serde_json::to_value(&n).unwrap(),
        fixture("ipc_power_notification_user.json")
    );
    let us = user_states(&t);
    let idle = us.iter().find(|u| u.0 == UserStateKind::Idle).unwrap();
    assert_eq!(idle.1, 121);
    assert!(
        idle.2 - t0 >= S(121) && idle.2 - t0 < S(122),
        "{:?}",
        idle.2 - t0
    );
    // The device dimmed on its own timer at 120 s, before the host's idle (fixture story).
    let dims = t.sim.with(|s| ps(s).whys());
    assert!(
        dims.contains(&(DisplayState::Dim, "timer".into())),
        "{dims:?}"
    );
    let n = next_note(
        &mut dnotes,
        |n| matches!(n, PowerNote::Display(Some(d)) if d.state == "dim"),
    )
    .await;
    if let PowerNote::Display(Some(d)) = n {
        assert_eq!(d.why, "timer");
        assert!(d.since_ms.abs_diff(wall_ms()) < 60_000);
    }

    // First input after idle: USER_STATE active within the 1 s poll, display back on.
    sleep(S(30)).await;
    let before = user_states(&t).len();
    let at = Instant::now();
    t.fake.input();
    t.sim_until("active after input", |s| {
        ps(s).user_states[before..]
            .iter()
            .any(|u| u.msg.state == UserStateKind::Active)
    })
    .await;
    let us = user_states(&t);
    let active = us[before..]
        .iter()
        .find(|u| u.0 == UserStateKind::Active)
        .unwrap();
    assert!(active.2 - at <= S(1), "{:?}", active.2 - at);
    assert_eq!(display(&t), (DisplayState::On, "host_active".into()));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn no_flicker_when_input_comes_right_at_the_threshold() {
    let t = start(
        POLLED,
        "[power.global]\ndim_after_s = 30\noff_after_s = 300\n",
        |_| {},
    );
    linked(&t).await;
    // The user touches the mouse every 30.5 s: one sample may see idle ≥ 30 s, the next sees
    // the new input. No idle USER_STATE goes out.
    for _ in 0..6 {
        sleep(Duration::from_millis(30_500)).await;
        t.fake.input();
    }
    sleep(Duration::from_millis(200)).await;
    let us = user_states(&t);
    assert!(
        us.iter().all(|u| u.0 == UserStateKind::Active),
        "{:?}",
        us.iter().map(|u| (u.0, u.1)).collect::<Vec<_>>()
    );
    // ...whereas staying idle is reported (after the second sample).
    sleep(S(33)).await;
    assert_eq!(user_states(&t).last().unwrap().0, UserStateKind::Idle);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn locked_and_display_off_follow_the_session() {
    let t = start(PUSH, "", |_| {});
    linked(&t).await;
    t.fake.set_locked(true);
    t.sim_until("locked", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::Locked
    })
    .await;
    assert_eq!(display(&t), (DisplayState::Off, "host_locked".into()));
    t.fake.set_display_asleep(true);
    t.sim_until("display_off", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::DisplayOff
    })
    .await;
    // display wakes (still locked) → locked at once; unlock with input → active
    t.fake.set_display_asleep(false);
    t.sim_until("locked again", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::Locked
    })
    .await;
    t.fake.input();
    t.fake.set_locked(false);
    t.sim_until("active", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::Active
    })
    .await;
    assert_eq!(display(&t), (DisplayState::On, "host_active".into()));
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// suspend / resume ordering

#[tokio::test(start_paused = true)]
async fn suspend_is_told_before_sleep_is_allowed_and_resume_reports_fresh_state() {
    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    sleep(S(5)).await;
    // The source waits for the ack before letting the system sleep: by then USER_STATE
    // `suspending` is on the wire (the device has it as soon as it reads it, no time passes).
    t.fake.suspend().await;
    timeout(
        Duration::from_millis(10),
        t.sim.wait_until(|s| {
            ps(s).user_states.last().unwrap().msg.state == UserStateKind::Suspending
        }),
    )
    .await
    .expect("suspending sent before the ack");
    let last = user_states(&t).last().cloned().unwrap();
    assert_eq!(last.0, UserStateKind::Suspending);
    assert_eq!(last.1, 5);
    t.sim_until("display off", |s| ps(s).display == DisplayState::Off)
        .await;
    assert_eq!(display(&t), (DisplayState::Off, "host_suspending".into()));
    // While suspended nothing but `suspending` goes out (heartbeats included), and nothing is
    // sampled.
    let n = user_states(&t).len();
    let samples = t.fake.samples().len();
    sleep(S(95)).await;
    let us = user_states(&t);
    assert!(us.len() >= n + 3, "heartbeats continue");
    assert!(us[n..].iter().all(|u| u.0 == UserStateKind::Suspending));
    assert_eq!(
        t.fake.samples().len(),
        samples + (us.len() - n),
        "one sample per heartbeat only"
    );
    // Resume with the user at the keyboard: the fresh state goes out at once.
    t.fake.input();
    let at = Instant::now();
    t.fake.resume();
    t.sim_until("active after resume", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::Active
    })
    .await;
    assert!(user_states(&t).last().unwrap().2 - at < Duration::from_millis(10));
    assert_eq!(display(&t), (DisplayState::On, "host_active".into()));
    // A dark wake (no input): the fresh state is idle, the display stays off.
    t.fake.suspend().await;
    sleep(S(600)).await;
    t.fake.resume();
    t.sim_until("idle after dark wake", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::Idle
    })
    .await;
    assert_ne!(display(&t).0, DisplayState::On);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn suspend_without_a_device_is_acknowledged() {
    let t = start(POLLED, "", |sc| sc.caps.retain(|c| c != "power"));
    t.linked(1).await;
    timeout(S(1), t.fake.suspend()).await.expect("acked");
    t.fake.resume();
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// policy: POLICY_SET on change, validation (all-or-nothing), scope, persistence

#[tokio::test(start_paused = true)]
async fn set_policy_pushes_validates_and_persists() {
    let t = start(
        POLLED,
        "# my config\n[time]\nsync_interval_secs = 600\n",
        |_| {},
    );
    linked(&t).await;
    let r = call(
        &t,
        "power.set_policy",
        json!({"policy": {"dim_after_s": 60, "on_lock": "dim"}}),
    )
    .await
    .unwrap();
    assert_eq!(r["policy"]["dim_after_s"], 60);
    assert_eq!(r["policy"]["off_after_s"], 300);
    assert_eq!(r["policy"]["on_lock"], "dim");
    t.sim_until("POLICY_SET on change", |s| ps(s).policy_sets.len() == 2)
        .await;
    assert_eq!(t.sim.with(|s| ps(s).policy.dim_after_s), 60);
    let g = get(&t).await;
    assert_eq!(g.policy.dim_after_s, 60);
    // persisted, rest of the file kept
    let text = std::fs::read_to_string(config_path(t.cfg_dir.path())).unwrap();
    assert!(
        text.starts_with("# my config\n[time]\nsync_interval_secs = 600\n"),
        "{text}"
    );
    let c = Config::load(&config_path(t.cfg_dir.path())).unwrap();
    assert_eq!(c.time.sync_interval_secs, 600);
    // the idle threshold follows dim_after_s
    let before = user_states(&t).len();
    sleep(S(62)).await;
    assert!(user_states(&t)[before..]
        .iter()
        .any(|u| u.0 == UserStateKind::Idle));

    // Invalid: -32602 naming the first offending key; nothing applied, pushed or written.
    let file = std::fs::read_to_string(config_path(t.cfg_dir.path())).unwrap();
    for (policy, key) in [
        (json!({"dim_after_s": 4}), "dim_after_s"),
        (
            json!({"dim_level": 50, "touch_awake_s": 4, "static_limit_s": 5}),
            "touch_awake_s",
        ),
        (json!({"dim_after_s": 500}), "off_after_s"),
        (json!({"off_after_s": 30}), "off_after_s"),
        (json!({"dim_level": 0, "on_lock": "never"}), "dim_level"),
        (json!({"on_lock": "never", "dim_level": 5}), "on_lock"),
        (json!({"wake_on_touch": "yes"}), "wake_on_touch"),
        (json!({"dim_level": 20, "bogus": 1}), "bogus"),
    ] {
        let e = call(&t, "power.set_policy", json!({ "policy": policy }))
            .await
            .unwrap_err();
        assert_eq!(e.code, code::INVALID_PARAMS, "{policy}");
        assert_eq!(e.data.unwrap()["key"], key, "{policy}");
    }
    let e = call(
        &t,
        "power.set_policy",
        json!({"policy": {}, "scope": "office"}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.data.unwrap()["key"], "scope");
    assert_eq!(get(&t).await.policy, g.policy);
    assert_eq!(t.sim.with(|s| ps(s).policy_sets.len()), 2);
    assert_eq!(
        std::fs::read_to_string(config_path(t.cfg_dir.path())).unwrap(),
        file
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn scope_switch_with_an_empty_policy_and_persistence_across_restarts() {
    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    // global edit
    call(&t, "power.set_policy", json!({"policy": {"dim_level": 40}}))
        .await
        .unwrap();
    // switch to this_computer with an empty policy: its slot starts as the global one
    let r = call(
        &t,
        "power.set_policy",
        json!({"policy": {}, "scope": "this_computer"}),
    )
    .await
    .unwrap();
    assert_eq!(r["policy"]["dim_level"], 40);
    assert_eq!(
        get(&t).await.scope,
        m80_ipc::api::power::Scope::ThisComputer
    );
    // edits now go to this computer's slot (no scope given = the active one)
    let r = call(
        &t,
        "power.set_policy",
        json!({"policy": {"dim_level": 70, "dim_after_s": 30}}),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            r["policy"]["dim_level"].clone(),
            r["policy"]["dim_after_s"].clone()
        ),
        (json!(70), json!(30))
    );
    t.sim_until("pushed", |s| ps(s).policy.dim_level == 70)
        .await;
    // back to global: the global slot is untouched, and the device gets it
    let r = call(
        &t,
        "power.set_policy",
        json!({"policy": {}, "scope": "global"}),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            r["policy"]["dim_level"].clone(),
            r["policy"]["dim_after_s"].clone()
        ),
        (json!(40), json!(120))
    );
    t.sim_until("global pushed", |s| ps(s).policy.dim_level == 40)
        .await;
    let g = get(&t).await;
    assert_eq!(g.scope, m80_ipc::api::power::Scope::Global);
    // a scope given with keys applies them to that slot and activates it
    let r = call(
        &t,
        "power.set_policy",
        json!({"policy": {"dim_level": 75}, "scope": "this_computer"}),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            r["policy"]["dim_level"].clone(),
            r["policy"]["dim_after_s"].clone()
        ),
        (json!(75), json!(30))
    );

    // Both slots and the scope are in the config file, keyed by this install's host id.
    let text = std::fs::read_to_string(config_path(t.cfg_dir.path())).unwrap();
    assert!(
        text.contains("[power.global]") && text.contains("[power.computers.local]"),
        "{text}"
    );
    assert!(text.contains("scope = \"this_computer\""), "{text}");

    // A restarted service starts from the stored slots and pushes the active one.
    let T {
        t: h,
        fake: _,
        cfg_dir,
    } = t;
    let sim = h.sim.clone();
    let pushed = sim.with(|s| ps(s).policy_sets.len());
    let (sd, store) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    h.shutdown().await;
    let (_fake2, src) = FakeIdle::new(POLLED);
    let h2 = service(sim.clone(), src, &cfg_dir, sd, store);
    h2.linked(1).await;
    let g: PowerGet =
        serde_json::from_value(m80d::ipc::dispatch(&h2.h, "power.get", None).await.unwrap())
            .unwrap();
    assert_eq!(g.scope, m80_ipc::api::power::Scope::ThisComputer);
    assert_eq!((g.policy.dim_level, g.policy.dim_after_s), (75, 30));
    h2.sim_until("restored policy pushed", |s| {
        let p = ps(s);
        p.policy_sets.len() > pushed && p.policy_sets.last().unwrap().msg.dim_level == Some(75)
    })
    .await;
    h2.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn set_policy_works_without_a_device_and_is_sent_after_hello() {
    let t = start(POLLED, "", |_| {});
    t.sim.set_online(false);
    let r = call(&t, "power.set_policy", json!({"policy": {"dim_level": 9}}))
        .await
        .unwrap();
    assert_eq!(r["policy"]["dim_level"], 9);
    let g = get(&t).await;
    assert!(g.display.is_none(), "display is null without a device");
    t.sim.set_online(true);
    t.sim_until("POLICY_SET after HELLO", |s| {
        s.ext_ref::<PowerState>()
            .is_some_and(|p| p.policy.dim_level == 9)
    })
    .await;
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// overrides

#[tokio::test(start_paused = true)]
async fn keep_awake_for_an_hour_then_expiry() {
    let t = start(POLLED, "", |_| {});
    let mut notes = feature(&t).subscribe_notes();
    linked(&t).await;
    t.fake.set_idle(S(1000));
    sleep(S(3)).await;
    assert_ne!(display(&t).0, DisplayState::On);
    let wall = wall_ms();
    call(
        &t,
        "power.override",
        json!({"mode": "awake", "for_s": 3600}),
    )
    .await
    .unwrap();
    let n = next_note(&mut notes, |n| matches!(n, PowerNote::Override(Some(_)))).await;
    let PowerNote::Override(Some(o)) = n else {
        unreachable!()
    };
    assert_eq!(o.mode, "awake");
    assert!(o.until_ms.unwrap().abs_diff(wall + 3_600_000) < 5_000);
    same_shape(
        &serde_json::to_value(PowerNote::Override(Some(o))).unwrap(),
        &fixture("ipc_power_notification_override.json"),
        "override",
    );
    t.sim_until("on by override", |s| ps(s).display == DisplayState::On)
        .await;
    assert_eq!(display(&t), (DisplayState::On, "override".into()));
    let rec = t.sim.with(|s| ps(s).overrides.last().cloned().unwrap());
    assert_eq!(
        (rec.msg.mode, rec.msg.for_s),
        (OverrideMode::Awake, Some(3600))
    );
    // stays on while the user is idle, through heartbeats
    sleep(S(3500)).await;
    assert_eq!(display(&t).0, DisplayState::On);
    assert!(get(&t).await.override_.is_some());
    // expiry: the service clears it, the device goes back to its timers — from the override's end,
    // which counts as activity until then (contract "Overrides and lost contact" D4, m80fw's expiry
    // rule): ON for dim_after_s more, DIM, then OFF off_after_s after the end.
    let n = next_note(&mut notes, |n| matches!(n, PowerNote::Override(None))).await;
    assert_eq!(serde_json::to_value(n).unwrap(), json!({"override": null}));
    assert!(get(&t).await.override_.is_none());
    let ended = Instant::now();
    sleep(S(2)).await;
    assert_eq!(display(&t), (DisplayState::On, "override".into()));
    for (state, after) in [(DisplayState::Dim, 120), (DisplayState::Off, 300)] {
        t.sim_until("the policy resumes", |s| ps(s).display == state)
            .await;
        let rec = t.sim.with(|s| ps(s).transitions.last().cloned().unwrap());
        let at = rec.at - ended;
        assert!(
            at >= S(after - 1) && at <= S(after + 1),
            "{state:?} at {at:?}"
        );
        assert!(
            ["timer", "host_idle"].contains(&rec.evt.why.as_str()),
            "{rec:?}"
        );
    }
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn keep_awake_until_cancelled_and_resent_after_reconnect() {
    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    call(&t, "power.override", json!({"mode": "awake"}))
        .await
        .unwrap();
    let g = get(&t).await;
    let o = g.override_.unwrap();
    assert_eq!((o.mode.as_str(), o.until_ms), ("awake", None));
    // timed one, then a reconnect: re-sent with what is left
    call(&t, "power.override", json!({"mode": "awake", "for_s": 600}))
        .await
        .unwrap();
    sleep(S(100)).await;
    t.sim.restart();
    t.linked(2).await;
    t.sim_until("override re-sent", |s| ps(s).overrides.len() == 3)
        .await;
    let rec = t.sim.with(|s| ps(s).overrides.last().cloned().unwrap());
    assert_eq!(rec.msg.mode, OverrideMode::Awake);
    let left = rec.msg.for_s.unwrap();
    assert!((450..=500).contains(&left), "{left}");
    t.sim_until("awake in the device", |s| ps(s).override_mode.is_some())
        .await;
    assert_eq!(display(&t).0, DisplayState::On);
    // cancel
    call(&t, "power.override", json!({"mode": "none"}))
        .await
        .unwrap();
    assert!(get(&t).await.override_.is_none());
    let rec = t.sim.with(|s| ps(s).overrides.last().cloned().unwrap());
    assert_eq!(rec.msg.mode, OverrideMode::None);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn sleep_now_ends_at_the_next_user_activity() {
    let t = start(POLLED, "", |_| {});
    let mut notes = feature(&t).subscribe_notes();
    linked(&t).await;
    // for_s is ignored for sleep
    call(&t, "power.override", json!({"mode": "sleep", "for_s": 5}))
        .await
        .unwrap();
    let n = next_note(&mut notes, |n| matches!(n, PowerNote::Override(Some(_)))).await;
    assert_eq!(
        serde_json::to_value(n).unwrap(),
        json!({"override": {"mode": "sleep", "until_ms": null}})
    );
    let rec = t.sim.with(|s| ps(s).overrides.last().cloned().unwrap());
    assert_eq!((rec.msg.mode, rec.msg.for_s), (OverrideMode::Sleep, None));
    t.sim_until("off", |s| ps(s).display == DisplayState::Off)
        .await;
    assert_eq!(display(&t), (DisplayState::Off, "override".into()));
    // the user did nothing since: heartbeats (`active`, stale input) keep it off
    sleep(S(40)).await;
    assert_eq!(display(&t).0, DisplayState::Off);
    assert!(get(&t).await.override_.is_some());
    // input: OVERRIDE none + USER_STATE active within a second, display on
    let at = Instant::now();
    t.fake.input();
    let n = next_note(&mut notes, |n| matches!(n, PowerNote::Override(None))).await;
    assert_eq!(serde_json::to_value(n).unwrap(), json!({"override": null}));
    t.sim_until("on", |s| ps(s).display == DisplayState::On)
        .await;
    assert!(Instant::now() - at <= S(1));
    assert_eq!(display(&t), (DisplayState::On, "override".into()));
    let rec = t.sim.with(|s| ps(s).overrides.last().cloned().unwrap());
    assert_eq!(rec.msg.mode, OverrideMode::None);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_touch_during_sleep_now_ends_it_on_both_sides() {
    let t = start(POLLED, "", |_| {});
    let mut notes = feature(&t).subscribe_notes();
    linked(&t).await;
    call(&t, "power.override", json!({"mode": "sleep"}))
        .await
        .unwrap();
    t.sim_until("off", |s| ps(s).display == DisplayState::Off)
        .await;
    sleep(S(10)).await;
    let touch = simpower::touch(&t.sim);
    assert!(
        touch.woke && !touch.delivered,
        "the waking touch is not delivered"
    );
    next_note(&mut notes, |n| matches!(n, PowerNote::Override(None))).await;
    assert!(get(&t).await.override_.is_none());
    assert_eq!(display(&t), (DisplayState::On, "touch".into()));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn override_errors() {
    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    for (p, key) in [
        (json!({"mode": "nap"}), "mode"),
        (json!({}), "mode"),
        (json!({"mode": "awake", "for_s": 0}), "for_s"),
        (json!({"mode": "awake", "for_s": -5}), "for_s"),
        (json!({"mode": "awake", "for_s": "1h"}), "for_s"),
    ] {
        let e = call(&t, "power.override", p.clone()).await.unwrap_err();
        assert_eq!(
            (e.code, e.data.unwrap()["key"].clone()),
            (code::INVALID_PARAMS, json!(key)),
            "{p}"
        );
    }
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    rx.wait_for(|s| s.linked().is_none()).await.unwrap();
    let e = call(&t, "power.override", json!({"mode": "awake"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::NOT_LINKED);
    let e = call(&t, "power.history", json!({})).await.unwrap_err();
    assert_eq!(e.code, code::NOT_LINKED);
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// display events, touch, history, no capability, polling cost

#[tokio::test(start_paused = true)]
async fn display_events_become_notifications_and_history_is_wall_clock() {
    let t = start(POLLED, "", |_| {});
    let mut notes = feature(&t).subscribe_notes();
    linked(&t).await;
    t.fake.set_idle(S(1000));
    let n = next_note(
        &mut notes,
        |n| matches!(n, PowerNote::Display(Some(d)) if d.state == "off"),
    )
    .await;
    let PowerNote::Display(Some(d)) = n else {
        unreachable!()
    };
    assert_eq!(d.why, "host_idle");
    // a touch wakes the device; the service relays it
    let touch = simpower::touch(&t.sim);
    assert!(touch.woke && !touch.delivered);
    let n = next_note(
        &mut notes,
        |n| matches!(n, PowerNote::Display(Some(d)) if d.state == "on"),
    )
    .await;
    let PowerNote::Display(Some(d)) = n else {
        unreachable!()
    };
    assert_eq!(d.why, "touch");
    same_shape(
        &serde_json::to_value(PowerNote::Display(Some(d))).unwrap(),
        &fixture("ipc_power_notification_display.json"),
        "display",
    );
    let h = call(&t, "power.history", json!({})).await.unwrap();
    let events = h["events"].as_array().unwrap();
    let pairs: Vec<(String, String)> = events
        .iter()
        .map(|e| {
            (
                e["state"].as_str().unwrap().into(),
                e["why"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(
        pairs.first().unwrap(),
        &("on".to_string(), "touch".to_string())
    );
    assert_eq!(
        pairs.last().unwrap(),
        &("on".to_string(), "boot".to_string())
    );
    let now = wall_ms();
    let ts: Vec<u64> = events.iter().map(|e| e["t_ms"].as_u64().unwrap()).collect();
    assert!(ts.windows(2).all(|w| w[0] >= w[1]), "newest first: {ts:?}");
    assert!(
        ts.iter().all(|t| t.abs_diff(now) < 600_000),
        "wall clock: {ts:?}"
    );
    // unlink: display null
    t.sim.set_online(false);
    next_note(&mut notes, |n| matches!(n, PowerNote::Display(None))).await;
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn device_without_power_capability_gets_no_channel_6_traffic() {
    let t = start(POLLED, "", |sc| sc.caps.retain(|c| c != "power"));
    t.linked(1).await;
    sleep(S(200)).await;
    assert_eq!(t.sim.with(|s| s.count(6, 2) + s.count(6, 6)), 0);
    assert!(t.sim.with(|s| s
        .ext_ref::<PowerState>()
        .is_none_or(|p| p.user_states.is_empty())));
    let g = get(&t).await;
    assert!(g.display.is_none());
    assert_eq!(
        g.user.state, "idle",
        "the user state is still tracked for the UI"
    );
    let e = call(&t, "power.override", json!({"mode": "awake"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, code::UNSUPPORTED);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn polling_is_at_most_once_a_second_and_less_when_the_source_pushes() {
    // Polled source: 1 Hz while active or idle, nothing while suspended.
    let t = start(
        POLLED,
        "[power.global]\ndim_after_s = 3600\noff_after_s = 3600\n",
        |_| {},
    );
    linked(&t).await;
    let s0 = t.fake.samples().len();
    sleep(S(60)).await;
    let n = t.fake.samples().len() - s0;
    assert!((59..=61).contains(&n), "{n} samples in 60 s");
    let w = t.fake.samples();
    assert!(w
        .windows(2)
        .all(|p| p[1] - p[0] >= Duration::from_millis(999) || p[1] == p[0]));
    t.fake.suspend().await;
    let s1 = t.fake.samples().len();
    sleep(S(300)).await;
    // only the heartbeats' samples (10 in 300 s)
    assert!(t.fake.samples().len() - s1 <= 10);
    t.fake.resume();
    t.t.shutdown().await;

    // Pushing source: an active user is looked at when the threshold can be crossed (plus
    // heartbeats); a locked one only on events and heartbeats.
    let t = start(
        PUSH,
        "[power.global]\ndim_after_s = 3600\noff_after_s = 3600\n",
        |_| {},
    );
    linked(&t).await;
    let s0 = t.fake.samples().len();
    sleep(S(600)).await;
    let n = t.fake.samples().len() - s0;
    assert!(n <= 21, "{n} samples in 600 s (heartbeats only)");
    t.fake.set_locked(true);
    sleep(S(5)).await;
    assert_eq!(user_states(&t).last().unwrap().0, UserStateKind::Locked);
    let s1 = t.fake.samples().len();
    sleep(S(300)).await;
    assert!(t.fake.samples().len() - s1 <= 10);
    // ...but idle is polled every second, so the first input is seen at once
    t.fake.set_locked(false);
    t.fake.set_idle(S(4000));
    sleep(S(3)).await;
    assert_eq!(user_states(&t).last().unwrap().0, UserStateKind::Idle);
    let at = Instant::now();
    t.fake.input();
    t.sim_until("active", |s| {
        ps(s).user_states.last().unwrap().msg.state == UserStateKind::Active
    })
    .await;
    assert!(Instant::now() - at <= S(1));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn idle_source_none_sends_no_user_state_but_still_the_policy() {
    let cfg_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        config_path(cfg_dir.path()),
        "[power]\nidle_source = \"none\"\n",
    )
    .unwrap();
    let path = config_path(cfg_dir.path());
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let mut config = Config::load(&path).unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config,
            config_path: path,
            connector: sim.connector(),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: Extensions::default(),
        },
        &private,
    );
    let h = service.handle();
    let t = Harness {
        sim,
        service: Some(service),
        h,
        sd,
        store,
        private,
    };
    assert_eq!(t.h.feature::<PowerFeature>().unwrap().source_name(), None);
    t.linked(1).await;
    t.sim_until("POLICY_SET", |s| ps(s).policy_sets.len() == 1)
        .await;
    sleep(S(100)).await;
    assert!(t.sim.with(|s| ps(s).user_states.is_empty()));
    // policy and overrides do not depend on idle detection: a change is pushed at once ...
    let r = m80d::ipc::dispatch(
        &t.h,
        "power.set_policy",
        Some(json!({"policy": {"dim_level": 20}})),
    )
    .await
    .unwrap();
    assert_eq!(r["policy"]["dim_level"], 20);
    t.sim_until("POLICY_SET on change", |s| {
        ps(s).policy_sets.len() == 2 && ps(s).policy.dim_level == 20
    })
    .await;
    // ... and overrides are forwarded both ways
    for mode in ["sleep", "awake"] {
        m80d::ipc::dispatch(&t.h, "power.override", Some(json!({"mode": mode})))
            .await
            .unwrap();
    }
    t.sim_until("awake in the device", |s| {
        ps(s).overrides.len() == 2 && ps(s).override_mode.is_some()
    })
    .await;
    let modes: Vec<_> = t
        .sim
        .with(|s| ps(s).overrides.iter().map(|o| o.msg.mode).collect());
    assert_eq!(modes, [OverrideMode::Sleep, OverrideMode::Awake]);
    // after a device reboot: the policy again, and the running `awake` override
    t.sim.restart();
    t.linked(2).await;
    t.sim_until("policy + override after the new HELLO", |s| {
        ps(s).policy_sets.len() == 3 && ps(s).overrides.len() == 3
    })
    .await;
    assert_eq!(t.sim.with(|s| ps(s).policy.dim_level), 20);
    sleep(S(100)).await;
    assert!(t.sim.with(|s| ps(s).user_states.is_empty()));
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// over the real IPC socket (real clock): round trips and the `power` topic

#[tokio::test]
async fn ipc_round_trips_and_power_notifications_over_the_socket() {
    use m80_ipc::api::Topic;
    use m80_ipc::local::Listener;
    use m80_ipc::Client;
    use tokio_util::sync::CancellationToken;

    let t = start(POLLED, "", |_| {});
    linked(&t).await;
    let dir = tempfile::tempdir().unwrap();
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-power-test-{}", std::process::id())
    } else {
        dir.path().join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    let mut c = Client::connect(&path).await.unwrap();
    let mut notes = c.take_notifications().unwrap();
    let r = c
        .subscribe(&[Topic::named("power").unwrap()])
        .await
        .unwrap();
    assert_eq!(r.topics, vec![Topic::named("power").unwrap()]);
    // the current values right away: display, user, override, and last the policy part
    // `{"policy", "scope"}` (gaps1 "Row 6")
    let mut first = vec![];
    for _ in 0..4 {
        let n = timeout(S(10), notes.recv()).await.unwrap().unwrap();
        assert_eq!(n.method, "power");
        first.push(n.params);
    }
    assert_eq!(first[0]["display"]["state"], "on");
    assert_eq!(first[1]["user"]["state"], "active");
    assert_eq!(first[2], json!({"override": null}));
    assert_eq!(
        first[3],
        json!({"policy": serde_json::to_value(m80d::features::power::store::to_ipc(&Policy::default())).unwrap(),
               "scope": "global"})
    );

    let g: PowerGet = c.call("power.get", &json!({})).await.unwrap();
    assert_eq!(g.scope, m80_ipc::api::power::Scope::Global);
    let r: Value = c
        .call("power.set_policy", &json!({"policy": {"dim_level": 33}}))
        .await
        .unwrap();
    assert_eq!(r["policy"]["dim_level"], 33);
    let e = c
        .call::<_, Value>("power.set_policy", &json!({"policy": {"dim_level": 333}}))
        .await
        .unwrap_err();
    match e {
        m80_ipc::ClientError::Rpc(o) => {
            assert_eq!(o.code, code::INVALID_PARAMS);
            assert_eq!(o.data.unwrap()["key"], "dim_level");
        }
        other => panic!("{other:?}"),
    }
    let r: Value = c
        .call("power.override", &json!({"mode": "awake", "for_s": 60}))
        .await
        .unwrap();
    assert_eq!(r, json!({}));
    // the override notification, then the display turning on by override (if it was not on,
    // it stays on: no display change is required)
    let n = timeout(S(10), async {
        loop {
            let n = notes.recv().await.unwrap();
            if n.params.get("override").is_some() {
                return n.params;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(n["override"]["mode"], "awake");
    assert!(
        n["override"]["until_ms"]
            .as_u64()
            .unwrap()
            .abs_diff(wall_ms() + 60_000)
            < 5_000
    );
    let h: Value = c.call("power.history", &json!({})).await.unwrap();
    assert!(!h["events"].as_array().unwrap().is_empty());
    let r: Value = c
        .call("power.override", &json!({"mode": "none"}))
        .await
        .unwrap();
    assert_eq!(r, json!({}));
    stop.cancel();
    t.t.shutdown().await;
}
