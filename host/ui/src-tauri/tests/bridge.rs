//! Request/notification mapping tests against an in-process fake JSON-RPC server on a temp
//! Unix socket.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ui_lib::bridge::{Bridge, EventSink, UiError, EV_CONNECTION, EV_LINK, EV_STATS};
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
    fn names(&self) -> Vec<String> {
        self.events().into_iter().map(|e| e.0).collect()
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

/// Fake service: echoes `{method, params}` as the result, except for a few scripted methods.
/// After `subscribe` it pushes one notification of each kind (plus an ignored `device.log`).
fn spawn_server(path: &Path) -> tokio::task::JoinHandle<()> {
    let listener = UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        let mut conns = JoinSet::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            conns.spawn(serve(stream));
        }
    })
}

async fn serve(stream: UnixStream) {
    let (rd, mut wr) = stream.into_split();
    let mut lines = BufReader::new(rd).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let req: Value = serde_json::from_str(&line).unwrap();
        let id = req["id"].clone();
        let method = req["method"].as_str().unwrap().to_owned();
        let params = req["params"].clone();
        let reply = match method.as_str() {
            "plugins.uninstall" => json!({"jsonrpc":"2.0","id":id,"error":{
                "code":-32001,"message":"device error: not found",
                "data":{"device_code":4,"device_error":"not found"}}}),
            "files.push" => json!({"jsonrpc":"2.0","id":id,"error":{
                "code":-32005,"message":"invalid package"}}),
            "subscribe" => json!({"jsonrpc":"2.0","id":id,"result":{"topics":params["topics"]}}),
            "status" => json!({"jsonrpc":"2.0","id":id,"result":"not an object"}),
            _ => json!({"jsonrpc":"2.0","id":id,"result":{"method":method,"params":params}}),
        };
        let mut out = reply.to_string();
        out.push('\n');
        wr.write_all(out.as_bytes()).await.unwrap();
        if method == "subscribe" {
            for n in [
                json!({"jsonrpc":"2.0","method":"link.state","params":{"state":"linked","endpoint":"x","generation":1}}),
                json!({"jsonrpc":"2.0","method":"device.log","params":{"lvl":3,"tag":"t","msg":"m"}}),
                json!({"jsonrpc":"2.0","method":"stats","params":{"cpu":584}}),
                json!({"jsonrpc":"2.0","method":"transfers","params":{"xfer_id":1,"dir":"push","local":"/a","remote":"/a","bytes":0,"total":3,"state":"running"}}),
            ] {
                let mut s = n.to_string();
                s.push('\n');
                wr.write_all(s.as_bytes()).await.unwrap();
            }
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

#[tokio::test]
async fn requests_map_to_methods_and_params() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    let echo = |v: Value| {
        (
            v["method"].as_str().unwrap().to_owned(),
            v["params"].clone(),
        )
    };
    assert_eq!(
        echo(b.devices_list().await.unwrap()),
        ("devices.list".into(), json!({}))
    );
    assert_eq!(
        echo(b.time_sync().await.unwrap()),
        ("time.sync".into(), json!({}))
    );
    assert_eq!(
        echo(b.settings_get("brightness").await.unwrap()),
        ("settings.get".into(), json!({"key":"brightness"}))
    );
    assert_eq!(
        echo(b.settings_set("brightness", json!(40)).await.unwrap()),
        (
            "settings.set".into(),
            json!({"key":"brightness","value":40})
        )
    );
    assert_eq!(
        echo(b.plugins_list().await.unwrap()),
        ("plugins.list".into(), json!({}))
    );
    assert_eq!(
        echo(b.plugins_install("/p/dir", false).await.unwrap()),
        (
            "plugins.install".into(),
            json!({"path":"/p/dir","enable":false})
        )
    );
    assert_eq!(
        echo(b.plugins_enable("a.b").await.unwrap()),
        ("plugins.enable".into(), json!({"id":"a.b"}))
    );
    assert_eq!(
        echo(b.plugins_disable("a.b").await.unwrap()),
        ("plugins.disable".into(), json!({"id":"a.b"}))
    );

    run.abort();
    server.abort();
}

#[tokio::test]
async fn rpc_errors_keep_code_message_and_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    let err = b.plugins_uninstall("nope").await.unwrap_err();
    assert_eq!(
        err,
        UiError::Rpc {
            code: -32001,
            message: "device error: not found".into(),
            data: Some(json!({"device_code":4,"device_error":"not found"})),
        }
    );
    // Serialised shape consumed by the frontend.
    let v = serde_json::to_value(&err).unwrap();
    assert_eq!(v["kind"], "rpc");
    assert_eq!(v["code"], -32001);
    assert_eq!(v["data"]["device_code"], 4);

    let err = b
        .rpc("files.push", Some(json!({"local": "/a", "remote": "/b"})))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        UiError::Rpc {
            code: -32005,
            data: None,
            ..
        }
    ));
    let v = serde_json::to_value(&err).unwrap();
    assert!(v.get("data").is_none());

    run.abort();
    server.abort();
}

#[tokio::test]
async fn service_down_when_nothing_listens() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let b2 = b.clone();
    let run = tokio::spawn(async move { b2.run().await });

    let err = b.status().await.unwrap_err();
    assert!(matches!(err, UiError::ServiceDown { .. }));
    assert_eq!(serde_json::to_value(&err).unwrap()["kind"], "service_down");
    assert_eq!(b.connection_state()["connected"], json!(false));

    let r2 = rec.clone();
    wait_for("down event", move || r2.connection_flags() == vec![false]).await;
    // Retrying does not spam duplicate "down" events.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(rec.connection_flags(), vec![false]);
    run.abort();
}

#[tokio::test]
async fn results_are_forwarded_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;
    // The fake answers `status` with a non-object; the bridge forwards values untouched.
    assert_eq!(b.status().await.unwrap(), json!("not an object"));
    run.abort();
    server.abort();
}

#[tokio::test]
async fn notifications_are_forwarded_as_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;

    let r2 = rec.clone();
    wait_for("2 forwarded events", move || {
        r2.names().iter().filter(|n| *n != EV_CONNECTION).count() >= 2
    })
    .await;
    let events = rec.events();
    assert_eq!(events[0].0, EV_CONNECTION);
    assert_eq!(events[0].1["connected"], json!(true));
    let rest: Vec<_> = events[1..].iter().map(|e| e.0.as_str()).collect();
    // device.log and the `transfers` notification (a feature topic nobody subscribed) are not forwarded
    assert_eq!(rest, vec![EV_LINK, EV_STATS]);
    assert_eq!(events[1].1["state"], "linked");
    assert_eq!(events[2].1, json!({"cpu": 584}));

    run.abort();
    server.abort();
}

#[tokio::test]
async fn reconnects_after_service_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let server = spawn_server(&path);
    let rec = Arc::new(Recorder::default());
    let b = bridge(&path, &rec);
    let run = start(&b).await;
    assert!(b.time_sync().await.is_ok());

    // Service dies (dropping all connections) ...
    server.abort();
    let _ = server.await;
    let b2 = b.clone();
    wait_for("down", move || {
        b2.connection_state()["connected"] == json!(false)
    })
    .await;
    assert!(matches!(
        b.time_sync().await.unwrap_err(),
        UiError::ServiceDown { .. }
    ));

    // ... and comes back at the same path.
    let _ = std::fs::remove_file(&path);
    let server2 = spawn_server(&path);
    let b3 = b.clone();
    wait_for("up again", move || {
        b3.connection_state()["connected"] == json!(true)
    })
    .await;
    assert!(b.time_sync().await.is_ok());
    assert_eq!(rec.connection_flags(), vec![true, false, true]);
    // The new session re-subscribed: the link notification arrives again.
    let r2 = rec.clone();
    wait_for("second link event", move || {
        r2.names().iter().filter(|n| *n == EV_LINK).count() == 2
    })
    .await;

    run.abort();
    server2.abort();
}
