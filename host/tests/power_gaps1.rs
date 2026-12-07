//! power — the gaps1 rows of the service (`docs/contracts/gaps1/README.md` "Row 6", "Row 7",
//! "Row 9" and the activity kind `display` of "Row 4"; acceptance tests "gaps1-power-host"): m80d
//! against m80-sim with a fake idle source, paused Tokio time. Loads the gaps1 fixtures
//! (`ipc_power_*`, `activity_kinds.json`) and the golden payloads of the keyboard brightness report.
//!
//! * Row 7: `power.get {"slot"}`, `power.set_policy {"slot"}`; `slot` with `scope` refused; writing
//!   the inactive slot sends no POLICY_SET and no notification, writing the active one both.
//! * Row 6: `Policy.brightness` (0–100 | null) in the IPC, the config and POLICY_SET; POLICY_GET
//!   then POLICY_SET after a handshake; control SET `brightness` after each POLICY_SET for a firmware
//!   without the key; the `{"policy", "scope"}` notification; the keyboard's `brightness` handler.
//! * Row 9: `power.refresh` and its errors.
//! * Row 4: `display` entries in the activity history.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::activity::Entry;
use m80_ipc::api::power::{PolicyNote, PowerGet, PowerNote, Scope, SetPolicyResult};
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::chan::power::{method, DisplayEvt, DisplayState, Policy};
use m80_proto::msg::{ErrorCode, Message};
use m80_proto::{Frame, Kind, Value};
use m80_sim::chan::power::{self as simpower, PowerState};
use m80_sim::{Faults, Sim, SimConfig, SimState};
use m80d::config::Config;
use m80d::feature::Feature;
use m80d::features::activity::activity;
use m80d::features::power::device_setting::{self, BrightnessSetting};
use m80d::features::power::idle::{FakeIdle, IdleSource, SourceCaps};
use m80d::features::power::{PowerFeature, SCREEN_PROTECTOR, SCREEN_WOKE};
use m80d::features::settings_device::{self, DeviceSettingHandler, Rejection};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, ServiceOptions, StaticLister, WithoutFeatures};
use serde_json::{json, Value as Json};
use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::time::{sleep, timeout};

const S: fn(u64) -> Duration = Duration::from_secs;

const POLLED: SourceCaps = SourceCaps {
    suspend_events: true,
    display_events: false,
    lock_events: false,
};

/// The control channel's SET method (control SET `brightness` for a firmware without the key).
const CONTROL_SET: u16 = m80_proto::chan::control::method::SET;

/// The fixtures' state: this computer's own slot is active (60 / 180 s, no brightness), the global
/// one has brightness 70.
const FIXTURE_STATE: &str =
    "[power]\nscope = \"this_computer\"\n\n[power.global]\nbrightness = 70\n\n\
                             [power.computers.local]\ndim_after_s = 60\noff_after_s = 180\n";

// ---------------------------------------------------------------------------------------------
// harness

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

/// Sim + service with a fake idle source; `config` is the initial config.toml text; `sim` may set
/// the simulator up before the service links; `ext` adds service extensions.
fn start_with(config: &str, sim: impl FnOnce(&Sim), mut ext: Extensions) -> T {
    let cfg_dir = tempfile::tempdir().unwrap();
    let path = config_path(cfg_dir.path());
    std::fs::write(&path, config).unwrap();
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let s = Sim::new(SimConfig::new(sd.path())).unwrap();
    sim(&s);
    let mut cfg = Config::load(&path).unwrap();
    cfg.plugins.store_dir = store.path().display().to_string();
    let (fake, source) = FakeIdle::new(POLLED);
    ext.insert::<Box<dyn IdleSource>>(source);
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config: cfg,
            config_path: path,
            connector: s.connector(),
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: ext,
        },
        &private,
    );
    let h = service.handle();
    T {
        t: Harness {
            sim: s,
            service: Some(service),
            h,
            sd,
            store,
            private,
        },
        fake,
        cfg_dir,
    }
}

fn start(config: &str) -> T {
    start_with(config, |_| {}, Extensions::default())
}

fn ps(s: &SimState) -> &PowerState {
    s.ext_ref::<PowerState>().expect("power state")
}

fn feature(t: &T) -> &PowerFeature {
    t.h.feature::<PowerFeature>().unwrap()
}

/// Linked (generation `generation`), the session's first USER_STATE arrived (the link-time
/// POLICY_GET, POLICY_SET and a control SET after it are done by then) and the display state is
/// known (HISTORY, the last of the link-time exchange, was answered).
async fn linked(t: &T, generation: u64) {
    t.linked(generation).await;
    t.sim_until("USER_STATE of the session", |s| {
        s.ext_ref::<PowerState>()
            .is_some_and(|p| p.host_state.is_some())
    })
    .await;
    timeout(S(300), async {
        while feature(t).get().display.is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the display state from HISTORY");
}

async fn call(t: &T, method: &str, params: Json) -> Result<Json, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn ok(t: &T, method: &str, params: Json) -> Json {
    call(t, method, params)
        .await
        .unwrap_or_else(|e| panic!("{method}: {e:?}"))
}

async fn get(t: &T) -> PowerGet {
    serde_json::from_value(ok(t, "power.get", json!({})).await).unwrap()
}

fn policy_sets(t: &T) -> Vec<m80_proto::chan::power::PolicyPatch> {
    t.sim
        .with(|s| ps(s).policy_sets.iter().map(|r| r.msg.clone()).collect())
}

/// The `[power]` section of the config file as it is now.
fn power_section(t: &T) -> m80d::features::power::store::PowerSection {
    Config::load(&config_path(t.cfg_dir.path()))
        .unwrap()
        .section("power")
        .unwrap()
}

/// The channel-6 methods the device received, in order.
fn methods(t: &T) -> Vec<u16> {
    t.sim
        .with(|s| ps(s).methods.iter().map(|r| r.msg).collect())
}

fn control_sets(t: &T) -> u64 {
    t.sim.with(|s| s.count(0, CONTROL_SET))
}

fn config_text(t: &T) -> String {
    std::fs::read_to_string(config_path(t.cfg_dir.path())).unwrap()
}

/// Every `power` notification already queued.
fn drain(rx: &mut broadcast::Receiver<PowerNote>) -> Vec<PowerNote> {
    let mut v = vec![];
    while let Ok(n) = rx.try_recv() {
        v.push(n);
    }
    v
}

fn policy_notes(rx: &mut broadcast::Receiver<PowerNote>) -> Vec<PolicyNote> {
    drain(rx)
        .into_iter()
        .filter_map(|n| match n {
            PowerNote::Policy(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[track_caller]
fn rpc_err(r: Result<Json, ErrorObject>, code_: i64, key: Option<&str>) -> ErrorObject {
    let e = r.expect_err("an error");
    assert_eq!(e.code, code_, "{e:?}");
    if let Some(k) = key {
        assert_eq!(e.data.as_ref().unwrap()["key"], k, "{e:?}");
    }
    e
}

fn gaps1(name: &str) -> Json {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/gaps1/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// The payload of a golden frame of a contract's `fixtures/vectors.json`.
fn vector(contract: &str, name: &str) -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts")
        .join(contract)
        .join("fixtures/vectors.json");
    let v: Json = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let e = v
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("vector {name}"));
    m80_proto::from_hex(e["payload_hex"].as_str().unwrap()).unwrap()
}

/// A Policy JSON with these keys changed.
fn policy_with(changes: Json) -> Json {
    let mut p =
        serde_json::to_value(m80d::features::power::store::to_ipc(&Policy::default())).unwrap();
    for (k, v) in changes.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

// ---------------------------------------------------------------------------------------------
// Row 7: the shared slot

/// `power.get` without and with `slot`, against `ipc_power_get.json` / `ipc_power_get_slot.json`
/// (same state: this computer's slot active, no brightness there, 70 in the global one).
#[tokio::test(start_paused = true)]
async fn power_get_reads_either_slot_as_the_fixtures() {
    let t = start(FIXTURE_STATE);
    linked(&t, 1).await;
    for (file, params) in [
        ("ipc_power_get.json", json!({})),
        ("ipc_power_get.json", Json::Null),
        ("ipc_power_get_slot.json", json!({"slot": "global"})),
    ] {
        let fx = gaps1(file);
        if !fx["params"].is_null() {
            assert_eq!(fx["params"], params);
        }
        let v = m80d::ipc::dispatch(&t.h, "power.get", Some(params).filter(|p| !p.is_null()))
            .await
            .unwrap();
        let want = &fx["result"];
        for k in ["policy", "user", "override", "scope", "slot"] {
            assert_eq!(v[k], want[k], "{file}: {k}");
        }
        assert_eq!(v["display"]["state"], "on", "{file}");
        let keys = |o: &Json| o.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&v), keys(want), "{file}");
        // the typed result parses the fixture exactly
        let typed: PowerGet = serde_json::from_value(want.clone()).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap(), *want, "{file}");
    }
    // the slot of this computer explicitly; the scope never moves
    let v = ok(&t, "power.get", json!({"slot": "this_computer"})).await;
    assert_eq!(
        (v["slot"].clone(), v["scope"].clone()),
        (json!("this_computer"), json!("this_computer"))
    );
    assert_eq!(v["policy"]["dim_after_s"], 60);
    rpc_err(
        call(&t, "power.get", json!({"slot": "office"})).await,
        code::INVALID_PARAMS,
        Some("slot"),
    );
    rpc_err(
        call(&t, "power.get", json!({"slot": 1})).await,
        code::INVALID_PARAMS,
        Some("slot"),
    );
    // params that are not an object are ignored, as before `slot`
    let v = ok(&t, "power.get", json!([1])).await;
    assert_eq!(v["slot"], "this_computer");
    t.t.shutdown().await;
}

/// `power.set_policy {"slot"}` against `ipc_power_set_policy_slot.json`: the global slot written while
/// this computer's is active — the config only (no POLICY_SET, no notification, no scope switch).
/// Then `slot` with `scope`, and a bad `slot`, are refused with nothing applied.
#[tokio::test(start_paused = true)]
async fn writing_the_inactive_slot_changes_the_config_only() {
    let t = start(FIXTURE_STATE);
    linked(&t, 1).await;
    let mut notes = feature(&t).subscribe_notes();
    let sets = policy_sets(&t).len();
    let before = get(&t).await;

    let fx = gaps1("ipc_power_set_policy_slot.json");
    let r = ok(&t, "power.set_policy", fx["params"].clone()).await;
    assert_eq!(r, fx["result"]);
    let typed: SetPolicyResult = serde_json::from_value(fx["result"].clone()).unwrap();
    assert_eq!(serde_json::to_value(&typed).unwrap(), fx["result"]);
    sleep(S(5)).await;
    assert_eq!(
        policy_sets(&t).len(),
        sets,
        "no POLICY_SET for the inactive slot"
    );
    assert!(policy_notes(&mut notes).is_empty(), "no notification");
    let after = get(&t).await;
    assert_eq!(
        (after.scope, &after.policy),
        (Scope::ThisComputer, &before.policy)
    );
    let global = ok(&t, "power.get", json!({"slot": "global"})).await;
    assert_eq!(global["policy"], fx["result"]["policy"]);
    let c = Config::load(&config_path(t.cfg_dir.path())).unwrap();
    let section: m80d::features::power::store::PowerSection = c.section("power").unwrap();
    assert_eq!(section.global.unwrap().dim_after_s, Some(90));
    assert_eq!(section.scope, Scope::ThisComputer);

    // slot and scope together: -32602 `slot`; a bad slot likewise; nothing applied or written
    let text = config_text(&t);
    let fx = gaps1("ipc_power_set_policy_slot_scope_error.json");
    let e = rpc_err(
        call(&t, "power.set_policy", fx["params"].clone()).await,
        code::INVALID_PARAMS,
        None,
    );
    assert_eq!(e.data, Some(fx["error"]["data"].clone()));
    assert_eq!(e.code, fx["error"]["code"].as_i64().unwrap());
    for p in [
        json!({"policy": {"dim_level": 9}, "slot": "office"}),
        json!({"policy": {"dim_level": 9}, "slot": true}),
        json!({"policy": {"dim_level": 9}, "scope": "this_computer", "slot": "this_computer"}),
    ] {
        rpc_err(
            call(&t, "power.set_policy", p.clone()).await,
            code::INVALID_PARAMS,
            Some("slot"),
        );
    }
    assert_eq!(config_text(&t), text);
    assert_eq!(get(&t).await.policy, before.policy);
    assert_eq!(policy_sets(&t).len(), sets);
    t.t.shutdown().await;
}

/// Writing "this computer"'s slot while the global one is active first copies the global one; a
/// scope switch notifies `{"policy", "scope"}` even when the policy in effect stays the same;
/// writing the active slot (with or without `slot`) is the built path: POLICY_SET and the
/// notification; writing the same values again notifies nothing.
#[tokio::test(start_paused = true)]
async fn the_this_computer_slot_and_the_policy_notification() {
    let t = start("[power.global]\ndim_level = 40\n");
    linked(&t, 1).await;
    let mut notes = feature(&t).subscribe_notes();
    let sets = policy_sets(&t).len();

    // a scope switch to a never-written slot: same policy in effect → no POLICY_SET, but notified
    let r = ok(
        &t,
        "power.set_policy",
        json!({"policy": {}, "scope": "this_computer"}),
    )
    .await;
    assert_eq!(
        (r["slot"].clone(), r["policy"]["dim_level"].clone()),
        (json!("this_computer"), json!(40))
    );
    let n = policy_notes(&mut notes);
    assert_eq!(n.len(), 1);
    assert_eq!(
        (n[0].scope, n[0].policy.dim_level),
        (Scope::ThisComputer, 40)
    );
    assert_eq!(policy_sets(&t).len(), sets);
    ok(
        &t,
        "power.set_policy",
        json!({"policy": {}, "scope": "global"}),
    )
    .await;
    assert_eq!(
        policy_notes(&mut notes).len(),
        1,
        "back to global: the scope changed"
    );

    // fresh again: the global scope is active and this computer's slot is written by `slot`
    let t2 = start("[power.global]\ndim_level = 40\n");
    linked(&t2, 1).await;
    let mut notes2 = feature(&t2).subscribe_notes();
    let sets2 = policy_sets(&t2).len();
    let r = ok(
        &t2,
        "power.set_policy",
        json!({"policy": {"dim_after_s": 30}, "slot": "this_computer"}),
    )
    .await;
    assert_eq!(r["slot"], "this_computer");
    assert_eq!(
        (
            r["policy"]["dim_level"].clone(),
            r["policy"]["dim_after_s"].clone()
        ),
        (json!(40), json!(30)),
        "a copy of the global slot"
    );
    assert_eq!(get(&t2).await.scope, Scope::Global);
    assert!(policy_notes(&mut notes2).is_empty());
    assert_eq!(policy_sets(&t2).len(), sets2);
    // switching to it puts it in effect: POLICY_SET and the notification
    ok(
        &t2,
        "power.set_policy",
        json!({"policy": {}, "scope": "this_computer"}),
    )
    .await;
    assert_eq!(policy_sets(&t2).len(), sets2 + 1);
    assert_eq!(policy_sets(&t2).last().unwrap().dim_after_s, Some(30));
    let n = policy_notes(&mut notes2);
    assert_eq!(
        (n.len(), n[0].scope, n[0].policy.dim_after_s),
        (1, Scope::ThisComputer, 30)
    );
    // writing the active slot by name is the built path
    let r = ok(
        &t2,
        "power.set_policy",
        json!({"policy": {"dim_level": 41}, "slot": "this_computer"}),
    )
    .await;
    assert_eq!(r["policy"]["dim_level"], 41);
    assert_eq!(policy_sets(&t2).len(), sets2 + 2);
    assert_eq!(policy_notes(&mut notes2).len(), 1);
    // the same values again: answered, nothing sent, nothing notified
    ok(
        &t2,
        "power.set_policy",
        json!({"policy": {"dim_level": 41}}),
    )
    .await;
    assert_eq!(policy_sets(&t2).len(), sets2 + 2);
    assert!(policy_notes(&mut notes2).is_empty());
    t.t.shutdown().await;
    t2.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Row 6: brightness in the policy

/// The brightness fixtures in the active (this computer's) slot: set → POLICY_SET with it and the
/// `{"policy", "scope"}` notification of `ipc_power_notification_policy.json`; cleared → POLICY_SET
/// without it (the keyboard keeps its level); 101 → -32602 `brightness`, nothing applied.
#[tokio::test(start_paused = true)]
async fn brightness_set_and_cleared_as_the_fixtures() {
    let t = start(FIXTURE_STATE);
    linked(&t, 1).await;
    assert_eq!(
        policy_sets(&t).last().unwrap().brightness,
        None,
        "null: not sent"
    );
    assert_eq!(
        simpower::brightness(&t.sim),
        Some(80),
        "the keyboard keeps its level"
    );
    let mut notes = feature(&t).subscribe_notes();

    let fx = gaps1("ipc_power_set_policy_brightness.json");
    let r = ok(&t, "power.set_policy", fx["params"].clone()).await;
    assert_eq!(r, fx["result"]);
    assert_eq!(policy_sets(&t).last().unwrap().brightness, Some(55));
    assert_eq!(simpower::brightness(&t.sim), Some(55));
    let n = policy_notes(&mut notes);
    assert_eq!(n.len(), 1);
    let note = serde_json::to_value(PowerNote::Policy(n[0].clone())).unwrap();
    assert_eq!(note, gaps1("ipc_power_notification_policy.json"));
    let typed: PowerNote = serde_json::from_value(note.clone()).unwrap();
    assert_eq!(typed, PowerNote::Policy(n[0].clone()));
    assert!(config_text(&t).contains("brightness = 55"));
    assert_eq!(get(&t).await.policy.brightness, Some(55));

    let fx = gaps1("ipc_power_set_policy_brightness_clear.json");
    let sets = policy_sets(&t).len();
    let r = ok(&t, "power.set_policy", fx["params"].clone()).await;
    assert_eq!(r, fx["result"]);
    assert_eq!(policy_sets(&t).len(), sets + 1);
    assert_eq!(
        policy_sets(&t).last().unwrap().brightness,
        None,
        "omitted while null"
    );
    assert_eq!(
        simpower::brightness(&t.sim),
        Some(55),
        "the keyboard keeps its level"
    );
    let n = policy_notes(&mut notes);
    assert_eq!((n.len(), n[0].policy.brightness), (1, None));
    // the global slot keeps its own
    assert_eq!(
        ok(&t, "power.get", json!({"slot": "global"})).await["policy"]["brightness"],
        70
    );

    let fx = gaps1("ipc_power_set_policy_brightness_error.json");
    let text = config_text(&t);
    let e = rpc_err(
        call(&t, "power.set_policy", fx["params"].clone()).await,
        code::INVALID_PARAMS,
        Some("brightness"),
    );
    assert_eq!(e.code, fx["error"]["code"].as_i64().unwrap());
    assert_eq!(e.data, Some(fx["error"]["data"].clone()));
    // after every other key
    rpc_err(
        call(
            &t,
            "power.set_policy",
            json!({"policy": {"brightness": -1, "static_limit_s": 1}}),
        )
        .await,
        code::INVALID_PARAMS,
        Some("static_limit_s"),
    );
    assert_eq!(config_text(&t), text);
    assert_eq!(policy_sets(&t).len(), sets + 1);
    t.t.shutdown().await;
}

/// After every handshake: POLICY_GET, then POLICY_SET (with the slot's brightness when it has one);
/// a firmware that reports `brightness` gets no control SET.
#[tokio::test(start_paused = true)]
async fn policy_get_then_policy_set_after_every_handshake() {
    let t = start("[power.global]\nbrightness = 40\n");
    linked(&t, 1).await;
    let m = methods(&t);
    assert_eq!(m[..2], [method::POLICY_GET, method::POLICY_SET], "{m:?}");
    assert_eq!(policy_sets(&t)[0].brightness, Some(40));
    assert_eq!(simpower::brightness(&t.sim), Some(40));
    // a brightness changed on the keyboard with no computer attached is replaced at the next
    // handshake by the slot's (one owner, no fight)
    t.sim
        .update(|s| s.settings.insert("brightness".into(), Value::from(90u64)));
    let n = methods(&t).len();
    t.sim.restart();
    linked(&t, 2).await;
    let m = methods(&t);
    assert_eq!(
        m[n..n + 2],
        [method::POLICY_GET, method::POLICY_SET],
        "{m:?}"
    );
    assert_eq!(simpower::brightness(&t.sim), Some(40));
    assert_eq!(
        control_sets(&t),
        0,
        "the firmware knows the key: no control SET"
    );
    t.t.shutdown().await;
}

/// A firmware before the key (no `brightness` in its POLICY_GET): after each POLICY_SET whose
/// policy in effect has a brightness, control SET `brightness` with it; none while it is null.
#[tokio::test(start_paused = true)]
async fn a_firmware_without_the_key_gets_control_set_brightness() {
    let t = start_with(
        "[power.global]\nbrightness = 40\n",
        |sim| simpower::set_legacy(sim, true),
        Extensions::default(),
    );
    linked(&t, 1).await;
    assert_eq!(methods(&t)[..2], [method::POLICY_GET, method::POLICY_SET]);
    assert_eq!(
        (control_sets(&t), simpower::brightness(&t.sim)),
        (1, Some(40))
    );

    // each POLICY_SET with a brightness in effect: one control SET after it
    let steps: [(Json, u64, u32); 4] = [
        (json!({"brightness": 25}), 2, 25),
        (json!({"dim_level": 20}), 3, 25),
        (json!({"brightness": null}), 3, 25),
        (json!({"dim_level": 21}), 3, 25),
    ];
    for (patch, sets, level) in steps {
        let n = policy_sets(&t).len();
        ok(&t, "power.set_policy", json!({ "policy": patch })).await;
        assert_eq!(policy_sets(&t).len(), n + 1, "{patch}");
        assert_eq!(
            (control_sets(&t), simpower::brightness(&t.sim)),
            (sets, Some(level)),
            "{patch}"
        );
    }
    t.t.shutdown().await;
}

/// A POLICY_GET that fails (here: never answered) counts as a firmware without the key, and does
/// not fail the handshake's work: POLICY_SET and the control SET still follow.
#[tokio::test(start_paused = true)]
async fn a_failed_policy_get_counts_as_a_firmware_without_the_key() {
    let t = start_with(
        "[power.global]\nbrightness = 35\n",
        |sim| {
            sim.set_faults(Faults {
                slow_requests: vec![(6, method::POLICY_GET, S(3600))],
                ..Faults::default()
            })
        },
        Extensions::default(),
    );
    linked(&t, 1).await;
    assert_eq!(policy_sets(&t).len(), 1);
    assert_eq!(
        (control_sets(&t), simpower::brightness(&t.sim)),
        (1, Some(35))
    );
    t.t.shutdown().await;
}

/// The keyboard's `brightness` handler, called directly: registered at start; `apply(55)` sets the
/// active slot (config written, `{"policy", "scope"}` notified, POLICY_SET sent), ok also when
/// nothing changed; `not a brightness` for anything but an integer 0–100; `could not save` for a
/// read-only config; `refused` when the device refuses the POLICY_SET.
#[tokio::test(start_paused = true)]
async fn the_brightness_handler_applies_to_the_active_slot() {
    let t = start("");
    let reg = settings_device::device_settings(&t.h).unwrap();
    assert!(
        reg.keys().contains(&"brightness") && reg.keys().contains(&"power.override"),
        "{:?}",
        reg.keys()
    );
    assert_eq!(BrightnessSetting.key(), "brightness");
    linked(&t, 1).await;
    let mut notes = feature(&t).subscribe_notes();
    let sets = policy_sets(&t).len();

    BrightnessSetting
        .apply(&t.h, Value::Integer(55))
        .await
        .unwrap();
    assert!(
        config_text(&t).contains("brightness = 55"),
        "{}",
        config_text(&t)
    );
    let n = policy_notes(&mut notes);
    assert_eq!(n.len(), 1);
    assert_eq!(
        serde_json::to_value(PowerNote::Policy(n[0].clone())).unwrap(),
        json!({"policy": policy_with(json!({"brightness": 55})), "scope": "global"})
    );
    assert_eq!(policy_sets(&t).len(), sets + 1);
    assert_eq!(policy_sets(&t).last().unwrap().brightness, Some(55));
    assert_eq!(simpower::brightness(&t.sim), Some(55));
    // the same again: ok, nothing sent or notified
    BrightnessSetting
        .apply(&t.h, Value::Integer(55))
        .await
        .unwrap();
    assert_eq!(policy_sets(&t).len(), sets + 1);
    assert!(policy_notes(&mut notes).is_empty());

    let not = || Err(Rejection(device_setting::NOT_A_BRIGHTNESS.into()));
    for v in [
        Value::text("x"),
        Value::Integer(101),
        Value::Integer(-1),
        Value::Null,
        Value::Bool(true),
        Value::Map(vec![(Value::text("brightness"), Value::Integer(5))]),
    ] {
        assert_eq!(
            BrightnessSetting.apply(&t.h, v.clone()).await,
            not(),
            "{v:?}"
        );
    }
    assert_eq!(policy_sets(&t).len(), sets + 1, "nothing sent");
    assert_eq!(get(&t).await.policy.brightness, Some(55));

    // a configuration that cannot be written: could not save, nothing applied or sent
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = t.cfg_dir.path().to_path_buf();
        let text = config_text(&t);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let r = BrightnessSetting.apply(&t.h, Value::Integer(60)).await;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(r, Err(Rejection(device_setting::COULD_NOT_SAVE.into())));
        assert_eq!(config_text(&t), text);
        assert_eq!(policy_sets(&t).len(), sets + 1);
        assert_eq!(get(&t).await.policy.brightness, Some(55));
        assert!(policy_notes(&mut notes).is_empty());
    }

    // the device refuses the POLICY_SET: refused, the `[power]` section put back (as a value: the
    // restore writes its keys in its own order), nothing applied
    let section = power_section(&t);
    simpower::refuse_policy_set(&t.sim, Some((ErrorCode::Busy, "busy")));
    let r = BrightnessSetting.apply(&t.h, Value::Integer(65)).await;
    assert_eq!(r, Err(Rejection(device_setting::REFUSED.into())));
    assert_eq!(power_section(&t), section);
    assert_eq!(get(&t).await.policy.brightness, Some(55));
    assert!(policy_notes(&mut notes).is_empty());
    assert_eq!(simpower::brightness(&t.sim), Some(55));
    simpower::refuse_policy_set(&t.sim, None);

    // in this computer's scope it is this computer's slot that changes
    ok(
        &t,
        "power.set_policy",
        json!({"policy": {}, "scope": "this_computer"}),
    )
    .await;
    BrightnessSetting
        .apply(&t.h, Value::Integer(20))
        .await
        .unwrap();
    assert_eq!(get(&t).await.policy.brightness, Some(20));
    assert_eq!(
        ok(&t, "power.get", json!({"slot": "global"})).await["policy"]["brightness"],
        55
    );
    assert_eq!(simpower::brightness(&t.sim), Some(20));
    t.t.shutdown().await;
}

/// End to end through the settings_device feature: the keyboard's report of
/// `settings_device_changed_brightness_req` is answered with `settings_device_changed_ok_rsp`'s
/// payload and puts 55 in the active slot (with the notification); `{"key": "brightness", "value":
/// 101}` is answered with exactly `gaps1_control_changed_brightness_refused_rsp`'s.
#[tokio::test(start_paused = true)]
async fn the_keyboard_report_reaches_the_policy() {
    let t = start("");
    linked(&t, 1).await;
    let mut notes = feature(&t).subscribe_notes();
    let changed = m80d::features::settings_device::wire::CHANGED;
    let r = t
        .sim
        .request_raw(
            0,
            changed,
            vector("settings-device", "settings_device_changed_brightness_req"),
        )
        .await
        .unwrap();
    assert_eq!((r.chan, r.kind, r.method), (0, Kind::Rsp, changed));
    assert_eq!(
        r.payload,
        vector("settings-device", "settings_device_changed_ok_rsp")
    );
    assert_eq!(get(&t).await.policy.brightness, Some(55));
    let n = policy_notes(&mut notes);
    assert_eq!(
        (n.len(), n[0].policy.brightness, n[0].scope),
        (1, Some(55), Scope::Global)
    );

    let bad = Value::Map(vec![
        (Value::text("key"), Value::text("brightness")),
        (Value::text("value"), Value::Integer(101)),
    ])
    .to_canonical();
    let r = t.sim.request_raw(0, changed, bad).await.unwrap();
    assert_eq!(
        r.payload,
        vector("gaps1", "gaps1_control_changed_brightness_refused_rsp")
    );
    assert_eq!(get(&t).await.policy.brightness, Some(55));
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Row 9: clear ghosting

/// `power.refresh` → `{}` and one pass; again during the pass → -32001 `busy`; the display not on →
/// -32001 as `ipc_power_refresh_not_on_error.json`; a firmware before REFRESH → -32003 as
/// `ipc_power_refresh_old_firmware_error.json`; not linked → -32000.
#[tokio::test(start_paused = true)]
async fn power_refresh_and_its_errors() {
    let t = start("");
    linked(&t, 1).await;
    let fx = gaps1("ipc_power_refresh.json");
    assert_eq!(
        ok(&t, "power.refresh", fx["params"].clone()).await,
        fx["result"]
    );
    assert_eq!(simpower::refresh_count(&t.sim), 1);
    let e = rpc_err(
        call(&t, "power.refresh", Json::Null).await,
        code::DEVICE_ERROR,
        None,
    );
    assert_eq!(e.data.as_ref().unwrap()["device_code"], 3);
    assert_eq!(e.data.as_ref().unwrap()["device_msg"], "busy");
    assert_eq!(simpower::refresh_count(&t.sim), 1);

    sleep(S(2)).await;
    ok(&t, "power.override", json!({"mode": "sleep"})).await;
    assert_eq!(simpower::display(&t.sim).0, DisplayState::Off);
    let fx = gaps1("ipc_power_refresh_not_on_error.json");
    let e = rpc_err(
        call(&t, "power.refresh", Json::Null).await,
        code::DEVICE_ERROR,
        None,
    );
    assert_eq!(e.code, fx["error"]["code"].as_i64().unwrap());
    assert_eq!(e.data, Some(fx["error"]["data"].clone()));
    assert_eq!(e.message, fx["error"]["message"].as_str().unwrap());
    assert_eq!(simpower::refresh_count(&t.sim), 1);

    simpower::set_legacy(&t.sim, true);
    let fx = gaps1("ipc_power_refresh_old_firmware_error.json");
    let e = rpc_err(
        call(&t, "power.refresh", Json::Null).await,
        code::UNSUPPORTED,
        None,
    );
    assert_eq!(e.code, fx["error"]["code"].as_i64().unwrap());
    assert_eq!(e.message, fx["error"]["message"].as_str().unwrap());

    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    rx.wait_for(|s| s.linked().is_none()).await.unwrap();
    rpc_err(
        call(&t, "power.refresh", Json::Null).await,
        code::NOT_LINKED,
        None,
    );
    t.t.shutdown().await;
}

/// A keyboard without the `power` capability: `power.refresh` → -32003, nothing sent.
#[tokio::test(start_paused = true)]
async fn power_refresh_without_the_power_capability() {
    let mut ext = Extensions::default();
    let (_fake, source) = FakeIdle::new(POLLED);
    ext.insert::<Box<dyn IdleSource>>(source);
    let t = common::start_ext(|sc| sc.caps.retain(|c| c != "power"), |_| {}, ext);
    t.linked(1).await;
    rpc_err(
        m80d::ipc::dispatch(&t.h, "power.refresh", None).await,
        code::UNSUPPORTED,
        None,
    );
    assert_eq!(t.sim.with(|s| s.count(6, method::REFRESH)), 0);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Row 4: the activity kind `display`

fn display_entries(t: &T) -> Vec<Entry> {
    activity(&t.h)
        .unwrap()
        .recent(200)
        .into_iter()
        .filter(|e| e.kind == "display")
        .rev()
        .collect()
}

async fn until_display_entries(t: &T, n: usize) -> Vec<Entry> {
    timeout(S(600), async {
        loop {
            let v = display_entries(t);
            if v.len() >= n {
                return v;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{n} display entries: {:?}", display_entries(t)))
}

/// A DISPLAY event as the device sends it, handed to the feature.
fn display_evt(t: &T, state: DisplayState, why: &str) {
    let payload = DisplayEvt {
        state,
        why: why.into(),
        t_ms: 1,
    }
    .encode();
    feature(t).on_event(&t.h, &Frame::new(6, Kind::Evt, 0, method::DISPLAY, payload));
}

/// `display` entries for a DISPLAY to `on` from `off` (the sim's touch) and to `ambient` by the
/// static watchdog (which m80-sim does not model: the event is handed to the feature as the device
/// sends it), as the examples of `activity_kinds.json`; none for on → dim, dim → off, nor for `on`
/// from `dim`.
#[tokio::test(start_paused = true)]
async fn display_entries_for_waking_and_the_screen_protector() {
    let t = start("");
    linked(&t, 1).await;
    // on → dim → off by the host's idle reports: nothing recorded
    t.fake.set_idle(S(150));
    t.sim_until("dim", |s| ps(s).display == DisplayState::Dim)
        .await;
    t.fake.set_idle(S(1000));
    t.sim_until("off", |s| ps(s).display == DisplayState::Off)
        .await;
    timeout(S(60), async {
        while get(&t).await.display.is_none_or(|d| d.state != "off") {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert!(display_entries(&t).is_empty(), "{:?}", display_entries(&t));
    // a touch wakes it: "Screen woke" from off
    assert!(simpower::touch(&t.sim).woke);
    let v = until_display_entries(&t, 1).await;
    // the screen protector takes over, then a touch wakes it from ambient
    display_evt(&t, DisplayState::Ambient, "static_watchdog");
    display_evt(&t, DisplayState::On, "touch");
    // dim, and on again from dim: not recorded
    display_evt(&t, DisplayState::Dim, "timer");
    display_evt(&t, DisplayState::On, "touch");
    // ambient for another reason (always-on clock): not recorded
    display_evt(&t, DisplayState::Ambient, "timer");
    let v2 = display_entries(&t);
    assert_eq!(v2.len(), 3, "{v2:?}");
    assert_eq!(v2[0], v[0]);
    let examples = gaps1("activity_kinds.json")["display"]
        .as_array()
        .unwrap()
        .clone();
    for (e, x) in v2.iter().zip(&examples) {
        assert_eq!(e.kind, "display");
        assert_eq!(e.title, x["title"].as_str().unwrap(), "{x}");
        assert_eq!(e.detail, x["detail"].as_str().unwrap(), "{x}");
        assert_eq!(e.data.as_ref(), Some(&x["data"]), "{x}");
    }
    assert_eq!(
        (v2[0].title.as_str(), v2[1].title.as_str()),
        (SCREEN_WOKE, SCREEN_PROTECTOR)
    );
    assert_eq!(v2[2].title, SCREEN_WOKE);
    assert_eq!(
        v2[2].data,
        Some(json!({"state": "on", "from": "ambient", "why": "touch"}))
    );
    t.t.shutdown().await;
}

/// Without the activity feature the power feature records nothing and works as before.
#[tokio::test(start_paused = true)]
async fn without_the_activity_feature_nothing_is_recorded() {
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["activity"]));
    let t = start_with("", |_| {}, ext);
    assert!(activity(&t.h).is_none());
    linked(&t, 1).await;
    ok(&t, "power.override", json!({"mode": "sleep"})).await;
    assert_eq!(simpower::display(&t.sim).0, DisplayState::Off);
    assert!(simpower::touch(&t.sim).woke);
    timeout(S(60), async {
        while get(&t)
            .await
            .display
            .is_none_or(|d| d.state != "on" || d.why != "touch")
        {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    display_evt(&t, DisplayState::Ambient, "static_watchdog");
    assert_eq!(get(&t).await.display.unwrap().state, "ambient");
    assert!(get(&t).await.override_.is_none());
    t.t.shutdown().await;
}
