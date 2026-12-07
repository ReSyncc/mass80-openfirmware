//! activity: the history (`docs/contracts/gaps1/README.md` "Row 4") in a running service. The seam as an
//! emitter reaches it from its `start` (through the service handle); `activity.recent` against the
//! contract's fixtures, its limits and `kinds`; the `activity` notifications over the real IPC socket; the
//! bounds (200 entries, 30 days); `<data dir>/activity.json` across a restart and when it is malformed; the
//! limits of an entry; and the feature's own `link` entries. The profile and settings_device emitters:
//! `activity_emitters.rs`.
//!
//! Every service gets its own data directory (`ActivityDataDir` in a temporary directory, or the shared
//! harness's private one); none writes the owner's real `activity.json`.

mod common;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::activity::{Entry, RecentResult};
use m80_ipc::api::Topic;
use m80_ipc::local::Listener;
use m80_ipc::rpc::ErrorObject;
use m80_ipc::Client;
use m80_sim::{Sim, SimConfig};
use m80d::features::activity::{activity, ActivityDataDir, ActivityFeature, NewEntry};
use m80d::{Extensions, WithoutFeatures};
use serde_json::{json, Value};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

const DAY_MS: u64 = 24 * 3600 * 1000;

// ---------------------------------------------------------------------------------------------
// fixtures and helpers

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/gaps1/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// Every `t_ms` of `entries` moved by the same amount so the newest is a minute ago (the fixtures' times
/// would otherwise fall out of the 30-day bound one day).
fn recent_times(mut entries: Vec<Value>) -> Vec<Value> {
    let newest = entries
        .iter()
        .map(|e| e["t_ms"].as_u64().unwrap())
        .max()
        .unwrap();
    let shift = (now_ms() - 60_000) as i64 - newest as i64;
    for e in &mut entries {
        e["t_ms"] = json!((e["t_ms"].as_u64().unwrap() as i64 + shift) as u64);
    }
    entries
}

/// The history file `dir/activity.json` holding `entries` (any order; written oldest first).
fn seed(dir: &Path, next_id: u64, entries: &[Value]) {
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|e| e["id"].as_u64().unwrap());
    std::fs::write(
        dir.join("activity.json"),
        serde_json::to_vec(&json!({"v": 1, "next_id": next_id, "entries": sorted})).unwrap(),
    )
    .unwrap();
}

fn read_file(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("activity.json")).unwrap()).unwrap()
}

fn with_dir(dir: &Path) -> Extensions {
    let mut e = Extensions::default();
    e.insert(ActivityDataDir(dir.to_path_buf()));
    e
}

/// A service whose keyboard never connects (no `link` entry of its own), history in `ext`'s directory.
fn offline(ext: Extensions) -> Harness {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    sim.set_online(false);
    let connector = sim.connector();
    let config = common::base_config(store.path());
    common::start_with_ext(sim, connector, config, sd, store, ext)
}

async fn call(t: &Harness, method: &str, params: Value) -> Result<Value, ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

fn entry(kind: &'static str, title: &str) -> NewEntry {
    NewEntry {
        kind,
        title: title.into(),
        detail: String::new(),
        data: None,
    }
}

fn ids(v: &[Entry]) -> Vec<u64> {
    v.iter().map(|e| e.id).collect()
}

/// An IPC server for `t` on a private endpoint, and a client connected to it.
async fn ipc(t: &Harness, dir: &Path) -> (Client, CancellationToken) {
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-activity-test-{}", std::process::id())
    } else {
        dir.join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    (Client::connect(&path).await.unwrap(), stop)
}

// ---------------------------------------------------------------------------------------------
// the seam through the handle (the scaffold's tests)

#[tokio::test]
async fn the_history_is_reachable_through_the_handle() {
    let t = common::start(|_| {}, |_| {});
    let log = activity(&t.h).expect("the activity feature is registered");
    assert!(
        Arc::ptr_eq(&log, &activity(&t.h).unwrap()),
        "one history per service"
    );
    let sink = log.register("test", &["probe"]).unwrap();
    assert!(
        log.register("power", &["probe"]).is_err(),
        "a kind has one owner"
    );
    assert!(log.register("power", &["Display"]).is_err(), "invalid kind");
    sink.record(NewEntry {
        kind: "probe",
        title: "Sent notes.txt to the keyboard".into(),
        detail: "1.2 KB to /docs".into(),
        data: Some(json!({"xfer_id": 1, "dir": "push"})),
    });
    let r: Vec<Entry> = log
        .recent(50)
        .into_iter()
        .filter(|e| e.kind == "probe")
        .collect();
    assert_eq!(r.len(), 1);
    assert_eq!(
        (
            r[0].kind.as_str(),
            r[0].title.as_str(),
            r[0].detail.as_str()
        ),
        ("probe", "Sent notes.txt to the keyboard", "1.2 KB to /docs")
    );
    assert_eq!(r[0].data, Some(json!({"xfer_id": 1, "dir": "push"})));
    t.shutdown().await;
}

#[tokio::test]
async fn without_the_feature_there_is_no_history() {
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["activity"]));
    let t = common::start_ext(|_| {}, |_| {}, ext);
    assert!(activity(&t.h).is_none());
    let e = call(&t, "activity.recent", json!({})).await.unwrap_err();
    assert_eq!(e.code, -32601, "no activity namespace");
    t.shutdown().await;
}

/// The kinds the service's own features claim at start cannot be claimed again; invalid kinds never.
#[tokio::test]
async fn register_refuses_a_taken_or_invalid_kind() {
    let t = common::start(|_| {}, |_| {});
    let log = activity(&t.h).unwrap();
    for taken in ["link", "profile_sync", "keyboard_setting", "problem"] {
        let e = log.register("test", &[taken]).unwrap_err();
        assert!(e.0.contains("already claimed"), "{taken}: {e}");
    }
    for bad in [
        "",
        "Link",
        "9lives",
        "two words",
        "a-b",
        "a234567890123456789012345",
    ] {
        assert!(log.register("test", &[bad]).is_err(), "{bad:?}");
    }
    assert!(log.register("test", &["probe", "probe"]).is_err());
    assert!(
        log.register("test", &["probe"]).is_ok(),
        "nothing of a refused list was claimed"
    );
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// activity.recent

/// The history holds the fixture's five entries: `activity.recent` answers both fixtures exactly.
#[tokio::test]
async fn recent_answers_the_fixtures() {
    let dir = tempfile::tempdir().unwrap();
    let all = fixture("ipc_activity_recent.json");
    let entries = recent_times(all["result"]["entries"].as_array().unwrap().clone());
    seed(dir.path(), 58, &entries);
    let t = offline(with_dir(dir.path()));

    let r = call(&t, "activity.recent", all["params"].clone())
        .await
        .unwrap();
    assert_eq!(r, json!({ "entries": entries }));
    let typed: RecentResult = serde_json::from_value(r).unwrap();
    assert_eq!(ids(&typed.entries), [57, 56, 55, 54, 53], "newest first");

    let kinds = fixture("ipc_activity_recent_kinds.json");
    let r = call(&t, "activity.recent", kinds["params"].clone())
        .await
        .unwrap();
    let want: Vec<Value> = entries
        .iter()
        .filter(|e| e["kind"] == "transfer")
        .cloned()
        .collect();
    assert_eq!(
        kinds["result"]["entries"].as_array().unwrap().len(),
        want.len()
    );
    assert_eq!(r, json!({ "entries": want }));
    // the fixture's own entry, times aside
    let mut got = r["entries"][0].clone();
    got["t_ms"] = kinds["result"]["entries"][0]["t_ms"].clone();
    assert_eq!(got, kinds["result"]["entries"][0]);

    // several kinds, an unknown kind, no params
    let r = call(&t, "activity.recent", json!({"kinds": ["link", "display"]}))
        .await
        .unwrap();
    let got: RecentResult = serde_json::from_value(r).unwrap();
    assert_eq!(ids(&got.entries), [55, 53]);
    let r = call(&t, "activity.recent", json!({"kinds": ["media"]}))
        .await
        .unwrap();
    assert_eq!(r, json!({"entries": []}), "an unknown kind matches nothing");
    let r = m80d::ipc::dispatch(&t.h, "activity.recent", None)
        .await
        .unwrap();
    assert_eq!(r["entries"].as_array().unwrap().len(), 5);
    t.shutdown().await;
}

#[tokio::test]
async fn recent_limits_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let t0 = now_ms() - 3_600_000;
    let entries: Vec<Value> = (1..=200)
        .map(|i| {
            json!({"id": i, "t_ms": t0 + i, "kind": if i % 2 == 0 { "link" } else { "display" },
                   "title": format!("e{i}"), "detail": "", "data": null})
        })
        .collect();
    seed(dir.path(), 201, &entries);
    let t = offline(with_dir(dir.path()));
    let n = |v: &Value| v["entries"].as_array().unwrap().len();
    let r = call(&t, "activity.recent", json!({})).await.unwrap();
    assert_eq!(n(&r), 50, "the default limit");
    assert_eq!(r["entries"][0]["id"], json!(200));
    assert_eq!(
        n(&call(&t, "activity.recent", json!({"limit": 1}))
            .await
            .unwrap()),
        1
    );
    assert_eq!(
        n(&call(&t, "activity.recent", json!({"limit": 200}))
            .await
            .unwrap()),
        200
    );
    let r = call(
        &t,
        "activity.recent",
        json!({"limit": 7, "kinds": ["display"]}),
    )
    .await
    .unwrap();
    assert_eq!(n(&r), 7);
    assert_eq!(r["entries"][0]["id"], json!(199), "the newest of that kind");
    for (params, key) in [
        (json!({"limit": 0}), "limit"),
        (json!({"limit": 201}), "limit"),
        (json!({"limit": "5"}), "limit"),
        (json!({"limit": 2.5}), "limit"),
        (json!({"kinds": "link"}), "kinds"),
        (json!({"kinds": [1]}), "kinds"),
    ] {
        let e = call(&t, "activity.recent", params.clone())
            .await
            .unwrap_err();
        assert_eq!(
            (e.code, e.data),
            (-32602, Some(json!({"key": key}))),
            "{params}"
        );
    }
    let e = m80d::ipc::dispatch(&t.h, "activity.recent", Some(json!([50])))
        .await
        .unwrap_err();
    assert_eq!(e.code, -32602);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// notifications

/// Over the real socket: nothing on subscribe; one notification per added entry, in id order, equal to
/// what `activity.recent` then answers; the fixture's notification for the fixture's entry.
#[tokio::test]
async fn notifications_follow_the_entries_in_order() {
    let dir = tempfile::tempdir().unwrap();
    // without settings_device, so the test can record the fixture's keyboard_setting entry itself
    let mut ext = with_dir(dir.path());
    ext.insert(WithoutFeatures(vec!["settings_device"]));
    let t = offline(ext);
    let (mut c, stop) = ipc(&t, dir.path()).await;
    let mut notes = c.take_notifications().unwrap();
    let topic = Topic::named("activity").expect("a registered topic");
    let r = c.subscribe(std::slice::from_ref(&topic)).await.unwrap();
    assert_eq!(r.topics, vec![topic]);
    assert!(
        timeout(Duration::from_millis(300), notes.recv())
            .await
            .is_err(),
        "nothing on subscribe"
    );

    let log = activity(&t.h).unwrap();
    let sink = log
        .register("settings_device", &["keyboard_setting"])
        .unwrap();
    let fx = fixture("ipc_activity_notification.json");
    let before = now_ms();
    sink.record(NewEntry {
        kind: "keyboard_setting",
        title: fx["title"].as_str().unwrap().into(),
        detail: fx["detail"].as_str().unwrap().into(),
        data: Some(fx["data"].clone()),
    });
    sink.record(entry("keyboard_setting", "two"));
    sink.record(entry("keyboard_setting", "three"));
    let mut got = vec![];
    for _ in 0..3 {
        let n = timeout(Duration::from_secs(30), notes.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(n.method, "activity");
        got.push(n.params);
    }
    let typed: Vec<Entry> = got
        .iter()
        .map(|v| serde_json::from_value(v.clone()).unwrap())
        .collect();
    assert!(
        typed.windows(2).all(|w| w[0].id < w[1].id),
        "in id order: {typed:?}"
    );
    // the first is the fixture's entry, its id and time the service's own
    let mut first = got[0].clone();
    let t_ms = first["t_ms"].as_u64().unwrap();
    assert!((before..=now_ms()).contains(&t_ms), "{t_ms}");
    first["t_ms"] = fx["t_ms"].clone();
    first["id"] = fx["id"].clone();
    assert_eq!(first, fx);
    // the same entries activity.recent answers, newest first
    let r: RecentResult = c
        .call("activity.recent", &json!({"limit": 3}))
        .await
        .unwrap();
    let mut rev = typed.clone();
    rev.reverse();
    assert_eq!(r.entries, rev);
    assert!(
        timeout(Duration::from_millis(300), notes.recv())
            .await
            .is_err(),
        "no more"
    );
    stop.cancel();
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// bounds and the file

/// 201 entries keep the newest 200, in memory and in the file; the file round-trips across a restart and
/// ids go on from it.
#[tokio::test]
async fn the_newest_200_survive_a_restart_and_ids_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let t = offline(with_dir(dir.path()));
    let sink = activity(&t.h)
        .unwrap()
        .register("test", &["probe"])
        .unwrap();
    for i in 1..=201 {
        sink.record(entry("probe", &format!("e{i}")));
    }
    let before = activity(&t.h).unwrap().recent(500);
    assert_eq!(before.len(), 200);
    assert_eq!(
        (before[0].title.as_str(), before[199].title.as_str()),
        ("e201", "e2")
    );
    let last_id = before[0].id;
    t.shutdown().await;

    let file = read_file(dir.path());
    assert_eq!(file["v"], json!(1));
    assert_eq!(file["next_id"], json!(last_id + 1));
    let on_disk: Vec<Entry> = serde_json::from_value(file["entries"].clone()).unwrap();
    let mut oldest_first = before.clone();
    oldest_first.reverse();
    assert_eq!(
        on_disk, oldest_first,
        "the file holds the same 200, oldest first"
    );
    let size = std::fs::metadata(dir.path().join("activity.json"))
        .unwrap()
        .len();
    assert!(size < 300 * 1024, "{size} bytes");

    let t = offline(with_dir(dir.path()));
    let log = activity(&t.h).unwrap();
    assert_eq!(log.recent(500), before, "the history is back");
    let sink = log.register("test", &["probe"]).unwrap();
    sink.record(entry("probe", "after the restart"));
    let r = log.recent(1);
    assert_eq!(r[0].id, last_id + 1, "ids go on from the file");
    t.shutdown().await;
}

/// An entry older than 30 days is dropped at start, in memory and on disk.
#[tokio::test]
async fn an_entry_older_than_30_days_is_dropped_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let now = now_ms();
    let e = |id: u64, t_ms: u64| json!({"id": id, "t_ms": t_ms, "kind": "link", "title": format!("e{id}"), "detail": "", "data": null});
    seed(
        dir.path(),
        10,
        &[
            e(7, now - 31 * DAY_MS),
            e(8, now - 29 * DAY_MS),
            e(9, now - 60_000),
        ],
    );
    let t = offline(with_dir(dir.path()));
    let log = activity(&t.h).unwrap();
    assert_eq!(ids(&log.recent(10)), [9, 8]);
    // the file follows without waiting for a new entry
    timeout(Duration::from_secs(30), async {
        loop {
            if read_file(dir.path())["entries"].as_array().unwrap().len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the file drops the old entry");
    assert_eq!(read_file(dir.path())["next_id"], json!(10));
    t.shutdown().await;
}

/// A malformed file is an empty history; ids start at 1 and the file is replaced at the next write.
#[tokio::test]
async fn a_malformed_file_starts_empty_and_is_replaced() {
    for bad in [
        &b"{\"v\": 1, \"next_id\": "[..],
        b"\x00\xff garbage",
        br#"{"v": 9, "next_id": 4, "entries": []}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("activity.json"), bad).unwrap();
        let t = offline(with_dir(dir.path()));
        let log = activity(&t.h).unwrap();
        assert!(
            log.recent(10).is_empty(),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
        log.register("test", &["probe"])
            .unwrap()
            .record(entry("probe", "first"));
        assert_eq!(log.recent(1)[0].id, 1);
        t.shutdown().await;
        let file = read_file(dir.path());
        assert_eq!(
            (file["v"].clone(), file["next_id"].clone()),
            (json!(1), json!(2))
        );
        assert_eq!(file["entries"][0]["title"], json!("first"));
    }
}

/// The file is written within about 2 s of an added entry (not only at shutdown), through a temporary
/// file renamed into place, and nothing else is left in the directory.
#[tokio::test]
async fn the_file_follows_the_history_while_the_service_runs() {
    let dir = tempfile::tempdir().unwrap();
    let t = offline(with_dir(dir.path()));
    let f = t.h.feature::<ActivityFeature>().unwrap();
    assert_eq!(
        f.file_path(),
        Some(dir.path().join("activity.json").as_path())
    );
    let sink = activity(&t.h)
        .unwrap()
        .register("test", &["probe"])
        .unwrap();
    sink.record(entry("probe", "one"));
    sink.record(entry("probe", "two"));
    let entries = |d: &Path| -> usize {
        std::fs::read(d.join("activity.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .map_or(0, |v| v["entries"].as_array().map_or(0, Vec::len))
    };
    timeout(Duration::from_secs(30), async {
        while entries(dir.path()) < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("written while running");
    let names: Vec<PathBuf> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| !p.ends_with("m80d.sock"))
        .collect();
    assert_eq!(
        names,
        [dir.path().join("activity.json")],
        "no temporary file left"
    );
    t.shutdown().await;
}

/// `title` 1–64 bytes, `detail` 0–128 bytes (cut at a character boundary, one line), `data` a JSON object of
/// at most 1024 bytes (else null): as stored and as `activity.recent` answers.
#[tokio::test]
async fn title_detail_and_data_limits() {
    let dir = tempfile::tempdir().unwrap();
    let t = offline(with_dir(dir.path()));
    let sink = activity(&t.h)
        .unwrap()
        .register("test", &["probe"])
        .unwrap();
    sink.record(NewEntry {
        kind: "probe",
        title: "é".repeat(40), // 80 bytes → 32 characters, 64 bytes
        detail: format!("{}\n{}", "a".repeat(101), "€".repeat(20)), // one line, cut within a character
        data: Some(json!({"s": "z".repeat(1016)})),                 // exactly 1024 bytes
    });
    sink.record(NewEntry {
        kind: "probe",
        title: String::new(),
        detail: String::new(),
        data: Some(json!({"s": "z".repeat(1017)})), // 1025 bytes
    });
    sink.record(NewEntry {
        kind: "probe",
        title: "t".into(),
        detail: String::new(),
        data: Some(json!(["not", "an", "object"])),
    });
    let r: RecentResult = serde_json::from_value(
        call(&t, "activity.recent", json!({"limit": 3}))
            .await
            .unwrap(),
    )
    .unwrap();
    let [c, b, a] = <[Entry; 3]>::try_from(r.entries).unwrap();
    assert_eq!(a.title, "é".repeat(32));
    assert_eq!(
        a.detail,
        format!("{} {}", "a".repeat(101), "€".repeat(8)),
        "126 bytes: never half a character"
    );
    assert!(!a.detail.contains('\n'));
    assert_eq!(
        serde_json::to_vec(a.data.as_ref().unwrap()).unwrap().len(),
        1024
    );
    assert_eq!(
        (b.title.as_str(), b.data.as_ref()),
        ("probe", None),
        "an empty title is the kind"
    );
    assert_eq!(c.data, None);
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the feature's own entries: link

fn kind<'a>(v: &'a [Entry], k: &str) -> Vec<&'a Entry> {
    v.iter().filter(|e| e.kind == k).collect()
}

/// "Keyboard connected" on every new session and "Keyboard disconnected" when it ends, with the facts of
/// `activity_kinds.json`'s `link` examples.
#[tokio::test]
async fn link_entries_on_link_and_unlink() {
    let t = common::start(|_| {}, |_| {});
    let info = t.linked(1).await;
    let examples = fixture("activity_kinds.json")["link"]
        .as_array()
        .unwrap()
        .clone();
    let log = activity(&t.h).unwrap();
    let r = log.recent(50);
    let links = kind(&r, "link");
    assert_eq!(links.len(), 1, "{links:?}");
    let d = &info.device;
    assert_eq!(links[0].title, examples[0]["title"].as_str().unwrap());
    assert_eq!(
        links[0].detail,
        format!("sim://in-process · {} {}", d.fw, d.fw_ver),
        "a connector other than a serial one is named by its endpoint"
    );
    let data = links[0].data.clone().unwrap();
    assert_eq!(
        data,
        json!({"event": "linked", "generation": 1, "device_id": m80_proto::to_hex(&d.device_id),
               "fw": d.fw, "fw_ver": d.fw_ver})
    );
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&data), keys(&examples[0]["data"]));

    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(
        Duration::from_secs(60),
        rx.wait_for(|s| s.linked().is_none()),
    )
    .await
    .unwrap()
    .unwrap();
    let ended = timeout(Duration::from_secs(60), async {
        loop {
            let r = log.recent(50);
            if let Some(e) = kind(&r, "link")
                .first()
                .filter(|e| e.title != "Keyboard connected")
            {
                return (*e).clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a disconnected entry");
    assert_eq!(ended.title, examples[1]["title"].as_str().unwrap());
    assert!(!ended.detail.is_empty(), "the link's last error");
    assert_eq!(
        ended.data,
        Some(json!({"event": "unlinked", "generation": 1}))
    );
    assert_eq!(
        keys(ended.data.as_ref().unwrap()),
        keys(&examples[1]["data"])
    );

    t.sim.set_online(true);
    t.linked(2).await;
    let r = log.recent(50);
    let links = kind(&r, "link");
    assert_eq!(links.len(), 3);
    assert_eq!(links[0].title, "Keyboard connected");
    assert_eq!(links[0].data.as_ref().unwrap()["generation"], json!(2));
    let ordered: VecDeque<u64> = links.iter().map(|e| e.id).collect();
    assert!(ordered
        .iter()
        .zip(ordered.iter().skip(1))
        .all(|(a, b)| a > b));
    t.shutdown().await;
}
