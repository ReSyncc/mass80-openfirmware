//! time: the clock contract's service side (`docs/contracts/clock/README.md` "On the computer"):
//! R3 (TIME_SET at once when the zone changes or the wall clock jumps, checked every 60 s while
//! linked; `fixtures/resync_cases.json` through the pure decision) with a fake host clock under
//! Tokio's paused clock, R1/R2 unchanged, and R4 (the acknowledgers of the keyboard-wide keys
//! `clock.h12` and `power.unlinked_off_s`), against m80-sim and the contract's vectors.

mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Harness;
use m80_link::LinkState;
use m80_proto::chan::control::{Info, TimeSet};
use m80_proto::{from_hex, Kind, Message, Value as V};
use m80d::features::activity::activity;
use m80d::features::settings_device::DeviceSettingHandler;
use m80d::features::settings_device::{device_settings, SettingsDeviceFeature};
use m80d::features::time::ack::{Acknowledger, KEYBOARD_WIDE_KEYS};
use m80d::features::time::clock::{HostClock, HostClockSource};
use m80d::features::time::resync::{self, Reading, Why, Zone};
use m80d::Extensions;
use serde_json::{json, Value};
use tokio::time::{sleep, timeout, Instant};

const MST: &str = "MST7MDT,M3.2.0,M11.1.0";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixture(name: &str) -> Value {
    let p = root().join("docs/contracts/clock/fixtures").join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// One golden frame of the clock contract's `vectors.json`.
struct Vector {
    chan: u8,
    kind: Kind,
    method: u16,
    payload: Vec<u8>,
}

fn vector(name: &str) -> Vector {
    let all = fixture("vectors.json");
    let e = all
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("no vector {name}"));
    Vector {
        chan: e["chan"].as_u64().unwrap() as u8,
        kind: Kind::from_u8(e["kind"].as_u64().unwrap() as u8).unwrap(),
        method: e["method"].as_u64().unwrap() as u16,
        payload: from_hex(e["payload_hex"].as_str().unwrap()).unwrap(),
    }
}

/// The readable payload of a vector (`wire_examples.json`).
fn example(name: &str) -> Value {
    fixture("wire_examples.json")
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("no example {name}"))["payload"]
        .clone()
}

// ---------------------------------------------------------------------------------------------
// a fake host clock: the wall clock follows Tokio's (paused) clock plus an offset the test moves

#[derive(Debug)]
struct FakeClock {
    origin: Instant,
    base_ms: u64,
    st: Mutex<FakeState>,
}

#[derive(Debug)]
struct FakeState {
    offset_ms: i64,
    tz_min: i32,
    tz: Option<String>,
}

impl FakeClock {
    fn new() -> Arc<FakeClock> {
        Arc::new(FakeClock {
            origin: Instant::now(),
            base_ms: 1_794_500_000_000,
            st: Mutex::new(FakeState {
                offset_ms: 0,
                tz_min: -420,
                tz: Some(MST.into()),
            }),
        })
    }

    /// Moves the wall clock by `ms` (an NTP step, a manual change).
    fn step(&self, ms: i64) {
        self.st.lock().unwrap().offset_ms += ms;
    }

    fn zone(&self, tz_min: i32, tz: Option<&str>) {
        let mut s = self.st.lock().unwrap();
        s.tz_min = tz_min;
        s.tz = tz.map(str::to_owned);
    }
}

impl HostClock for FakeClock {
    fn now(&self) -> TimeSet {
        let s = self.st.lock().unwrap();
        TimeSet {
            unix_ms: (self.base_ms as i64 + self.mono_ms() as i64 + s.offset_ms) as u64,
            tz_min: s.tz_min,
            tz: s.tz.clone(),
        }
    }

    fn mono_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
}

fn start_with_clock(clock: &Arc<FakeClock>) -> Harness {
    let mut ext = Extensions::default();
    ext.insert(HostClockSource(clock.clone()));
    common::start_ext(|_| {}, |_| {}, ext)
}

fn time_sets(t: &Harness) -> Vec<(Instant, TimeSet)> {
    t.sim
        .with(|s| s.time_sets.iter().map(|r| (r.at, r.msg.clone())).collect())
}

fn count(t: &Harness) -> usize {
    t.sim.with(|s| s.time_sets.len())
}

/// Linked, and the handshake's TIME_SET (R1) received.
async fn linked_and_synced(t: &Harness) {
    t.linked(1).await;
    t.sim_until("the handshake's TIME_SET", |s| s.time_sets.len() == 1)
        .await;
}

// ---------------------------------------------------------------------------------------------
// R3: the decision

#[test]
fn resync_cases_through_the_pure_function() {
    let fx = fixture("resync_cases.json");
    assert_eq!(
        fx["constants"]["check_every_s"],
        resync::CHECK_EVERY.as_secs()
    );
    assert_eq!(fx["constants"]["jump_ms"], resync::JUMP_MS);
    let zone = |v: &Value| Zone {
        tz_min: v["tz_min"].as_i64().unwrap() as i32,
        tz: v["tz"].as_str().map(str::to_owned),
    };
    let reading = |v: &Value| Reading {
        wall_ms: v["wall_ms"].as_u64().unwrap(),
        mono_ms: v["mono_ms"].as_u64().unwrap(),
    };
    let cases = fx["cases"].as_array().unwrap();
    assert!(cases.len() >= 10);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let got = resync::decide(
            Some(&zone(&c["last_sent"])),
            Some(reading(&c["prev"])),
            reading(&c["now"]),
            &zone(&c["now"]),
        );
        assert_eq!(
            got.is_some(),
            c["expect"]["sync"].as_bool().unwrap(),
            "{name}"
        );
        assert_eq!(got.map(Why::as_str), c["expect"]["why"].as_str(), "{name}");
    }
}

// ---------------------------------------------------------------------------------------------
// R1, R2 unchanged; R3 against m80-sim with a paused clock

#[tokio::test(start_paused = true)]
async fn with_a_steady_clock_one_at_the_handshake_and_one_per_interval() {
    let clock = FakeClock::new();
    let t = start_with_clock(&clock);
    linked_and_synced(&t).await;
    let (first, msg) = time_sets(&t)[0].clone();
    // the payload is the host clock's
    assert_eq!((msg.tz_min, msg.tz.as_deref()), (-420, Some(MST)));
    assert!(
        msg.unix_ms.abs_diff(clock.now().unix_ms) < 1_000,
        "{}",
        msg.unix_ms
    );
    sleep(Duration::from_secs(2 * 3600 + 30)).await;
    let all = time_sets(&t);
    assert_eq!(
        all.len(),
        3,
        "the handshake's and two hourly ones, nothing from the checks"
    );
    for (i, (at, _)) in all.iter().enumerate() {
        let d = at.duration_since(first).as_secs();
        assert!(d.abs_diff(3600 * i as u64) <= 1, "TIME_SET #{i} at +{d}s");
    }
    assert_eq!(t.h.link().state().linked().unwrap().generation, 1);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_zone_change_sends_one_time_set_within_61_s() {
    let clock = FakeClock::new();
    let t = start_with_clock(&clock);
    linked_and_synced(&t).await;
    // DST on a computer that sends only an offset: from now on the offset alone
    clock.zone(-420, None);
    sleep(Duration::from_secs(90)).await;
    assert_eq!(count(&t), 2, "the rule went away: one TIME_SET");
    sleep(Duration::from_secs(13)).await;
    // the offset changes
    let changed_at = Instant::now();
    clock.zone(-360, None);
    timeout(
        Duration::from_secs(61),
        t.sim.wait_until(|s| s.time_sets.len() == 3),
    )
    .await
    .expect("a TIME_SET within 61 s of the zone change");
    let (at, msg) = time_sets(&t)[2].clone();
    assert!(at.duration_since(changed_at) <= Duration::from_secs(61));
    assert_eq!((msg.tz_min, msg.tz), (-360, None));
    // and only one
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), 3);
    // travel: a new rule and offset
    clock.zone(-300, Some("EST5EDT,M3.2.0,M11.1.0"));
    sleep(Duration::from_secs(61)).await;
    let all = time_sets(&t);
    assert_eq!(all.len(), 4);
    assert_eq!(all[3].1.tz.as_deref(), Some("EST5EDT,M3.2.0,M11.1.0"));
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), 4);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_5_s_jump_sends_one_and_a_1_5_s_one_none() {
    let clock = FakeClock::new();
    let t = start_with_clock(&clock);
    linked_and_synced(&t).await;
    sleep(Duration::from_secs(10)).await;
    clock.step(1_500);
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), 1, "a 1.5 s step is no jump");
    let stepped_at = Instant::now();
    let wall_before = clock.now().unix_ms;
    clock.step(5_000);
    timeout(
        Duration::from_secs(61),
        t.sim.wait_until(|s| s.time_sets.len() == 2),
    )
    .await
    .expect("a TIME_SET within 61 s of the jump");
    let (at, msg) = time_sets(&t)[1].clone();
    let elapsed = at.duration_since(stepped_at).as_millis() as u64;
    assert!(elapsed <= 61_000);
    // the stepped wall clock is sent (± the clocks' ms rounding)
    assert!(
        msg.unix_ms.abs_diff(wall_before + 5_000 + elapsed) <= 2,
        "{}",
        msg.unix_ms
    );
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), 2, "one TIME_SET per jump");
    // set back 3 s: a jump too
    clock.step(-3_000);
    sleep(Duration::from_secs(61)).await;
    assert_eq!(count(&t), 3);
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), 3);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_time_sync_counts_as_sent() {
    let clock = FakeClock::new();
    let t = start_with_clock(&clock);
    linked_and_synced(&t).await;
    // the zone changes and time.sync sends it before the next check: the check then sends nothing
    clock.zone(60, Some("CET-1CEST,M3.5.0,M10.5.0/3"));
    let r = m80d::ipc::dispatch(&t.h, "time.sync", None).await.unwrap();
    assert_eq!(
        (r["tz_min"].as_i64(), r["tz"].as_str()),
        (Some(60), Some("CET-1CEST,M3.5.0,M10.5.0/3"))
    );
    assert_eq!(count(&t), 2);
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), 2);
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn nothing_while_unlinked() {
    let clock = FakeClock::new();
    let t = start_with_clock(&clock);
    linked_and_synced(&t).await;
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(
        Duration::from_secs(120),
        rx.wait_for(|s| !matches!(s, LinkState::Linked(_))),
    )
    .await
    .expect("the link drops")
    .unwrap();
    let before = count(&t);
    clock.zone(-300, Some("EST5EDT,M3.2.0,M11.1.0"));
    clock.step(60_000);
    sleep(Duration::from_secs(600)).await;
    assert_eq!(count(&t), before, "no TIME_SET while unlinked");
    // back: the handshake's TIME_SET carries the new zone, and no check sends another for it
    t.sim.set_online(true);
    t.linked(2).await;
    t.sim_until("the new handshake's TIME_SET", |s| {
        s.time_sets.len() == before + 1
    })
    .await;
    assert_eq!(time_sets(&t)[before].1.tz_min, -300);
    sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&t), before + 1);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// R4: the acknowledgers

#[tokio::test]
async fn the_keyboard_wide_keys_are_acknowledged_and_nothing_is_stored() {
    let t = common::start(|_| {}, |_| {});
    let reg = device_settings(&t.h).expect("the settings_device feature");
    for k in KEYBOARD_WIDE_KEYS {
        assert!(reg.keys().contains(&k), "{k}: {:?}", reg.keys());
    }
    let keys = m80d::ipc::dispatch(&t.h, "settings_device.get", None)
        .await
        .unwrap()["keys"]
        .clone();
    for k in KEYBOARD_WIDE_KEYS {
        assert!(keys.as_array().unwrap().contains(&json!(k)), "{keys}");
    }
    // apply checks nothing and stores nothing
    let config = t.private.config_path();
    let before = std::fs::read(&config).ok();
    for (key, v) in [
        ("clock.h12", V::Bool(true)),
        ("clock.h12", V::Bool(false)),
        ("power.unlinked_off_s", V::Integer(900)),
        ("power.unlinked_off_s", V::Integer(0)),
        ("power.unlinked_off_s", V::text("anything")),
    ] {
        assert_eq!(
            Acknowledger(key).apply(&t.h, v.clone()).await,
            Ok(()),
            "{key} {v:?}"
        );
    }
    assert_eq!(
        std::fs::read(&config).ok(),
        before,
        "the config file is untouched"
    );
    t.shutdown().await;
}

#[tokio::test]
async fn a_report_from_the_keyboard_is_answered_ok_with_the_contracts_frames() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let sd = t.h.feature::<SettingsDeviceFeature>().unwrap();
    let mut reports = sd.subscribe_reports();
    let ok = vector("clock_changed_h12_rsp");
    for name in ["clock_changed_h12_req", "clock_changed_unlinked_off_req"] {
        let req = vector(name);
        assert_eq!(
            (req.chan, req.kind, req.method),
            (0, Kind::Req, 8),
            "{name}"
        );
        let t0 = wall_ms();
        let f = t
            .sim
            .request_raw(req.chan, req.method, req.payload.clone())
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let t1 = wall_ms();
        assert_eq!((f.kind, f.method), (ok.kind, ok.method), "{name}");
        assert_eq!(f.payload, ok.payload, "{name}: answered {{\"ok\": true}}");
        let n = timeout(Duration::from_secs(30), reports.recv())
            .await
            .unwrap()
            .unwrap();
        let n = serde_json::to_value(n).unwrap();
        let tm = n["t_ms"].as_u64().unwrap();
        assert!((t0..=t1).contains(&tm), "{name}: t_ms {tm}");
        let p = example(name);
        assert_eq!(
            (&n["key"], &n["value"], &n["outcome"], &n["reason"]),
            (&p["key"], &p["value"], &json!("ok"), &Value::Null)
        );
        if name == "clock_changed_h12_req" {
            // the contract's notification (t_ms aside)
            let mut fx = fixture("ipc_settings_device_notification_h12.json");
            fx["t_ms"] = n["t_ms"].clone();
            assert_eq!(n, fx);
        }
    }
    // the activity history says what changed (kind keyboard_setting, outcome ok)
    if let Some(a) = activity(&t.h) {
        let recent = a.recent(10);
        let titles: Vec<&str> = recent.iter().map(|e| e.title.as_str()).collect();
        assert!(
            titles.contains(&"clock.h12 changed on the keyboard"),
            "{titles:?}"
        );
        assert!(
            titles.contains(&"power.unlinked_off_s changed on the keyboard"),
            "{titles:?}"
        );
    }
    let recent = sd.get().recent;
    assert!(recent
        .iter()
        .take(2)
        .all(|r| serde_json::to_value(r).unwrap()["outcome"] == "ok"));
    t.shutdown().await;
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------------------------
// the contract's vectors, where the service meets them

#[test]
fn info_clock_passes_through_as_an_extra_key() {
    for name in [
        "clock_info_rsp_none",
        "clock_info_rsp_kept",
        "clock_info_rsp_synced",
    ] {
        let v = vector(name);
        assert_eq!((v.chan, v.kind, v.method), (0, Kind::Rsp, 4), "{name}");
        let info = Info::decode(&v.payload).unwrap_or_else(|e| panic!("{name}: {e}"));
        let clock = info
            .extra
            .iter()
            .find(|(k, _)| k == "clock")
            .map(|(_, v)| m80d::convert::cbor_to_json(v))
            .unwrap_or_else(|| panic!("{name}: no extra clock"));
        assert_eq!(clock, example(name)["clock"], "{name}");
    }
    // the status fixture's part has the shape INFO gives it
    let st = fixture("ipc_status_clock.json")["result"]["link"]["device"]["status"]["extra"]
        ["clock"]
        .clone();
    let synced = example("clock_info_rsp_synced")["clock"].clone();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&st), keys(&synced));
    assert_eq!(st["state"], "synced");
}

#[test]
fn time_set_answers_and_the_changed_payloads_are_the_wire_examples() {
    let rsp = vector("clock_time_set_rsp");
    assert_eq!((rsp.kind, rsp.method), (Kind::Rsp, 3));
    assert_eq!(
        V::decode(&rsp.payload).unwrap(),
        V::Map(vec![]),
        "the answer {{}}"
    );
    let before_floor = vector("clock_time_set_before_floor");
    let ts = TimeSet::decode(&before_floor.payload).unwrap();
    let ex = example("clock_time_set_before_floor");
    assert_eq!(ts.unix_ms, ex["unix_ms"].as_u64().unwrap());
    assert_eq!(i64::from(ts.tz_min), ex["tz_min"].as_i64().unwrap());
    for name in [
        "clock_changed_h12_req",
        "clock_changed_unlinked_off_req",
        "clock_changed_h12_rsp",
    ] {
        let v = vector(name);
        let decoded = m80d::convert::cbor_to_json(&V::decode(&v.payload).unwrap());
        assert_eq!(decoded, example(name), "{name}");
    }
}
