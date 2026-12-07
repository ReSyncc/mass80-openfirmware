//! fw-bridge (`docs/contracts/fw-update/ipc.md` §3): each `fw_*` command against an in-process fake JSON-RPC
//! server that answers the contract's `fixtures/app_fw_*.json`; the generic `rpc` command's refusal of `fw.*`; the
//! topic `fw` arriving as `m80:fw` (coalesced, and `fw.status` when the service becomes `running`) and reaching the
//! Supervisor's gate. Nothing here touches the real service: the fake listens on a socket in a temporary directory.

#![cfg(unix)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ui_lib::bridge::{Bridge, EventSink, UiError, EV_NOTIFICATION};
use m80_ui_lib::fw::{self, FwRelay, EV_FW, RPC_REFUSED};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/fw-update/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[derive(Default)]
struct Recorder(Mutex<Vec<(String, Value)>>);

impl EventSink for Recorder {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_owned(), payload));
    }
}

impl Recorder {
    fn of(&self, name: &str) -> Vec<Value> {
        let all = self.0.lock().unwrap().clone();
        all.into_iter()
            .filter(|e| e.0 == name)
            .map(|e| e.1)
            .collect()
    }
}

async fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

/// How the fake answers.
#[derive(Clone)]
struct Script {
    /// The `FwStatus` it sends on subscribe and answers `fw.status` with (None: a service without `fw`, which
    /// answers `-32601` and refuses the topic with `-32602`).
    status: Option<Value>,
    /// `fw.start` answers this error (`code`, `message`, `data`) instead of its result.
    start_error: Option<Value>,
}

impl Script {
    fn with_fw() -> Script {
        Script {
            status: Some(fixture("app_fw_status.json")["result"].clone()),
            start_error: None,
        }
    }
}

/// The fake service: its requests in order, and a way to push notifications to every connection.
struct Fake {
    log: Arc<Mutex<Vec<(String, Value)>>>,
    conns: Arc<Mutex<Vec<mpsc::UnboundedSender<Value>>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Fake {
    fn start(path: &Path, script: Script) -> Fake {
        let listener = UnixListener::bind(path).unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let conns = Arc::new(Mutex::new(Vec::new()));
        let (l, c) = (log.clone(), conns.clone());
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (tx, rx) = mpsc::unbounded_channel();
                c.lock().unwrap().push(tx);
                tokio::spawn(serve(stream, script.clone(), l.clone(), rx));
            }
        });
        Fake { log, conns, task }
    }

    fn requests(&self) -> Vec<(String, Value)> {
        self.log.lock().unwrap().clone()
    }

    fn methods(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.0).collect()
    }

    /// Pushes a `fw` notification with `status` to every connection.
    fn push_fw(&self, status: Value) {
        let n = json!({"jsonrpc": "2.0", "method": "fw", "params": status});
        for c in self.conns.lock().unwrap().iter() {
            let _ = c.send(n.clone());
        }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn args_of(name: &str) -> Value {
    fixture(name)["args"].clone()
}

async fn serve(
    stream: UnixStream,
    script: Script,
    log: Arc<Mutex<Vec<(String, Value)>>>,
    mut push: mpsc::UnboundedReceiver<Value>,
) {
    let (rd, mut wr) = stream.into_split();
    let mut lines = BufReader::new(rd).lines();
    let mut subscribed = BTreeSet::<String>::new();
    loop {
        let out: Vec<Value> = tokio::select! {
            l = lines.next_line() => {
                let Ok(Some(line)) = l else { return };
                let req: Value = serde_json::from_str(&line).unwrap();
                let id = req["id"].clone();
                let method = req["method"].as_str().unwrap().to_owned();
                let params = req["params"].clone();
                log.lock().unwrap().push((method.clone(), params.clone()));
                let ok = |r: Value| json!({"jsonrpc": "2.0", "id": id, "result": r});
                let err = |e: Value| json!({"jsonrpc": "2.0", "id": id, "error": e});
                let mut pushes = Vec::new();
                let reply = match (method.as_str(), &script.status) {
                    ("subscribe", st) => {
                        let topics: Vec<String> = serde_json::from_value(params["topics"].clone()).unwrap();
                        if topics.iter().any(|t| t == "fw") && st.is_none() {
                            err(json!({"code": -32602, "message": "unknown topic `fw`"}))
                        } else {
                            for t in topics {
                                if subscribed.insert(t.clone()) && t == "fw" {
                                    // m80d: the whole FwStatus at once on subscribe.
                                    pushes.push(json!({"jsonrpc": "2.0", "method": "fw", "params": st}));
                                }
                            }
                            ok(json!({"topics": subscribed}))
                        }
                    }
                    (m, None) if m.starts_with("fw.") => {
                        err(json!({"code": -32601, "message": format!("unknown method `{m}`")}))
                    }
                    ("fw.status", Some(st)) => ok(st.clone()),
                    ("fw.check", _) if params == args_of("app_fw_check.json") => {
                        ok(fixture("app_fw_check.json")["result"].clone())
                    }
                    ("fw.start", _) if params == args_of("app_fw_start.json") => match &script.start_error {
                        Some(e) => err(e.clone()),
                        None => ok(fixture("app_fw_start.json")["result"].clone()),
                    },
                    ("fw.cancel", _) if params == args_of("app_fw_cancel.json") => {
                        ok(fixture("app_fw_cancel.json")["result"].clone())
                    }
                    ("fw.retry", _) if params == args_of("app_fw_retry.json") => {
                        ok(fixture("app_fw_retry.json")["result"].clone())
                    }
                    ("fw.dismiss", _) if params == args_of("app_fw_dismiss.json") => {
                        ok(fixture("app_fw_dismiss.json")["result"].clone())
                    }
                    (m, _) if m.starts_with("fw.") => {
                        err(json!({"code": -32602, "message": "params the fixtures do not have", "data": {"key": "?"}}))
                    }
                    _ => ok(json!({"method": method, "params": params})),
                };
                std::iter::once(reply).chain(pushes).collect()
            }
            p = push.recv() => match p {
                Some(n) => vec![n],
                None => return,
            },
        };
        for v in out {
            let mut s = v.to_string();
            s.push('\n');
            if wr.write_all(s.as_bytes()).await.is_err() {
                return;
            }
        }
    }
}

fn sock(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("m80d.sock")
}

/// A bridge on its own (`Bridge::run`, the pre-lifecycle mode the bridge tests use), connected to the fake.
async fn connected(
    path: &Path,
    sink: Arc<dyn EventSink>,
) -> (Arc<Bridge>, tokio::task::JoinHandle<()>) {
    let b = Arc::new(Bridge::with_retry(
        path.to_string_lossy().into_owned(),
        sink,
        Duration::from_millis(20),
        Duration::from_millis(60),
    ));
    let b2 = b.clone();
    let run = tokio::spawn(async move { b2.run().await });
    let b3 = b.clone();
    wait_for("connection", move || {
        b3.connection_state()["connected"] == json!(true)
    })
    .await;
    (b, run)
}

struct Nothing;
impl EventSink for Nothing {
    fn emit(&self, _: &str, _: Value) {}
}

#[tokio::test]
async fn each_fw_command_relays_its_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let fake = Fake::start(&path, Script::with_fw());
    let (b, run) = connected(&path, Arc::new(Nothing)).await;

    let a = |n: &str| args_of(n);
    let r = |n: &str| fixture(n)["result"].clone();
    assert_eq!(fixture("app_fw_status.json")["args"], Value::Null);
    assert_eq!(fw::status(&b).await.unwrap(), r("app_fw_status.json"));
    assert_eq!(
        fw::check(&b, a("app_fw_check.json")["source"].clone())
            .await
            .unwrap(),
        r("app_fw_check.json")
    );
    let start = a("app_fw_start.json");
    assert_eq!(
        fw::start(&b, start["source"].clone(), start["confirm"].clone())
            .await
            .unwrap(),
        r("app_fw_start.json")
    );
    let job = |n: &str| a(n)["job_id"].as_u64().unwrap();
    assert_eq!(
        fw::cancel(&b, job("app_fw_cancel.json")).await.unwrap(),
        r("app_fw_cancel.json")
    );
    assert_eq!(
        fw::retry(&b, job("app_fw_retry.json")).await.unwrap(),
        r("app_fw_retry.json")
    );
    assert_eq!(
        fw::dismiss(&b, job("app_fw_dismiss.json")).await.unwrap(),
        r("app_fw_dismiss.json")
    );

    // One service call each, with the contract's params: the command's arguments, nothing added (no `dry_run`).
    let calls: Vec<(String, Value)> = fake
        .requests()
        .into_iter()
        .filter(|r| r.0.starts_with("fw."))
        .collect();
    assert_eq!(
        calls,
        vec![
            ("fw.status".to_owned(), json!({})),
            ("fw.check".to_owned(), a("app_fw_check.json")),
            ("fw.start".to_owned(), a("app_fw_start.json")),
            ("fw.cancel".to_owned(), a("app_fw_cancel.json")),
            ("fw.retry".to_owned(), a("app_fw_retry.json")),
            ("fw.dismiss".to_owned(), a("app_fw_dismiss.json")),
        ]
    );
    run.abort();
}

#[tokio::test]
async fn a_refused_start_carries_the_services_error() {
    let f = fixture("app_fw_error_refused.json");
    assert_eq!(f["command"], "fw_start");
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let error = &f["error"];
    let _fake = Fake::start(
        &path,
        Script {
            start_error: Some(
                json!({"code": error["code"], "message": error["message"], "data": error["data"]}),
            ),
            ..Script::with_fw()
        },
    );
    let (b, run) = connected(&path, Arc::new(Nothing)).await;
    let e = fw::start(
        &b,
        f["args"]["source"].clone(),
        f["args"]["confirm"].clone(),
    )
    .await
    .unwrap_err();
    // `{"kind": "rpc", "code": -32010, "message", "data"}`, the service's `data` unchanged.
    assert_eq!(serde_json::to_value(&e).unwrap(), *error);
    run.abort();
}

#[tokio::test]
async fn fw_commands_answer_service_down_while_the_service_is_not_running() {
    let f = fixture("app_fw_error_service_down.json");
    assert_eq!(f["command"], "fw_start");
    // The fixture's endpoint; the bridge is never connected, so nothing is dialled.
    let endpoint = "/Users/me/Library/Application Support/dev.m80.m80d/m80d.sock";
    let b = Bridge::new(endpoint.into(), Arc::new(Nothing));
    let e = fw::start(
        &b,
        f["args"]["source"].clone(),
        f["args"]["confirm"].clone(),
    )
    .await
    .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), f["error"]);
    for e in [
        fw::status(&b).await.unwrap_err(),
        fw::check(&b, json!({"kind": "bundled"})).await.unwrap_err(),
        fw::cancel(&b, 7).await.unwrap_err(),
        fw::retry(&b, 7).await.unwrap_err(),
        fw::dismiss(&b, 7).await.unwrap_err(),
    ] {
        assert_eq!(
            serde_json::to_value(&e).unwrap()["kind"],
            "service_down",
            "{e:?}"
        );
    }
}

#[tokio::test]
async fn rpc_refuses_every_fw_method_without_calling_the_service() {
    let f = fixture("app_fw_rpc_forbidden.json");
    assert_eq!(f["command"], "rpc");
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let fake = Fake::start(&path, Script::with_fw());
    let (b, run) = connected(&path, Arc::new(Nothing)).await;

    let method = f["args"]["method"].as_str().unwrap();
    let e = fw::passthrough(&b, method, Some(f["args"]["params"].clone()))
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), f["error"]);
    for m in [
        "fw.status",
        "fw.check",
        "fw.start",
        "fw.cancel",
        "fw.retry",
        "fw.dismiss",
        "fw.rehearse",
        "fw.",
    ] {
        assert_eq!(
            fw::passthrough(&b, m, None).await.unwrap_err(),
            UiError::Internal {
                message: RPC_REFUSED.into()
            },
            "{m}"
        );
    }
    // Everything else is the generic passthrough, unchanged.
    assert_eq!(
        fw::passthrough(&b, "power.get", None).await.unwrap(),
        json!({"method": "power.get", "params": {}})
    );
    assert_eq!(
        fw::passthrough(&b, "fwx.get", Some(json!({"a": 1})))
            .await
            .unwrap(),
        json!({"method": "fwx.get", "params": {"a": 1}})
    );
    // Not one `fw.*` request reached the service.
    assert!(
        fake.methods().iter().all(|m| !m.starts_with("fw.")),
        "{:?}",
        fake.methods()
    );
    run.abort();
}

#[test]
fn the_rpc_command_goes_through_the_refusal() {
    // lib.rs's `rpc` command is `fw::passthrough`, and no other command forwards an arbitrary method.
    let lib =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let body = lib
        .split("async fn rpc(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("lib.rs has the rpc command");
    assert!(
        body.contains("fw::passthrough(&b, &method, params)"),
        "{body}"
    );
    assert_eq!(
        lib.matches(".rpc(").count(),
        0,
        "lib.rs calls Bridge::rpc directly"
    );
}

/// A relay over a bridge connected to the fake; the gate records what the Supervisor is told.
struct Topic {
    rec: Arc<Recorder>,
    gate: Arc<Mutex<Vec<bool>>>,
    relay: Arc<FwRelay>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Topic {
    fn drop(&mut self) {
        self.tasks.iter().for_each(|t| t.abort());
    }
}

async fn topic(path: &Path) -> Topic {
    let rec = Arc::new(Recorder::default());
    let (relay, tap) = FwRelay::new(rec.clone());
    let b = Arc::new(Bridge::with_retry(
        path.to_string_lossy().into_owned(),
        tap,
        Duration::from_millis(20),
        Duration::from_millis(60),
    ));
    fw::remember_topic(&b).await;
    let gate = Arc::new(Mutex::new(Vec::new()));
    let g = gate.clone();
    let r = tokio::spawn(
        relay
            .clone()
            .run(b.clone(), Arc::new(move |on| g.lock().unwrap().push(on))),
    );
    let b2 = b.clone();
    let run = tokio::spawn(async move { b2.run().await });
    Topic {
        rec,
        gate,
        relay,
        tasks: vec![r, run],
    }
}

#[tokio::test]
async fn the_fw_topic_arrives_as_m80_fw() {
    let event = fixture("app_fw_event.json");
    assert_eq!(event["event"], EV_FW);
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let fake = Fake::start(
        &path,
        Script {
            status: Some(event["payload"].clone()),
            ..Script::with_fw()
        },
    );
    let t = topic(&path).await;
    let rec = t.rec.clone();
    wait_for("m80:fw", move || !rec.of(EV_FW).is_empty()).await;
    tokio::time::sleep(fw::COALESCE * 3).await;
    // The subscribe notification and the `fw.status` asked for at `running`: the service's FwStatus unchanged
    // (normally one event, both fall in one window).
    let got = t.rec.of(EV_FW);
    assert!(got.iter().all(|e| *e == event["payload"]), "{got:#?}");
    // Not also as a generic notification.
    assert!(t.rec.of(EV_NOTIFICATION).is_empty());
    // The bridge subscribed the topic and asked for `fw.status` once the service was confirmed.
    let reqs = fake.requests();
    assert!(
        reqs.contains(&("subscribe".to_owned(), json!({"topics": ["fw"]}))),
        "{reqs:?}"
    );
    assert_eq!(
        fake.methods().iter().filter(|m| *m == "fw.status").count(),
        1
    );
    assert_eq!(t.relay.last(), Some(event["payload"].clone()));

    // A later notification is the next event.
    let mut later = event["payload"].clone();
    later["job"]["progress"]["done"] = json!(800_000);
    fake.push_fw(later.clone());
    let rec = t.rec.clone();
    wait_for("the later m80:fw", move || {
        rec.of(EV_FW).last() == Some(&later)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn several_fw_notifications_within_100ms_are_one_event_the_last() {
    let rec = Arc::new(Recorder::default());
    let (relay, tap) = FwRelay::new(rec.clone());
    // Never connected: nothing here calls the service.
    let b = Arc::new(Bridge::new(
        "/nonexistent/m80d.sock".into(),
        Arc::new(Nothing),
    ));
    let gate = Arc::new(Mutex::new(Vec::new()));
    let g = gate.clone();
    let run = tokio::spawn(
        relay
            .clone()
            .run(b, Arc::new(move |on| g.lock().unwrap().push(on))),
    );
    let note = |done: u64| {
        let mut s = fixture("app_fw_event.json")["payload"].clone();
        s["job"]["progress"]["done"] = json!(done);
        json!({"method": "fw", "params": s})
    };
    let base = tokio::time::Instant::now();
    for done in [1, 2, 3] {
        tap.emit(EV_NOTIFICATION, note(done));
    }
    tokio::time::sleep_until(base + Duration::from_millis(50)).await;
    tap.emit(EV_NOTIFICATION, note(4));
    // Every other event passes through unchanged.
    tap.emit("m80:link", json!({"state": "linked"}));
    tap.emit(
        EV_NOTIFICATION,
        json!({"method": "power", "params": {"display": "on"}}),
    );
    tokio::time::sleep_until(base + Duration::from_millis(99)).await;
    assert!(rec.of(EV_FW).is_empty(), "nothing before the window ends");
    tokio::time::sleep_until(base + Duration::from_millis(150)).await;
    assert_eq!(rec.of(EV_FW), vec![note(4)["params"].clone()]);
    // The next one opens a new window.
    tap.emit(EV_NOTIFICATION, note(5));
    tokio::time::sleep_until(base + Duration::from_millis(400)).await;
    assert_eq!(
        rec.of(EV_FW),
        vec![note(4)["params"].clone(), note(5)["params"].clone()]
    );
    assert_eq!(rec.of("m80:link"), vec![json!({"state": "linked"})]);
    assert_eq!(
        rec.of(EV_NOTIFICATION),
        vec![json!({"method": "power", "params": {"display": "on"}})]
    );
    // Each status reached the gate at once: a job writing, so on.
    assert_eq!(*gate.lock().unwrap(), vec![true; 5]);
    run.abort();
}

#[tokio::test]
async fn the_job_reaches_the_supervisors_gate() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    // At connection: a job writing (no result).
    let writing = fixture("app_fw_event.json")["payload"].clone();
    let fake = Fake::start(
        &path,
        Script {
            status: Some(writing.clone()),
            ..Script::with_fw()
        },
    );
    let t = topic(&path).await;
    let gate = t.gate.clone();
    wait_for("gate on", move || {
        gate.lock().unwrap().last() == Some(&true)
    })
    .await;

    // Cancelled: the job has a result, so it no longer runs.
    fake.push_fw(fixture("app_fw_cancel.json")["result"].clone());
    let gate = t.gate.clone();
    wait_for("gate off", move || {
        gate.lock().unwrap().last() == Some(&false)
    })
    .await;
    // Dismissed: no job at all.
    fake.push_fw(fixture("app_fw_dismiss.json")["result"].clone());
    let rec = t.rec.clone();
    wait_for("the dismissed status", move || {
        rec.of(EV_FW).last() == Some(&fixture("app_fw_dismiss.json")["result"])
    })
    .await;
    assert_eq!(t.gate.lock().unwrap().last(), Some(&false));
    assert!(!t.gate.lock().unwrap().is_empty() && t.gate.lock().unwrap()[0]);
}

#[tokio::test]
async fn a_service_without_fw_leaves_no_status_and_no_job() {
    let dir = tempfile::tempdir().unwrap();
    let path = sock(&dir);
    let fake = Fake::start(
        &path,
        Script {
            status: None,
            start_error: None,
        },
    );
    let t = topic(&path).await;
    let f = &fake;
    wait_for("fw.status asked", move || {
        f.methods().contains(&"fw.status".to_owned())
    })
    .await;
    tokio::time::sleep(fw::COALESCE * 3).await;
    assert!(t.rec.of(EV_FW).is_empty());
    assert_eq!(t.relay.last(), None);
    assert!(t.gate.lock().unwrap().iter().all(|on| !on));
}
