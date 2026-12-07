//! settings_device: the m80d feature against m80-sim (real clock). The device side is driven with
//! `Sim::request_raw(0, 8, payload)` (control method 8 CHANGED); handlers are fakes registered through the
//! seam. Covers the service acceptance tests of `docs/contracts/settings-device/README.md` and loads the
//! contract's fixtures and golden vectors (`docs/contracts/settings-device/fixtures/`).

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Harness;
use m80_ipc::api::settings_device::{Outcome, Report, SettingsDeviceState};
use m80_link::LinkError;
use m80_proto::msg::{ErrPayload, ErrorCode, Message};
use m80_proto::{from_hex, Frame, Kind, Value as V};
use m80d::convert::{cbor_to_json, json_to_cbor};
use m80d::feature::BoxFuture;
use m80d::features::settings_device::wire::{self, Answer};
use m80d::features::settings_device::{
    device_settings, DeviceSettingHandler, Rejection, SettingsDeviceFeature, QUEUE,
};
use m80d::{Extensions, ServiceHandle, WithoutFeatures};
use serde_json::{json, Value};
use tokio::sync::{Notify, Semaphore};
use tokio::time::{timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;

// ---------------------------------------------------------------------------------------------
// fixtures

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/contracts/settings-device/fixtures")
}

fn fixture(name: &str) -> Value {
    let p = fixtures().join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap()
}

/// One golden frame of `vectors.json`.
#[derive(Debug, Clone)]
struct Vector {
    name: String,
    chan: u8,
    kind: Kind,
    seq: u16,
    method: u16,
    payload: Vec<u8>,
    wire: Vec<u8>,
}

fn vectors() -> Vec<Vector> {
    let v = fixture("vectors.json");
    v.as_array()
        .unwrap()
        .iter()
        .map(|e| Vector {
            name: e["name"].as_str().unwrap().to_owned(),
            chan: e["chan"].as_u64().unwrap() as u8,
            kind: Kind::from_u8(e["kind"].as_u64().unwrap() as u8).unwrap(),
            seq: e["seq"].as_u64().unwrap() as u16,
            method: e["method"].as_u64().unwrap() as u16,
            payload: from_hex(e["payload_hex"].as_str().unwrap()).unwrap(),
            wire: from_hex(e["wire_hex"].as_str().unwrap()).unwrap(),
        })
        .collect()
}

fn vector(name: &str) -> Vector {
    vectors()
        .into_iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no vector {name}"))
}

/// The canonical CBOR of a fixture's JSON payload.
fn cbor(json: &Value) -> Vec<u8> {
    json_to_cbor(json).unwrap().to_canonical()
}

fn changed(key: &str, value: V) -> Vec<u8> {
    V::Map(vec![
        (V::text("key"), V::text(key)),
        (V::text("value"), value),
    ])
    .to_canonical()
}

// ---------------------------------------------------------------------------------------------
// fake handlers

/// What the fakes did, in order, with when.
#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<(String, Instant)>>>);

impl Journal {
    fn push(&self, s: String) {
        self.0.lock().unwrap().push((s, Instant::now()));
    }
    fn names(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(s, _)| s.clone())
            .collect()
    }
    fn at(&self, s: &str) -> Instant {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(n, _)| n == s)
            .unwrap_or_else(|| panic!("{s} not in the journal"))
            .1
    }
}

type Decide = Arc<dyn Fn(&V) -> Result<(), Rejection> + Send + Sync>;

/// A handler: journals `<key>:start:<value>`, waits for its gate and its delay, decides, journals
/// `<key>:end`; `<key>:dropped` if its apply was cancelled before it ended.
struct Fake {
    key: &'static str,
    delay: Duration,
    gate: Option<(Arc<Semaphore>, Arc<Notify>)>,
    journal: Journal,
    decide: Decide,
}

impl Fake {
    fn new(key: &'static str, journal: &Journal) -> Fake {
        Fake {
            key,
            delay: Duration::ZERO,
            gate: None,
            journal: journal.clone(),
            decide: Arc::new(|_| Ok(())),
        }
    }
    fn delay(mut self, d: Duration) -> Fake {
        self.delay = d;
        self
    }
    /// Waits for a permit of `gate` (taken for good); `entered` is notified when it starts waiting.
    fn gate(mut self, gate: &Arc<Semaphore>, entered: &Arc<Notify>) -> Fake {
        self.gate = Some((gate.clone(), entered.clone()));
        self
    }
    fn decide(mut self, f: impl Fn(&V) -> Result<(), Rejection> + Send + Sync + 'static) -> Fake {
        self.decide = Arc::new(f);
        self
    }
}

fn show(v: &V) -> String {
    match v {
        V::Text(t) => t.clone(),
        other => cbor_to_json(other).to_string(),
    }
}

struct DropMark {
    journal: Journal,
    name: String,
    armed: bool,
}

impl Drop for DropMark {
    fn drop(&mut self) {
        if self.armed {
            self.journal.push(self.name.clone());
        }
    }
}

impl DeviceSettingHandler for Fake {
    fn key(&self) -> &'static str {
        self.key
    }
    fn apply<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        value: V,
    ) -> BoxFuture<'a, Result<(), Rejection>> {
        Box::pin(async move {
            self.journal
                .push(format!("{}:start:{}", self.key, show(&value)));
            let mut mark = DropMark {
                journal: self.journal.clone(),
                name: format!("{}:dropped", self.key),
                armed: true,
            };
            if let Some((gate, entered)) = &self.gate {
                entered.notify_one();
                gate.acquire().await.unwrap().forget();
            }
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            let r = (self.decide)(&value);
            mark.armed = false;
            self.journal.push(format!("{}:end", self.key));
            r
        })
    }
}

/// Sim + service without the features that own the contract's keys (`theme`, `power`): the
/// fake handlers registered here for `theme` and `power.override` take their place (the seam
/// refuses a second handler for a key). The real handlers behind this feature are tested in
/// `tests/seams.rs`. The core `time` feature cannot be left out: its acknowledgers of the
/// keyboard-wide keys ([`TIME_KEYS`]) are always registered.
fn start() -> Harness {
    let mut e = Extensions::default();
    e.insert(WithoutFeatures(vec!["theme", "power"]));
    common::start_ext(|_| {}, |_| {}, e)
}

/// The keys the core `time` feature acknowledges (`docs/contracts/clock/README.md` R4).
const TIME_KEYS: [&str; 2] = ["clock.h12", "power.unlinked_off_s"];

/// `keys` without [`TIME_KEYS`].
fn without_time_keys(keys: &Value) -> Value {
    keys.as_array()
        .unwrap()
        .iter()
        .filter(|k| !TIME_KEYS.iter().any(|t| k.as_str() == Some(t)))
        .cloned()
        .collect()
}

fn register(t: &Harness, f: impl DeviceSettingHandler) {
    device_settings(&t.h)
        .expect("the settings_device feature is registered")
        .register(Arc::new(f))
        .unwrap();
}

fn feature(t: &Harness) -> &SettingsDeviceFeature {
    t.h.feature::<SettingsDeviceFeature>().unwrap()
}

/// A CHANGED from the simulated device.
async fn send(t: &Harness, payload: Vec<u8>) -> Result<Frame, LinkError> {
    t.sim.request_raw(0, wire::CHANGED, payload).await
}

/// The answer is the RSP `{"ok": true}`, byte for byte the contract's.
#[track_caller]
fn assert_ok(r: &Result<Frame, LinkError>) {
    let f = r.as_ref().expect("an RSP");
    assert_eq!((f.chan, f.kind, f.method), (0, Kind::Rsp, 8));
    assert_eq!(f.payload, vector("settings_device_changed_ok_rsp").payload);
}

#[track_caller]
fn assert_rejected(r: &Result<Frame, LinkError>, reason: &str) {
    let f = r.as_ref().expect("an RSP");
    assert_eq!((f.chan, f.kind, f.method), (0, Kind::Rsp, 8));
    let v = V::decode_exact(&f.payload).unwrap();
    assert_eq!(cbor_to_json(&v), json!({"ok": false, "reason": reason}));
    assert_eq!(f.payload, Answer::Rejected(reason.into()).payload());
}

#[track_caller]
fn assert_err(r: &Result<Frame, LinkError>, code: ErrorCode, msg: &str) {
    match r {
        Err(LinkError::Remote { code: c, msg: m }) => assert_eq!((*c, m.as_str()), (code, msg)),
        other => panic!("expected ERR {code:?} {msg:?}, got {other:?}"),
    }
}

fn recent(t: &Harness) -> Vec<Report> {
    feature(t).get().recent
}

// ---------------------------------------------------------------------------------------------
// the wire: every vector, typed

#[test]
fn request_vectors_decode_to_their_key_and_value() {
    let files = [
        ("settings_device_changed_theme_req", "changed_theme.json"),
        ("settings_device_changed_awake_req", "changed_awake.json"),
        ("settings_device_changed_sleep_req", "changed_sleep.json"),
        ("settings_device_changed_none_req", "changed_none.json"),
        (
            "settings_device_changed_brightness_req",
            "changed_brightness.json",
        ),
    ];
    let reqs: Vec<Vector> = vectors()
        .into_iter()
        .filter(|v| v.kind == Kind::Req)
        .collect();
    assert_eq!(reqs.len(), files.len(), "every request vector is checked");
    for v in reqs {
        let file = files
            .iter()
            .find(|(n, _)| *n == v.name)
            .unwrap_or_else(|| panic!("request vector {} has no fixture here", v.name))
            .1;
        let fx = fixture(file);
        assert_eq!(
            (v.chan, v.kind as u8, v.method),
            (0, 0, wire::CHANGED),
            "{}",
            v.name
        );
        assert_eq!(
            (
                fx["chan"].as_u64(),
                fx["kind"].as_u64(),
                fx["method"].as_u64()
            ),
            (Some(0), Some(0), Some(8))
        );
        assert_eq!(v.payload, cbor(&fx["payload"]), "{} vs {file}", v.name);
        let c = wire::decode(&v.payload).unwrap();
        assert_eq!(c.key, fx["payload"]["key"].as_str().unwrap(), "{}", v.name);
        assert_eq!(cbor_to_json(&c.value), fx["payload"]["value"], "{}", v.name);
    }
    // the typed values the handlers are given
    let theme = wire::decode(&vector("settings_device_changed_theme_req").payload).unwrap();
    assert_eq!(theme.value, V::text("paper"));
    let b = wire::decode(&vector("settings_device_changed_brightness_req").payload).unwrap();
    assert_eq!((b.key.as_str(), b.value), ("brightness", V::Integer(55)));
    let awake = wire::decode(&vector("settings_device_changed_awake_req").payload).unwrap();
    assert_eq!(awake.value.get("mode"), Some(&V::text("awake")));
    assert_eq!(awake.value.get("for_s"), Some(&V::Integer(3600)));
}

#[test]
fn answers_encode_byte_for_byte_to_the_vectors() {
    let answers: Vec<Vector> = vectors()
        .into_iter()
        .filter(|v| v.kind != Kind::Req)
        .collect();
    assert_eq!(answers.len(), 6, "every answer vector is checked");
    for v in answers {
        let payload = match v.name.as_str() {
            "settings_device_changed_ok_rsp" => Answer::Ok.payload(),
            "settings_device_changed_rejected_rsp" => Answer::rejected("unknown theme").payload(),
            "settings_device_changed_unknown_key_err" => Answer::UnknownKey.payload(),
            "settings_device_changed_bad_payload_err" => Answer::BadPayload("key").payload(),
            "settings_device_changed_busy_err" => Answer::Busy.payload(),
            // ERR 1 is the core's answer when no feature serves CHANGED (a service before this contract)
            "settings_device_changed_old_service_err" => {
                ErrPayload::new(ErrorCode::UnknownMethod, "unknown method").encode()
            }
            other => panic!("answer vector {other} is not checked here"),
        };
        assert_eq!(payload, v.payload, "{}", v.name);
        let f = Frame::new(v.chan, v.kind, v.seq, v.method, payload);
        assert_eq!(f.encode().unwrap(), v.wire, "{}", v.name);
    }
    for (a, name) in [
        (Answer::Ok, "settings_device_changed_ok_rsp"),
        (
            Answer::rejected("unknown theme"),
            "settings_device_changed_rejected_rsp",
        ),
        (
            Answer::UnknownKey,
            "settings_device_changed_unknown_key_err",
        ),
        (
            Answer::BadPayload("key"),
            "settings_device_changed_bad_payload_err",
        ),
        (Answer::Busy, "settings_device_changed_busy_err"),
    ] {
        assert_eq!(a.kind(), vector(name).kind, "{name}");
    }
    // the JSON answer fixtures are the same payloads
    for (file, a) in [
        ("answer_ok.json", Answer::Ok),
        ("answer_rejected.json", Answer::rejected("unknown theme")),
        ("answer_unknown_key.json", Answer::UnknownKey),
    ] {
        let fx = fixture(file);
        assert_eq!(fx["kind"].as_u64(), Some(a.kind() as u64), "{file}");
        assert_eq!(
            (fx["chan"].as_u64(), fx["method"].as_u64()),
            (Some(0), Some(8))
        );
        assert_eq!(cbor(&fx["payload"]), a.payload(), "{file}");
    }
    let fx = fixture("answer_old_service.json");
    assert_eq!(
        cbor(&fx["payload"]),
        ErrPayload::new(ErrorCode::UnknownMethod, "unknown method").encode()
    );
}

// ---------------------------------------------------------------------------------------------
// applying reports through the simulated device

#[tokio::test]
async fn theme_reports_are_applied_and_answered() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    let long = format!("a{}bb", "€".repeat(19));
    assert_eq!(long.len(), 60);
    let long2 = long.clone();
    register(
        &t,
        Fake::new("theme", &j).decide(move |v| match v.as_text() {
            Some("paper") => Ok(()),
            Some("long") => Err(Rejection(long2.clone())),
            _ => Err(Rejection("unknown theme".into())),
        }),
    );

    // the vector's payload: apply("paper") → {"ok": true}
    let r = send(&t, vector("settings_device_changed_theme_req").payload).await;
    assert_ok(&r);
    assert_eq!(j.names(), ["theme:start:paper", "theme:end"]);

    // Rejection("unknown theme") → byte for byte the rejected vector
    let r = send(&t, changed("theme", V::text("sunset"))).await;
    assert_rejected(&r, "unknown theme");
    assert_eq!(
        r.unwrap().payload,
        vector("settings_device_changed_rejected_rsp").payload
    );

    // a 60-byte reason is cut to ≤ 48 bytes at a character boundary: "a" + 15 × "€" (46 bytes)
    let r = send(&t, changed("theme", V::text("long"))).await;
    let cut = format!("a{}", "€".repeat(15));
    assert_eq!(cut.len(), 46);
    assert_rejected(&r, &cut);

    // no handler for the key → ERR 4 "unknown key" (brightness in v1)
    let r = send(&t, vector("settings_device_changed_brightness_req").payload).await;
    assert_err(&r, ErrorCode::NotFound, "unknown key");

    // {"value": 1} without key → ERR 2 "key"; a 300-byte value → ERR 2 "value"
    let no_key = V::Map(vec![(V::text("value"), V::Integer(1))]).to_canonical();
    assert_err(&send(&t, no_key).await, ErrorCode::BadPayload, "key");
    let big = V::text("x".repeat(297));
    assert_eq!(big.to_canonical().len(), 300);
    assert_err(
        &send(&t, changed("theme", big)).await,
        ErrorCode::BadPayload,
        "value",
    );
    // more bad payloads: not a map, a key that is not text or breaks the rule, no value
    for (p, field) in [
        (V::text("theme").to_canonical(), "key"),
        (changed("Theme", V::text("paper")), "key"),
        (
            V::Map(vec![
                (V::text("key"), V::Integer(7)),
                (V::text("value"), V::Null),
            ])
            .to_canonical(),
            "key",
        ),
        (
            V::Map(vec![(V::text("key"), V::text("theme"))]).to_canonical(),
            "value",
        ),
    ] {
        assert_err(&send(&t, p).await, ErrorCode::BadPayload, field);
    }
    // none of these reached the handler
    assert_eq!(
        j.names(),
        [
            "theme:start:paper",
            "theme:end",
            "theme:start:sunset",
            "theme:end",
            "theme:start:long",
            "theme:end"
        ]
    );

    // the report log, newest first
    let log = recent(&t);
    let outcomes: Vec<(String, Outcome, Option<String>)> = log
        .iter()
        .map(|r| (r.key.clone(), r.outcome, r.reason.clone()))
        .collect();
    let o = |k: &str, out, reason: Option<&str>| (k.to_owned(), out, reason.map(str::to_owned));
    assert_eq!(
        outcomes,
        [
            o("theme", Outcome::BadPayload, None),
            o("", Outcome::BadPayload, None),
            o("Theme", Outcome::BadPayload, None),
            o("", Outcome::BadPayload, None),
            o("theme", Outcome::BadPayload, None),
            o("", Outcome::BadPayload, None),
            o("brightness", Outcome::UnknownKey, None),
            o("theme", Outcome::Rejected, Some(&cut)),
            o("theme", Outcome::Rejected, Some("unknown theme")),
            o("theme", Outcome::Ok, None),
        ]
    );
    // values in the JSON mapping; null where there was none
    assert_eq!(log[0].value, Value::Null, "no value");
    assert_eq!(log[2].value, json!("paper"));
    assert_eq!(log[3].value, Value::Null, "not a map: nothing readable");
    assert_eq!(log[4].value, json!("x".repeat(297)));
    assert_eq!(log[5].value, json!(1), "{{\"value\": 1}} keeps its value");
    assert_eq!(log[6].value, json!(55));
    assert_eq!(log[9].value, json!("paper"));
    assert!(log.windows(2).all(|w| w[0].t_ms >= w[1].t_ms));
    t.shutdown().await;
}

#[tokio::test]
async fn reports_are_applied_one_at_a_time_in_arrival_order() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    register(
        &t,
        Fake::new("slow.a", &j).delay(Duration::from_millis(1000)),
    );
    register(&t, Fake::new("fast.b", &j));
    register(
        &t,
        Fake::new("slow.c", &j).delay(Duration::from_millis(300)),
    );
    register(&t, Fake::new("fast.d", &j));
    // Written in this order (join! polls its branches in order the first time, and a request's first
    // poll queues its frame), so they arrive in this order.
    let timed = |key: &'static str| {
        let t = &t;
        async move {
            let r = send(t, changed(key, V::Integer(1))).await;
            (r, Instant::now())
        }
    };
    let ((ra, _), (rb, tb), (rc, tc), (rd, td)) = tokio::join!(
        timed("slow.a"),
        timed("fast.b"),
        timed("slow.c"),
        timed("fast.d")
    );
    for r in [&ra, &rb, &rc, &rd] {
        assert_ok(r);
    }
    assert_eq!(
        j.names(),
        [
            "slow.a:start:1",
            "slow.a:end",
            "fast.b:start:1",
            "fast.b:end",
            "slow.c:start:1",
            "slow.c:end",
            "fast.d:start:1",
            "fast.d:end"
        ]
    );
    // the slow handlers delayed the next answers (each came back after the slow apply before it ended;
    // when two answers are back before the test looks, join! may see them in either order) ...
    assert!(
        tb >= j.at("slow.a:end"),
        "fast.b answered after slow.a ended"
    );
    assert!(tc >= j.at("slow.c:end") && td >= j.at("slow.c:end"));
    // ... not their order: answered (and logged) in arrival order
    let keys: Vec<String> = recent(&t).into_iter().rev().map(|r| r.key).collect();
    assert_eq!(keys, ["slow.a", "fast.b", "slow.c", "fast.d"]);
    t.shutdown().await;
}

#[tokio::test]
async fn a_handler_taking_3_s_still_gets_its_answer_sent() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    register(&t, Fake::new("slow.key", &j).delay(S(3)));
    let t0 = Instant::now();
    // The device would wait 10 s; the simulator re-sends the same REQ after 2 s, which the service's
    // duplicate suppression ignores while the first one is being applied.
    let r = send(&t, changed("slow.key", V::text("v"))).await;
    assert_ok(&r);
    assert!(t0.elapsed() >= S(3));
    assert_eq!(
        j.names(),
        ["slow.key:start:v", "slow.key:end"],
        "applied once"
    );
    t.shutdown().await;
}

#[tokio::test]
async fn a_second_handler_for_a_key_is_refused() {
    let t = start();
    t.linked(1).await;
    let j1 = Journal::default();
    let j2 = Journal::default();
    let s = device_settings(&t.h).unwrap();
    s.register(Arc::new(Fake::new("theme", &j1))).unwrap();
    assert!(s
        .register(Arc::new(Fake::new("theme", &j2)))
        .unwrap_err()
        .contains("theme"));
    assert!(s.register(Arc::new(Fake::new("Bad-Key", &j2))).is_err());
    assert_eq!(s.keys(), ["clock.h12", "power.unlinked_off_s", "theme"]);
    assert_eq!(
        feature(&t).get().keys,
        ["clock.h12", "power.unlinked_off_s", "theme"]
    );
    // reports go to the first one
    assert_ok(&send(&t, changed("theme", V::text("paper"))).await);
    assert_eq!(j1.names(), ["theme:start:paper", "theme:end"]);
    assert!(j2.names().is_empty());
    t.shutdown().await;
}

#[tokio::test]
async fn a_full_queue_is_answered_busy_and_the_controller_stays_free() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    let gate = Arc::new(Semaphore::new(0));
    let entered = Arc::new(Notify::new());
    register(&t, Fake::new("gate.key", &j).gate(&gate, &entered));
    register(&t, Fake::new("fast.key", &j));

    let first = {
        let sim = t.sim.clone();
        tokio::spawn(async move {
            sim.request_raw(0, 8, changed("gate.key", V::Integer(0)))
                .await
        })
    };
    timeout(S(30), entered.notified())
        .await
        .expect("the gated handler runs");

    // The controller is not held by the handler: a PING is answered meanwhile.
    let ping = t
        .sim
        .request_raw(0, 2, V::text("hi").to_canonical())
        .await
        .unwrap();
    assert_eq!(ping.payload, V::text("hi").to_canonical());

    // QUEUE + 4 more reports while the first is being applied: QUEUE wait, 4 are answered busy at once.
    let extra = 4;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    for i in 0..QUEUE + extra {
        let sim = t.sim.clone();
        let tx = tx.clone();
        tokio::spawn(async move {
            let r = sim
                .request_raw(0, 8, changed("fast.key", V::Integer(i as i128)))
                .await;
            let _ = tx.send(r);
        });
    }
    for _ in 0..extra {
        let r = timeout(S(30), rx.recv()).await.unwrap().unwrap();
        assert_err(&r, ErrorCode::Busy, "busy");
    }
    assert!(rx.try_recv().is_err(), "the queued ones wait for the gate");
    assert_eq!(j.names(), ["gate.key:start:0"]);
    gate.add_permits(1);
    assert_ok(&timeout(S(30), first).await.unwrap().unwrap());
    for _ in 0..QUEUE {
        let r = timeout(S(30), rx.recv()).await.unwrap().unwrap();
        assert_ok(&r);
    }
    let starts = j
        .names()
        .iter()
        .filter(|n| n.starts_with("fast.key:start"))
        .count();
    assert_eq!(starts, QUEUE);
    let log = recent(&t);
    let busy: Vec<&Report> = log.iter().filter(|r| r.outcome == Outcome::Busy).collect();
    assert_eq!(busy.len(), extra);
    assert!(busy
        .iter()
        .all(|r| r.key == "fast.key" && r.reason.is_none()));
    assert_eq!(log.len(), QUEUE + extra + 1);
    t.shutdown().await;
}

#[tokio::test]
async fn a_handler_that_panics_is_answered_busy_and_the_next_report_still_runs() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    register(
        &t,
        Fake::new("bad.key", &j).decide(|_| panic!("handler bug (expected by the test)")),
    );
    register(&t, Fake::new("theme", &j));
    assert_err(
        &send(&t, changed("bad.key", V::Integer(1))).await,
        ErrorCode::Busy,
        "busy",
    );
    assert_ok(&send(&t, changed("theme", V::text("paper"))).await);
    let log = recent(&t);
    assert_eq!(
        (log[1].key.as_str(), log[1].outcome),
        ("bad.key", Outcome::Busy)
    );
    assert_eq!(
        (log[0].key.as_str(), log[0].outcome),
        ("theme", Outcome::Ok)
    );
    t.shutdown().await;
}

#[tokio::test]
async fn shutdown_does_not_wait_for_a_handler() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    let gate = Arc::new(Semaphore::new(0));
    let entered = Arc::new(Notify::new());
    register(&t, Fake::new("gate.key", &j).gate(&gate, &entered));
    let pending = {
        let sim = t.sim.clone();
        tokio::spawn(async move {
            sim.request_raw(0, 8, changed("gate.key", V::Integer(0)))
                .await
        })
    };
    timeout(S(30), entered.notified()).await.unwrap();
    let h = t.h.clone();
    timeout(S(30), t.shutdown())
        .await
        .expect("shutdown does not wait for the gated handler");
    // its apply was cancelled, and the report was answered busy (the device retries)
    assert_eq!(j.names(), ["gate.key:start:0", "gate.key:dropped"]);
    let log = h.feature::<SettingsDeviceFeature>().unwrap().get().recent;
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].key.as_str(), log[0].outcome),
        ("gate.key", Outcome::Busy)
    );
    pending.abort();
}

// ---------------------------------------------------------------------------------------------
// IPC

#[tokio::test]
async fn settings_device_get_answers_without_a_device() {
    let t = start();
    t.sim.set_online(false);
    let v = m80d::ipc::dispatch(&t.h, "settings_device.get", None)
        .await
        .unwrap();
    assert_eq!(v, json!({"keys": TIME_KEYS, "recent": []}));
    let j = Journal::default();
    register(&t, Fake::new("theme", &j));
    register(&t, Fake::new("power.override", &j));
    let v = m80d::ipc::dispatch(&t.h, "settings_device.get", Some(json!({})))
        .await
        .unwrap();
    assert_eq!(
        v,
        json!({"keys": ["clock.h12", "power.override", "power.unlinked_off_s", "theme"], "recent": []})
    );
    t.shutdown().await;
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// `actual` equals the fixture `expected` except `t_ms`, which must lie in `[lo, hi]`.
#[track_caller]
fn assert_report_like(actual: &Value, expected: &Value, lo: u64, hi: u64) {
    let t = actual["t_ms"].as_u64().expect("t_ms");
    assert!((lo..=hi).contains(&t), "t_ms {t} not in [{lo}, {hi}]");
    let mut a = actual.clone();
    a["t_ms"] = expected["t_ms"].clone();
    assert_eq!(&a, expected);
}

#[tokio::test]
async fn ipc_get_and_one_notification_per_answered_report() {
    use m80_ipc::api::Topic;
    use m80_ipc::local::Listener;
    use m80_ipc::Client;
    use tokio_util::sync::CancellationToken;

    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    register(
        &t,
        Fake::new("theme", &j).decide(|v| match v.as_text() {
            Some("paper") => Ok(()),
            _ => Err(Rejection("unknown theme".into())),
        }),
    );
    register(&t, Fake::new("power.override", &j));

    let dir = tempfile::tempdir().unwrap();
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-settings-device-test-{}", std::process::id())
    } else {
        dir.path().join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    let mut c = Client::connect(&path).await.unwrap();
    let mut notes = c.take_notifications().unwrap();
    let topic = Topic::named("settings_device").expect("a registered topic");
    let r = c.subscribe(std::slice::from_ref(&topic)).await.unwrap();
    assert_eq!(r.topics, vec![topic]);

    // the fixture's story: paper applied, sunset refused, brightness unowned
    let t0 = wall_ms();
    assert_ok(&send(&t, vector("settings_device_changed_theme_req").payload).await);
    assert_rejected(
        &send(&t, changed("theme", V::text("sunset"))).await,
        "unknown theme",
    );
    assert_err(
        &send(&t, vector("settings_device_changed_brightness_req").payload).await,
        ErrorCode::NotFound,
        "unknown key",
    );
    let t1 = wall_ms();

    let get = fixture("ipc_settings_device_get.json");
    assert_eq!(get["params"], Value::Null);
    let expected = get["result"]["recent"].as_array().unwrap().clone();
    // nothing on subscribe: the first notification is the first report's; then one per report
    let mut got = vec![];
    for _ in 0..3 {
        let n = timeout(S(30), notes.recv()).await.unwrap().unwrap();
        assert_eq!(n.method, "settings_device");
        got.push(n.params);
    }
    for (n, e) in got.iter().zip(expected.iter().rev()) {
        assert_report_like(n, e, t0, t1);
    }
    assert_report_like(
        &got[1],
        &fixture("ipc_settings_device_notification.json"),
        t0,
        t1,
    );
    // ... and no more
    assert!(timeout(Duration::from_millis(300), notes.recv())
        .await
        .is_err());

    // settings_device.get equals the fixture (t_ms loosely), over the socket and typed
    let v: Value = c.call("settings_device.get", &json!({})).await.unwrap();
    assert_eq!(without_time_keys(&v["keys"]), get["result"]["keys"]);
    let recent = v["recent"].as_array().unwrap();
    assert_eq!(recent.len(), expected.len());
    for (a, e) in recent.iter().zip(expected.iter()) {
        assert_report_like(a, e, t0, t1);
    }
    let typed: SettingsDeviceState = serde_json::from_value(v.clone()).unwrap();
    let fx_typed: SettingsDeviceState = serde_json::from_value(get["result"].clone()).unwrap();
    let own: Vec<&String> = typed
        .keys
        .iter()
        .filter(|k| !TIME_KEYS.contains(&k.as_str()))
        .collect();
    assert_eq!(own, fx_typed.keys.iter().collect::<Vec<_>>());
    assert_eq!(typed.recent[1].outcome, Outcome::Rejected);
    let n: Report =
        serde_json::from_value(fixture("ipc_settings_device_notification.json")).unwrap();
    assert_eq!(n.reason.as_deref(), Some("unknown theme"));
    stop.cancel();
    t.shutdown().await;
}

#[tokio::test]
async fn the_report_log_keeps_the_last_32() {
    let t = start();
    t.linked(1).await;
    let j = Journal::default();
    register(&t, Fake::new("theme", &j));
    for i in 0..40 {
        assert_ok(&send(&t, changed("theme", V::Integer(i))).await);
    }
    let log = recent(&t);
    assert_eq!(log.len(), m80_ipc::api::settings_device::RECENT_MAX);
    assert_eq!(log[0].value, json!(39));
    assert_eq!(log[31].value, json!(8));
    t.shutdown().await;
}

/// The handler seam (`docs/contracts/settings-device/README.md` "Seams"), as a consumer feature
/// (theme-host, power-host2) reaches it from its `start`: through the service handle. Holds for the
/// stub and for settings-device-host's implementation.
#[tokio::test]
async fn settings_device_handlers_seam_is_reachable_through_the_handle() {
    use m80d::feature::BoxFuture;
    use m80d::features::settings_device::{device_settings, DeviceSettingHandler, Rejection};
    use m80d::ServiceHandle;
    use std::sync::Arc;

    struct Tst;
    impl DeviceSettingHandler for Tst {
        fn key(&self) -> &'static str {
            "tst.key"
        }
        fn apply<'a>(
            &'a self,
            _h: &'a ServiceHandle,
            value: m80_proto::Value,
        ) -> BoxFuture<'a, Result<(), Rejection>> {
            Box::pin(async move {
                match value {
                    m80_proto::Value::Text(t) if t == "paper" => Ok(()),
                    _ => Err(Rejection("unknown theme".into())),
                }
            })
        }
    }

    let t = start();
    let s = device_settings(&t.h).expect("the settings_device feature is registered");
    assert!(
        Arc::ptr_eq(&s, &device_settings(&t.h).unwrap()),
        "one registry per service"
    );
    let handler = Arc::new(Tst);
    s.register(handler.clone()).unwrap();
    assert!(s.keys().contains(&"tst.key"));
    assert!(s.register(Arc::new(Tst)).is_err(), "one handler per key");
    // consumers test their handler by calling apply directly
    assert_eq!(
        handler
            .apply(&t.h, m80_proto::Value::Text("paper".into()))
            .await,
        Ok(())
    );
    assert_eq!(
        handler.apply(&t.h, m80_proto::Value::Integer(1)).await,
        Err(Rejection("unknown theme".into()))
    );
    t.shutdown().await;
}
