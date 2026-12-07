//! End to end: the Tauri bridge against a real in-process `m80d` (its IPC server on a temp Unix
//! socket) linked to `m80-sim` (SD card in a temp dir). Covers what neither lane could test on
//! its own: a push started through the generic `rpc` path produces `transfers` notifications
//! that reach the frontend (as `m80:notification`, via `subscribe_topics`) and end in `done`,
//! and list / mkdir / stat / delete round-trip, with service errors passed through intact.
//!
//! Reuses the host crate's harness (`host/tests/common`). Temp dirs and sockets only.

#![cfg(unix)]

#[path = "../../../tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{bytes, start, write_file};
use m80_ipc::local::Listener;
use m80_ui_lib::bridge::{Bridge, EventSink, UiError, EV_NOTIFICATION};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Recorder(Mutex<Vec<(String, Value)>>);

impl EventSink for Recorder {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_owned(), payload));
    }
}

impl Recorder {
    fn events(&self) -> Vec<(String, Value)> {
        self.0.lock().unwrap().clone()
    }
    /// Params of every `transfers` notification event for `xfer_id`, in order.
    fn transfers(&self, xfer_id: u64) -> Vec<Value> {
        self.events()
            .into_iter()
            .filter(|e| e.0 == EV_NOTIFICATION && e.1["method"] == "transfers")
            .map(|e| e.1["params"].clone())
            .filter(|p| p["xfer_id"] == xfer_id)
            .collect()
    }
}

async fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..3000 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

fn names(list: &Value) -> Vec<String> {
    list["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn push_list_mkdir_delete_through_the_bridge() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;

    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("m80d.sock").display().to_string();
    let stop = CancellationToken::new();
    let listener = Listener::bind(&sock).await.unwrap();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));

    let rec = Arc::new(Recorder::default());
    let bridge = Arc::new(Bridge::with_retry(
        sock,
        rec.clone(),
        Duration::from_millis(20),
        Duration::from_millis(100),
    ));
    let run = {
        let b = bridge.clone();
        tokio::spawn(async move { b.run().await })
    };
    let b2 = bridge.clone();
    wait_for("bridge connected", move || {
        b2.connection_state()["connected"] == json!(true)
    })
    .await;
    // What the frontend does at startup for the files feature's `topics: ["transfers"]`.
    bridge
        .subscribe_topics(vec!["transfers".into()])
        .await
        .unwrap();

    // ---- push through the generic rpc path ----
    let payload = bytes(150_000, 3);
    let local = write_file(dir.path(), "up/cat.bin", &payload);
    let r = bridge
        .rpc(
            "files.push",
            Some(json!({"local": local.display().to_string(), "remote": "/pics/cat.bin"})),
        )
        .await
        .unwrap();
    let id = r["xfer_id"].as_u64().expect("xfer_id is an integer");

    let rec2 = rec.clone();
    wait_for("transfer done", move || {
        rec2.transfers(id)
            .last()
            .is_some_and(|p| p["state"] == "done")
    })
    .await;
    let seq = rec.transfers(id);
    assert_eq!(seq.first().unwrap()["state"], "queued");
    for p in &seq {
        assert_eq!(p["dir"], "push");
        assert_eq!(p["remote"], "/pics/cat.bin");
        assert!(p["bytes"].as_u64().unwrap() <= p["total"].as_u64().unwrap());
    }
    let last = seq.last().unwrap();
    assert_eq!(last["state"], "done");
    assert_eq!(last["bytes"], 150_000);
    assert_eq!(last["total"], 150_000);
    assert!(
        seq.iter().filter(|p| p["state"] == "done").count() == 1,
        "exactly one terminal notification"
    );
    // Only the generic event carries transfers; there is no legacy event or method.
    assert!(rec.events().iter().all(|e| e.0 != "m80:transfer"));
    // The authoritative list agrees, and the file really is on the card.
    let tr = bridge.rpc("files.transfers", None).await.unwrap();
    assert!(tr["transfers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["xfer_id"] == id && x["state"] == "done"));
    assert_eq!(
        std::fs::read(t.sim.root().join("pics/cat.bin")).unwrap(),
        payload
    );

    // ---- list / mkdir / stat / delete ----
    let root = bridge
        .rpc("files.list", Some(json!({"path": "/"})))
        .await
        .unwrap();
    assert_eq!(root["truncated"], false);
    assert!(names(&root).contains(&"pics".to_owned()));
    let pics = bridge
        .rpc("files.list", Some(json!({"path": "/pics"})))
        .await
        .unwrap();
    assert_eq!(names(&pics), vec!["cat.bin"]);
    assert_eq!(pics["entries"][0]["size"], 150_000);
    assert_eq!(pics["entries"][0]["dir"], false);

    assert_eq!(
        bridge
            .rpc("files.mkdir", Some(json!({"path": "/pics/new/deep"})))
            .await
            .unwrap(),
        json!({})
    );
    let st = bridge
        .rpc("files.stat", Some(json!({"path": "/pics/new"})))
        .await
        .unwrap();
    assert_eq!(st["dir"], true);
    let pics = bridge
        .rpc("files.list", Some(json!({"path": "/pics"})))
        .await
        .unwrap();
    assert_eq!(names(&pics), vec!["cat.bin", "new"]);

    // A non-empty directory is refused (device error passed through), recursive works.
    let err = bridge
        .rpc("files.delete", Some(json!({"path": "/pics/new"})))
        .await
        .unwrap_err();
    match err {
        UiError::Rpc { code, data, .. } => {
            assert_eq!(code, -32001);
            assert!(data.unwrap()["device_code"].is_u64());
        }
        e => panic!("unexpected {e:?}"),
    }
    bridge
        .rpc(
            "files.delete",
            Some(json!({"path": "/pics/new", "recursive": true})),
        )
        .await
        .unwrap();
    bridge
        .rpc("files.delete", Some(json!({"path": "/pics/cat.bin"})))
        .await
        .unwrap();
    let pics = bridge
        .rpc("files.list", Some(json!({"path": "/pics"})))
        .await
        .unwrap();
    assert!(names(&pics).is_empty());

    // Errors keep their codes: missing file (device 4), bad local path (-32602).
    match bridge
        .rpc("files.stat", Some(json!({"path": "/nope"})))
        .await
        .unwrap_err()
    {
        UiError::Rpc { code, data, .. } => {
            assert_eq!(code, -32001);
            assert_eq!(data.unwrap()["device_code"], 4);
        }
        e => panic!("unexpected {e:?}"),
    }
    match bridge
        .rpc(
            "files.push",
            Some(json!({"local": "rel.bin", "remote": "/x"})),
        )
        .await
        .unwrap_err()
    {
        UiError::Rpc { code, data, .. } => {
            assert_eq!(code, -32602);
            assert_eq!(data.unwrap()["key"], "local");
        }
        e => panic!("unexpected {e:?}"),
    }

    // clear_finished: finished transfers are forgotten.
    bridge.rpc("files.clear_finished", None).await.unwrap();
    let tr = bridge.rpc("files.transfers", None).await.unwrap();
    assert!(tr["transfers"].as_array().unwrap().is_empty());

    run.abort();
    stop.cancel();
    t.shutdown().await;
}
