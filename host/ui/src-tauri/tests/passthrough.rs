//! Generic passthrough tests (`Bridge::rpc`, `Bridge::subscribe_topics`, `m80:notification`)
//! against an in-process fake JSON-RPC server that, like m80d, knows a fixed set of topics,
//! answers unknown ones with -32602 and only pushes notifications of subscribed topics (plus a few
//! unrelated ones, to check the bridge's filter).

#![cfg(unix)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ui_lib::bridge::{
    topic_covers, Bridge, EventSink, UiError, EV_CONNECTION, EV_LINK, EV_NOTIFICATION, EV_STATS,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinSet;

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
    fn count(&self, event: &str) -> usize {
        self.events().iter().filter(|e| e.0 == event).count()
    }
    /// `(method, params)` of every `m80:notification` event.
    fn generic(&self) -> Vec<(String, Value)> {
        self.events()
            .into_iter()
            .filter(|e| e.0 == EV_NOTIFICATION)
            .map(|e| {
                (
                    e.1["method"].as_str().unwrap().to_owned(),
                    e.1["params"].clone(),
                )
            })
            .collect()
    }
    fn generic_methods(&self) -> Vec<String> {
        self.generic().into_iter().map(|g| g.0).collect()
    }
    fn connection_flags(&self) -> Vec<bool> {
        self.events()
            .into_iter()
            .filter(|e| e.0 == EV_CONNECTION)
            .map(|e| e.1["connected"].as_bool().unwrap())
            .collect()
    }
}

async fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Requests the fake received: `(method, params)`.
type Log = Arc<Mutex<Vec<(String, Value)>>>;

const KNOWN_TOPICS: [&str; 5] = ["link", "stats", "transfers", "log", "power"];

fn note(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

/// Notifications pushed right after a topic is newly subscribed.
fn pushed_for(topic: &str) -> Vec<Value> {
    match topic {
        "link" => vec![
            note(
                "link.state",
                json!({"state": "linked", "endpoint": "x", "generation": 1}),
            ),
            note(
                "device.log",
                json!({"lvl": 3, "tag": "t", "msg": "not asked for"}),
            ),
            // Sentinel: once its event is out, the device.log above has been handled.
            note("stats", json!({"cpu": 1})),
        ],
        "power" => vec![
            note("power", json!({"display": {"state": "on"}})),
            note("power.changed", json!({"n": 1})),
            note("powerful", json!({})),
            note("deck", json!({"rev": 1})),
            note("power.end", json!({})),
        ],
        "transfers" => vec![
            note(
                "transfers",
                json!({"xfer_id": 3, "dir": "push", "local": "/a", "remote": "/a", "bytes": 0,
                       "total": 3, "state": "running"}),
            ),
            note("transfer.progress", json!({"transfer_id": 3})),
        ],
        "log" => vec![note(
            "device.log",
            json!({"lvl": 3, "tag": "t", "msg": "m"}),
        )],
        _ => vec![],
    }
}

fn spawn_server(path: &Path, log: Log) -> tokio::task::JoinHandle<()> {
    let listener = UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        let mut conns = JoinSet::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            conns.spawn(serve(stream, log.clone()));
        }
    })
}

async fn serve(stream: UnixStream, log: Log) {
    let (rd, mut wr) = stream.into_split();
    let mut lines = BufReader::new(rd).lines();
    let mut subscribed = BTreeSet::<String>::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let req: Value = serde_json::from_str(&line).unwrap();
        let id = req["id"].clone();
        let method = req["method"].as_str().unwrap().to_owned();
        let params = req["params"].clone();
        log.lock().unwrap().push((method.clone(), params.clone()));
        let mut pushes = Vec::new();
        let reply = match method.as_str() {
            "subscribe" => {
                let topics: Vec<String> = serde_json::from_value(params["topics"].clone()).unwrap();
                match topics.iter().find(|t| !KNOWN_TOPICS.contains(&t.as_str())) {
                    Some(bad) => json!({"jsonrpc": "2.0", "id": id, "error": {
                        "code": -32602, "message": format!("unknown topic `{bad}`")}}),
                    None => {
                        for t in topics {
                            if subscribed.insert(t.clone()) {
                                pushes.extend(pushed_for(&t));
                            }
                        }
                        json!({"jsonrpc": "2.0", "id": id, "result": {"topics": subscribed}})
                    }
                }
            }
            "power.set_policy" => json!({"jsonrpc": "2.0", "id": id, "error": {
                "code": -32602, "message": "dim_level out of range", "data": {"key": "dim_level"}}}),
            _ => {
                json!({"jsonrpc": "2.0", "id": id, "result": {"method": method, "params": params}})
            }
        };
        for v in std::iter::once(reply).chain(pushes) {
            let mut s = v.to_string();
            s.push('\n');
            wr.write_all(s.as_bytes()).await.unwrap();
        }
    }
}

fn sock(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("m80d.sock")
}

fn bridge(path: &Path, rec: &Arc<Recorder>) -> Arc<Bridge> {
    Arc::new(Bridge::with_retry(
        path.to_string_lossy().into_owned(),
        rec.clone(),
        Duration::from_millis(20),
        Duration::from_millis(60),
    ))
}

async fn start(b: &Arc<Bridge>) -> tokio::task::JoinHandle<()> {
    let b2 = b.clone();
    let h = tokio::spawn(async move { b2.run().await });
    let b3 = b.clone();
    wait_for("connection", move || {
        b3.connection_state()["connected"] == json!(true)
    })
    .await;
    h
}

fn subscribes(log: &Log) -> Vec<Value> {
    log.lock()
        .unwrap()
        .iter()
        .filter(|r| r.0 == "subscribe")
        .map(|r| r.1["topics"].clone())
        .collect()
}

#[test]
fn topic_covers_its_methods_only() {
    assert!(topic_covers("power", "power"));
    assert!(topic_covers("power", "power.changed"));
    assert!(!topic_covers("power", "powerful"));
    assert!(!topic_covers("power", "deck"));
    assert!(topic_covers("log", "device.log"));
    assert!(!topic_covers("deck", "device.log"));
}

#[tokio::test]
async fn rpc_forwards_any_method_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let log = Log::default();
    let server = spawn_server(&path, log.clone());
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    assert_eq!(
        b.rpc("power.get", None).await.unwrap(),
        json!({"method": "power.get", "params": {}})
    );
    let params = json!({"mode": "awake", "for_s": 60, "nested": {"a": [1, 2]}});
    assert_eq!(
        b.rpc("power.override", Some(params.clone())).await.unwrap(),
        json!({"method": "power.override", "params": params})
    );
    // The pre-existing methods are reachable the same way.
    assert_eq!(
        b.rpc("settings.get", Some(json!({"key": "brightness"})))
            .await
            .unwrap(),
        json!({"method": "settings.get", "params": {"key": "brightness"}})
    );
    // Errors keep code, message and data.
    assert_eq!(
        b.rpc(
            "power.set_policy",
            Some(json!({"policy": {"dim_level": 900}}))
        )
        .await
        .unwrap_err(),
        UiError::Rpc {
            code: -32602,
            message: "dim_level out of range".into(),
            data: Some(json!({"key": "dim_level"})),
        }
    );

    run.abort();
    server.abort();
}

#[tokio::test]
async fn rpc_leaves_subscriptions_to_the_bridge() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let log = Log::default();
    let server = spawn_server(&path, log.clone());
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    for m in ["subscribe", "unsubscribe"] {
        let err = b
            .rpc(m, Some(json!({"topics": ["link"]})))
            .await
            .unwrap_err();
        assert!(matches!(err, UiError::Internal { .. }), "{m}: {err:?}");
    }
    assert!(log.lock().unwrap().iter().all(|r| r.0 != "unsubscribe"));
    assert_eq!(subscribes(&log), vec![json!(["link", "stats"])]);

    run.abort();
    server.abort();
}

#[tokio::test]
async fn rpc_reports_service_down() {
    let dir = tempfile::tempdir().unwrap();
    let rec = Arc::new(Recorder::default());
    let b = bridge(&sock(&dir), &rec);
    let err = b.rpc("power.get", None).await.unwrap_err();
    assert!(matches!(err, UiError::ServiceDown { .. }));
}

#[tokio::test]
async fn added_topics_are_forwarded_as_generic_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let log = Log::default();
    let server = spawn_server(&path, log.clone());
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    let r2 = rec.clone();
    wait_for("stats event", move || r2.count(EV_STATS) == 1).await;
    // Nothing asked for yet: device.log (pushed unasked by the fake) is not forwarded.
    assert!(rec.generic().is_empty());

    assert_eq!(
        b.subscribe_topics(vec!["power".into()]).await.unwrap(),
        json!({"topics": ["power"]})
    );
    let r2 = rec.clone();
    wait_for("power.end", move || {
        r2.generic_methods().contains(&"power.end".to_owned())
    })
    .await;
    // `powerful` and `deck` do not belong to the topic and are dropped.
    assert_eq!(
        rec.generic(),
        vec![
            ("power".to_owned(), json!({"display": {"state": "on"}})),
            ("power.changed".to_owned(), json!({"n": 1})),
            ("power.end".to_owned(), json!({})),
        ]
    );
    assert_eq!(
        subscribes(&log),
        vec![json!(["link", "stats"]), json!(["power"])]
    );
    // Asking again is harmless and reports every remembered topic.
    assert_eq!(
        b.subscribe_topics(vec!["power".into()]).await.unwrap(),
        json!({"topics": ["power"]})
    );

    run.abort();
    server.abort();
}

#[tokio::test]
async fn topics_apply_on_connect_and_survive_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);

    // Asked for before there is any connection: remembered, no error.
    assert_eq!(
        b.subscribe_topics(vec!["power".into()]).await.unwrap(),
        json!({"topics": ["power"]})
    );

    let log = Log::default();
    let server = spawn_server(&path, log.clone());
    let run = start(&b).await;
    let r2 = rec.clone();
    wait_for("first power.end", move || {
        r2.generic_methods()
            .iter()
            .filter(|m| *m == "power.end")
            .count()
            == 1
    })
    .await;
    assert_eq!(
        subscribes(&log),
        vec![json!(["link", "stats"]), json!(["power"])]
    );

    // The service restarts at the same path.
    server.abort();
    let _ = server.await;
    let b2 = b.clone();
    wait_for("down", move || {
        b2.connection_state()["connected"] == json!(false)
    })
    .await;
    let _ = std::fs::remove_file(&path);
    let log2 = Log::default();
    let server2 = spawn_server(&path, log2.clone());
    let r2 = rec.clone();
    wait_for("second power.end", move || {
        r2.generic_methods()
            .iter()
            .filter(|m| *m == "power.end")
            .count()
            == 2
    })
    .await;
    assert_eq!(
        subscribes(&log2),
        vec![json!(["link", "stats"]), json!(["power"])]
    );
    assert_eq!(rec.connection_flags(), vec![true, false, true]);
    assert_eq!(rec.count(EV_LINK), 2);

    run.abort();
    server2.abort();
}

#[tokio::test]
async fn an_unknown_topic_fails_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let log = Log::default();
    let server = spawn_server(&path, log.clone());
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    let err = b
        .subscribe_topics(vec!["nope".into(), "power".into()])
        .await
        .unwrap_err();
    assert!(matches!(err, UiError::Rpc { code: -32602, .. }), "{err:?}");
    // The known topic was still subscribed, and the connection is fine.
    let r2 = rec.clone();
    wait_for("power.end", move || {
        r2.generic_methods().contains(&"power.end".to_owned())
    })
    .await;
    assert_eq!(b.connection_state()["connected"], json!(true));
    assert!(b.rpc("power.get", None).await.is_ok());

    // On reconnect the remembered topics are tried one by one; the unknown one does not stop the
    // connection or the others.
    server.abort();
    let _ = server.await;
    let b2 = b.clone();
    wait_for("down", move || {
        b2.connection_state()["connected"] == json!(false)
    })
    .await;
    let _ = std::fs::remove_file(&path);
    let log2 = Log::default();
    let server2 = spawn_server(&path, log2.clone());
    let r2 = rec.clone();
    wait_for("second power.end", move || {
        r2.generic_methods()
            .iter()
            .filter(|m| *m == "power.end")
            .count()
            == 2
    })
    .await;
    assert_eq!(
        subscribes(&log2),
        vec![json!(["link", "stats"]), json!(["nope"]), json!(["power"])]
    );
    assert_eq!(rec.connection_flags(), vec![true, false, true]);

    run.abort();
    server2.abort();
}

#[tokio::test]
async fn the_log_topic_delivers_device_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path, Log::default());
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;
    let r2 = rec.clone();
    wait_for("stats event", move || r2.count(EV_STATS) == 1).await;

    b.subscribe_topics(vec!["log".into()]).await.unwrap();
    let r2 = rec.clone();
    wait_for("device.log", move || !r2.generic().is_empty()).await;
    assert_eq!(
        rec.generic(),
        vec![(
            "device.log".to_owned(),
            json!({"lvl": 3, "tag": "t", "msg": "m"})
        )]
    );

    run.abort();
    server.abort();
}

#[tokio::test]
async fn transfers_notifications_arrive_through_the_generic_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path, Log::default());
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    b.subscribe_topics(vec!["transfers".into()]).await.unwrap();
    let r2 = rec.clone();
    wait_for("transfers event", move || !r2.generic().is_empty()).await;
    // Method `transfers`, params = the Transfer, unchanged; the legacy method is not mapped.
    let g = rec.generic();
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].0, "transfers");
    assert_eq!(g[0].1["xfer_id"], 3);
    assert_eq!(g[0].1["state"], "running");
    assert!(rec.events().iter().all(|e| e.0 != "m80:transfer"));

    run.abort();
    server.abort();
}
