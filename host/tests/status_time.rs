//! status: the device clock (`docs/contracts/gaps1/README.md` "Rows 29 and 30": `last_time_sync_ms`) and
//! the problem `time.sync_refused` (`docs/contracts/lifecycle/README.md` "Problem ids", through
//! `problems(&h).list()`), against m80-sim.

mod common;

use std::path::Path;
use std::time::Duration;

use common::Harness;
use m80_proto::msg::ErrorCode;
use m80_sim::chan::control;
use m80_sim::{Sim, SimConfig};
use m80d::features::lifecycle::problems;
use serde_json::{json, Value};
use tokio::time::timeout;

const S: fn(u64) -> Duration = Duration::from_secs;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn last_sync(t: &Harness) -> Option<u64> {
    t.h.status().service.last_time_sync_ms
}

async fn until(what: &str, f: impl Fn() -> bool) {
    timeout(S(60), async {
        while !f() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

fn refused(t: &Harness) -> Option<m80_ipc::api::service::Problem> {
    problems(&t.h)
        .list()
        .into_iter()
        .find(|p| p.id == "time.sync_refused")
}

/// Null before the first TIME_SET is answered; set by the handshake's and by `time.sync`; kept after the
/// link drops.
#[tokio::test]
async fn last_time_sync_ms_follows_the_answered_time_sets() {
    // the keyboard is not there yet
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    sim.set_online(false);
    let connector = sim.connector();
    let t = common::start_with(sim, connector, common::base_config(store.path()), sd, store);
    assert_eq!(last_sync(&t), None);
    let v = serde_json::to_value(t.h.status()).unwrap();
    assert_eq!(
        v["service"]["last_time_sync_ms"],
        Value::Null,
        "present, null"
    );

    let before = now_ms();
    t.sim.set_online(true);
    t.linked(1).await;
    until("the handshake's TIME_SET", || last_sync(&t).is_some()).await;
    let first = last_sync(&t).unwrap();
    assert!((before..=now_ms()).contains(&first), "{first}");
    assert!(t.sim.with(|s| !s.time_sets.is_empty()));

    tokio::time::sleep(Duration::from_millis(20)).await;
    let r = m80d::ipc::dispatch(&t.h, "time.sync", None).await.unwrap();
    assert!(r["unix_ms"].is_u64());
    let second = last_sync(&t).unwrap();
    assert!(second > first, "{second} > {first}");

    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(S(60), rx.wait_for(|s| s.linked().is_none()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(last_sync(&t), Some(second), "kept across link loss");
    t.shutdown().await;
}

/// The device answers TIME_SET with ERR: the problem (the lifecycle contract's example, `since_ms`
/// aside); an answer `{}` clears it; the end of the session clears it too. A refused TIME_SET does not
/// count as a sync.
#[tokio::test]
async fn time_sync_refused_is_set_by_an_err_and_cleared_by_ok_and_unlink() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    control::refuse_time_set(&t.sim, Some((ErrorCode::BadPayload, "tz_min out of range")));
    t.sim.restart();
    t.linked(2).await;
    until("time.sync_refused", || refused(&t).is_some()).await;
    let p = refused(&t).unwrap();
    let mut want = {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/contracts/lifecycle/fixtures/problems_examples.json");
        let all: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        all["time.sync_refused"].clone()
    };
    want["since_ms"] = json!(p.since_ms);
    assert_eq!(serde_json::to_value(&p).unwrap(), want);
    let before = last_sync(&t);

    // time.sync while refused: the device's error, the problem stays
    let e = m80d::ipc::dispatch(&t.h, "time.sync", None)
        .await
        .unwrap_err();
    assert_eq!(e.code, -32001);
    assert!(refused(&t).is_some());
    assert_eq!(last_sync(&t), before, "a refused TIME_SET is no sync");

    // the next TIME_SET is answered {}: cleared
    control::refuse_time_set(&t.sim, None);
    m80d::ipc::dispatch(&t.h, "time.sync", None).await.unwrap();
    assert!(refused(&t).is_none());
    assert!(last_sync(&t) > before);

    // refused again, then the session ends: cleared with it
    control::refuse_time_set(&t.sim, Some((ErrorCode::Busy, "clock busy")));
    m80d::ipc::dispatch(&t.h, "time.sync", None)
        .await
        .unwrap_err();
    assert_eq!(
        refused(&t).unwrap().detail,
        "The keyboard answered: busy (3): clock busy."
    );
    t.sim.set_online(false);
    until("cleared at unlink", || refused(&t).is_none()).await;
    t.shutdown().await;
}
