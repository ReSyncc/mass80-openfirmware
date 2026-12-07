//! IPC API round trips over a real Unix socket / named pipe, including notifications and JSON-RPC
//! error handling. Real clock (socket I/O and paused time do not mix); stats run at 250 ms to keep
//! the tests short.

mod common;

use std::time::Duration;

use common::*;
use m80_ipc::api::Topic;
use m80_ipc::local::Listener;
use m80_ipc::rpc::{code, Notification};
use m80_ipc::{Client, ClientError};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

struct Ipc {
    t: Harness,
    path: String,
    _dir: tempfile::TempDir,
    stop: CancellationToken,
}

async fn setup() -> Ipc {
    let t = start(
        |_| {},
        |c| {
            c.stats.default_interval_ms = 250;
        },
    );
    t.linked(1).await;
    let dir = tempfile::tempdir().unwrap();
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-test-{}", std::process::id())
    } else {
        dir.path().join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    Ipc {
        t,
        path,
        _dir: dir,
        stop,
    }
}

impl Ipc {
    async fn client(&self) -> Client {
        Client::connect(&self.path).await.unwrap()
    }

    async fn done(self) {
        self.stop.cancel();
        self.t.shutdown().await;
    }
}

async fn send<W: AsyncWriteExt + Unpin>(wr: &mut W, line: &str) {
    wr.write_all(format!("{line}\n").as_bytes()).await.unwrap();
}

async fn next_note(rx: &mut mpsc::Receiver<Notification>, method: &str) -> Notification {
    loop {
        let n = timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap_or_else(|_| panic!("no {method} notification"))
            .expect("connection closed");
        if n.method == method {
            return n;
        }
    }
}

fn rpc_code(e: ClientError) -> (i64, Option<Value>) {
    match e {
        ClientError::Rpc(o) => (o.code, o.data),
        other => panic!("expected RPC error, got {other:?}"),
    }
}

#[tokio::test]
async fn status_devices_and_time_sync() {
    let s = setup().await;
    let c = s.client().await;
    let st = c.status().await.unwrap();
    assert_eq!(st.link.state, "linked");
    assert_eq!(st.link.generation, 1);
    assert_eq!(st.link.endpoint, "sim://in-process");
    let d = st.link.device.unwrap();
    assert_eq!(d.fw, "m80sim");
    assert_eq!(
        d.caps,
        vec!["stats", "files", "plugins", "power", "profile", "deck", "media", "sound"]
    );
    assert_eq!(st.service.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(st.service.pid, std::process::id());

    let dev = c.devices_list().await.unwrap();
    assert_eq!(dev.usb_filter, "303a:4001");
    assert_eq!(dev.usb_product.as_deref(), Some("MASS80 Screen (m80fw)"));
    assert_eq!(dev.ports.len(), 2);
    assert!(dev.ports[0].matches);
    assert_eq!(
        dev.ports[0].serial_number.as_deref(),
        Some("M80-0000000000A1")
    );
    assert_eq!(dev.ports[0].device_id.as_deref(), Some("0000000000a1"));
    // same VID/PID, another product: not ours
    assert!(!dev.ports[1].matches && dev.ports[1].device_id.is_none());

    let before = s.t.sim.with(|x| x.time_sets.len());
    let ts = c.time_sync().await.unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(ts.unix_ms.abs_diff(now) < 5000);
    assert_eq!(s.t.sim.with(|x| x.time_sets.len()), before + 1);
    assert_eq!(
        s.t.sim.with(|x| x.time_sets.last().unwrap().msg.unix_ms),
        ts.unix_ms
    );
    s.done().await;
}

#[tokio::test]
async fn settings_round_trip_and_device_errors() {
    let s = setup().await;
    let c = s.client().await;
    assert_eq!(c.settings_get("brightness").await.unwrap().value, json!(80));
    c.settings_set("brightness", json!(40)).await.unwrap();
    assert_eq!(c.settings_get("brightness").await.unwrap().value, json!(40));
    c.settings_set("theme", json!("midnight")).await.unwrap();
    assert_eq!(
        c.settings_get("theme").await.unwrap().value,
        json!("midnight")
    );

    let (code_, data) = rpc_code(c.settings_set("brightness", json!(200)).await.unwrap_err());
    assert_eq!(code_, code::DEVICE_ERROR);
    let data = data.unwrap();
    assert_eq!(data["device_code"], 2);
    assert_eq!(data["device_error"], "bad payload");
    let (code_, data) = rpc_code(c.settings_get("nope").await.unwrap_err());
    assert_eq!(code_, code::DEVICE_ERROR);
    assert_eq!(data.unwrap()["device_code"], 4);
    s.done().await;
}

#[tokio::test]
async fn json_rpc_error_handling() {
    let s = setup().await;
    let c = s.client().await;
    assert_eq!(
        rpc_code(c.call_raw("nope", json!({})).await.unwrap_err()).0,
        code::METHOD_NOT_FOUND
    );
    assert_eq!(
        rpc_code(c.call_raw("settings.get", json!({})).await.unwrap_err()).0,
        code::INVALID_PARAMS
    );
    assert_eq!(
        rpc_code(
            c.call_raw("settings.get", json!(["brightness"]))
                .await
                .unwrap_err()
        )
        .0,
        code::INVALID_PARAMS
    );
    assert_eq!(
        rpc_code(
            c.call_raw("subscribe", json!({"topics": ["bogus"]}))
                .await
                .unwrap_err()
        )
        .0,
        code::INVALID_PARAMS
    );

    // Raw protocol checks.
    let stream = m80_ipc::local::connect(&s.path).await.unwrap();
    let (rd, mut wr) = tokio::io::split(stream);
    let mut lines = BufReader::new(rd).lines();
    send(&mut wr, "this is not json").await;
    let v: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(v["error"]["code"], code::PARSE_ERROR);
    assert_eq!(v["id"], Value::Null);

    send(&mut wr, r#"{"jsonrpc":"1.0","id":5,"method":"status"}"#).await;
    let v: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(v["error"]["code"], code::INVALID_REQUEST);

    send(&mut wr, "[]").await;
    let v: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(v["error"]["code"], code::INVALID_REQUEST);

    // A notification (no id) gets no response; the batch reply arrives next, with 2 entries.
    send(&mut wr, r#"{"jsonrpc":"2.0","method":"status"}"#).await;
    send(&mut wr, r#"[{"jsonrpc":"2.0","id":1,"method":"status"},{"jsonrpc":"2.0","method":"status"},{"jsonrpc":"2.0","id":"two","method":"nope"}]"#).await;
    let v: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    let arr = v.as_array().expect("batch response");
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["id"], 1);
    assert_eq!(arr[0]["result"]["link"]["state"], "linked");
    assert_eq!(arr[1]["id"], "two");
    assert_eq!(arr[1]["error"]["code"], code::METHOD_NOT_FOUND);
    s.done().await;
}

#[tokio::test]
async fn link_and_stats_notifications() {
    let s = setup().await;
    let mut c = s.client().await;
    let mut notes = c.take_notifications().unwrap();
    let r = c
        .subscribe(&[Topic::Stats, Topic::Link, Topic::Stats])
        .await
        .unwrap();
    assert_eq!(r.topics, vec![Topic::Link, Topic::Stats]);

    // The current link state is sent right after subscribing.
    let n = next_note(&mut notes, "link.state").await;
    assert_eq!(n.params["state"], "linked");
    assert_eq!(n.params["generation"], 1);
    assert_eq!(n.params["device"]["fw"], "m80sim");

    for _ in 0..2 {
        let n = next_note(&mut notes, "stats").await;
        assert!(n.params["cpu"].is_u64());
        assert!(n.params["ts"].is_u64());
    }

    // Device restart: the UI sees the link go down and come back with a new generation.
    s.t.sim.restart();
    let mut saw_down = false;
    loop {
        let n = next_note(&mut notes, "link.state").await;
        if n.params["state"] != "linked" {
            saw_down = true;
        } else if n.params["generation"] == 2 {
            break;
        }
    }
    assert!(saw_down);

    let r = c.unsubscribe(&[Topic::Stats]).await.unwrap();
    assert_eq!(r.topics, vec![Topic::Link]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    while notes.try_recv().is_ok() {}
    tokio::time::sleep(Duration::from_millis(800)).await;
    while let Ok(n) = notes.try_recv() {
        assert_ne!(n.method, "stats", "unsubscribed");
    }
    s.done().await;
}

#[tokio::test]
async fn log_notifications() {
    let s = setup().await;
    let mut c = s.client().await;
    let mut notes = c.take_notifications().unwrap();
    c.subscribe(&[Topic::Log]).await.unwrap();
    s.t.sim.log(2, "net", "wifi lost").await.unwrap();
    let n = next_note(&mut notes, "device.log").await;
    assert_eq!(
        n.params,
        json!({"lvl": 2, "tag": "net", "msg": "wifi lost"})
    );
    s.done().await;
}

#[tokio::test]
async fn files_and_plugins_over_ipc() {
    let s = setup().await;
    let mut c = s.client().await;
    let mut notes = c.take_notifications().unwrap();
    c.subscribe(&[Topic::Transfers]).await.unwrap();
    let src = tempfile::tempdir().unwrap();
    let data = bytes(20_000, 9);
    let f = write_file(src.path(), "w.png", &data);
    // files.push queues the upload; its `transfers` notifications carry the returned xfer_id
    let r = c
        .files_push(f.to_str().unwrap(), "/wallpapers/w.png")
        .await
        .unwrap();
    loop {
        let n = next_note(&mut notes, "transfers").await;
        assert_eq!(n.params["xfer_id"], r.xfer_id);
        if n.params["state"] == "done" {
            assert_eq!(n.params["bytes"], 20_000);
            break;
        }
    }
    assert_eq!(
        std::fs::read(s.t.sim.root().join("wallpapers/w.png")).unwrap(),
        data
    );
    let (code_, _) = rpc_code(c.files_push("relative.png", "/x").await.unwrap_err());
    assert_eq!(code_, code::INVALID_PARAMS);

    let pkg = make_plugin(src.path(), "ipc.plugin", false);
    let r = c
        .plugins_install(pkg.to_str().unwrap(), true)
        .await
        .unwrap();
    assert_eq!(r.id, "ipc.plugin");
    let l = c.plugins_list().await.unwrap();
    assert_eq!(l.plugins.len(), 1);
    assert!(l.plugins[0].enabled);
    c.plugins_disable("ipc.plugin").await.unwrap();
    assert!(!c.plugins_list().await.unwrap().plugins[0].enabled);
    c.plugins_enable("ipc.plugin").await.unwrap();
    c.plugins_uninstall("ipc.plugin").await.unwrap();
    assert!(c.plugins_list().await.unwrap().plugins.is_empty());
    let (code_, data) = rpc_code(c.plugins_enable("ipc.plugin").await.unwrap_err());
    assert_eq!(code_, code::DEVICE_ERROR);
    assert_eq!(data.unwrap()["device_code"], 4);
    let bad = src.path().join("nopkg");
    std::fs::create_dir_all(&bad).unwrap();
    assert_eq!(
        rpc_code(
            c.plugins_install(bad.to_str().unwrap(), true)
                .await
                .unwrap_err()
        )
        .0,
        code::INVALID_PACKAGE
    );
    s.done().await;
}

#[tokio::test]
async fn requests_are_concurrent_per_connection() {
    let s = setup().await;
    let c = std::sync::Arc::new(s.client().await);
    s.t.sim.set_faults(m80_sim::Faults {
        delay: Duration::from_millis(5),
        ..Default::default()
    });
    // A long request: files.push now returns at once (queued), so list a directory one entry
    // per LIST page instead (300 device round trips).
    s.t.sim.update(|st| st.sd.list_page = 1);
    for i in 0..300 {
        write_file(s.t.sim.root(), &format!("big/{i:03}"), b"x");
    }
    let c2 = c.clone();
    let list =
        tokio::spawn(async move { c2.call_raw("files.list", json!({"path": "/big"})).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let st = timeout(Duration::from_millis(500), c.status())
        .await
        .expect("status not blocked by files.list");
    assert_eq!(st.unwrap().link.state, "linked");
    assert!(!list.is_finished(), "files.list still running");
    let l = list.await.unwrap().unwrap();
    assert_eq!(l["entries"].as_array().unwrap().len(), 300);
    s.done().await;
}

#[tokio::test]
async fn not_linked_error() {
    let s = setup().await;
    let c = s.client().await;
    s.t.sim.set_online(false);
    let mut rx = s.t.h.watch_link();
    rx.wait_for(|st| st.linked().is_none()).await.unwrap();
    assert_eq!(
        rpc_code(c.time_sync().await.unwrap_err()).0,
        code::NOT_LINKED
    );
    assert_eq!(
        rpc_code(c.plugins_list().await.unwrap_err()).0,
        code::NOT_LINKED
    );
    // status still works and reports why.
    let st = c.status().await.unwrap();
    assert_ne!(st.link.state, "linked");
    s.done().await;
}

#[tokio::test]
async fn many_clients() {
    let s = setup().await;
    let mut clients = vec![];
    for _ in 0..8 {
        clients.push(s.client().await);
    }
    let futs = clients.iter().map(|c| c.status());
    for r in futures_join(futs).await {
        assert_eq!(r.unwrap().link.state, "linked");
    }
    s.done().await;
}

async fn futures_join<F: std::future::Future>(fs: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut out = vec![];
    for f in fs {
        out.push(f.await);
    }
    out
}
