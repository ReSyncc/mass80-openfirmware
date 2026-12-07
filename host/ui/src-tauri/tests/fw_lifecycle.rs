//! fw-bridge's one lifecycle rule (`docs/contracts/fw-update/README.md` FU-C1, `ipc.md` §3): while
//! `FwStatus.job` exists without a `result`, `ServiceLifecycle.actions` lacks `restart` and `stop`, and
//! `restart_service` / `stop_service` change nothing. Checked against `fixtures/app_fw_lifecycle_actions.json` with
//! the Supervisor's own fakes (`tests/support`, unchanged), and end to end: a fake service's topic `fw` through the
//! bridge's relay into the Supervisor. On tokio's paused clock; nothing touches the real system.

mod support;

use std::future::Future;
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ipc::local::BoxStream;
use m80_ui_lib::bridge::{Bridge, EventSink};
use m80_ui_lib::fw::{self, FwRelay, EV_FW};
use m80_ui_lib::lifecycle::{AppEnv, Dialer, Platform, Supervisor, Timing};
use serde_json::{json, Value};
use support::*;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

fn fw_fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/fw-update/fixtures")
        .join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// An `FwStatus` whose job is in `stage` (None: no job); `finished` carries a result, every other stage none.
fn fw_status_at(stage: Option<&str>) -> Value {
    let mut st = fw_fixture("app_fw_event.json")["payload"].clone();
    st["job"] = match stage {
        None => Value::Null,
        Some("finished") => fw_fixture("app_fw_cancel.json")["result"]["job"].clone(),
        Some(s) => {
            let mut j = st["job"].clone();
            j["stage"] = json!(s);
            j
        }
    };
    st
}

fn action_names(r: &Rig) -> Vec<String> {
    serde_json::to_value(r.sup.state().actions)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

async fn running(spec: ServiceSpec) -> Rig {
    let mut r = Rig::macos();
    r.world.up(spec);
    r.run();
    r.until_state("running", 5.0).await;
    r
}

#[tokio::test(start_paused = true)]
async fn the_actions_follow_the_fixture_rows() {
    let f = fw_fixture("app_fw_lifecycle_actions.json");
    for row in f["rows"].as_array().unwrap() {
        assert_eq!(row["state"], "running", "{row}");
        let spec = match row["managed"].as_str().unwrap() {
            "login_item" => ServiceSpec::own(51515),
            "app" => ServiceSpec::spawned(51515),
            "elsewhere" => ServiceSpec::elsewhere(51515),
            m => panic!("managed {m}"),
        };
        let r = running(spec).await;
        assert_eq!(
            serde_json::to_value(r.sup.state().managed).unwrap(),
            row["managed"],
            "{row}"
        );
        let status = fw_status_at(row["fw_job"].as_str());
        r.sup.set_fw_job(fw::job_running(&status));
        let want: Vec<String> = serde_json::from_value(row["actions"].clone()).unwrap();
        assert_eq!(action_names(&r), want, "{row}");
    }
}

#[tokio::test(start_paused = true)]
async fn withheld_restart_and_stop_change_nothing() {
    let r = running(ServiceSpec::own(51515)).await;
    r.sup.set_fw_job(true);
    let s = r.sup.restart().await;
    assert_eq!(s.state.as_str(), "running");
    let s = r.sup.stop().await;
    assert_eq!(s.state.as_str(), "running");
    assert!(r.world.calls_of("stop").is_empty() && r.world.calls_of("start").is_empty());
    assert!(r
        .history()
        .iter()
        .all(|t| t.event != "restart_requested" && t.event != "stop_done"));
    assert_eq!(r.world.live_pid(), Some(51515));

    // The job ended: both are offered again, and Stop stops.
    r.sup.set_fw_job(false);
    assert!(action_names(&r).contains(&"stop".to_owned()));
    assert_eq!(r.sup.stop().await.state.as_str(), "stopped");
    assert_eq!(r.world.calls_of("stop").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_job_belongs_to_the_connection() {
    let mut r = Rig::macos();
    r.run();
    // Not connected: nothing to withhold, and nothing is remembered for later.
    r.sup.set_fw_job(true);
    r.world.up(ServiceSpec::own(51515));
    r.until_state("running", 30.0).await;
    assert!(action_names(&r).contains(&"restart".to_owned()));

    r.sup.set_fw_job(true);
    assert!(!action_names(&r).contains(&"restart".to_owned()));
    // The service ends mid-job (the job ends with it) and launchd brings a new one back.
    r.world.crash(11);
    r.until("the end noticed", 30.0, |r| r.state_name() != "running")
        .await;
    r.world.up(ServiceSpec::own(51600));
    r.until_state("running", 60.0).await;
    // A new connection starts without the job, until its own topic says otherwise.
    assert_eq!(
        action_names(&r),
        ["restart", "stop", "open_logs", "copy_details"]
    );
}

// ---- end to end: the fake service's topic `fw` → the bridge → the relay → the Supervisor ---------------------

/// The fake service's `fw` side: its current `FwStatus` and the connections to push notifications to.
#[derive(Default, Clone)]
struct FwSide {
    status: Arc<Mutex<Value>>,
    conns: Arc<Mutex<Vec<mpsc::UnboundedSender<Value>>>>,
}

impl FwSide {
    /// The service's status changes: it sends the whole FwStatus to every subscriber.
    fn set(&self, st: Value) {
        *self.status.lock().unwrap() = st.clone();
        let n = json!({"jsonrpc": "2.0", "method": "fw", "params": st});
        for c in self.conns.lock().unwrap().iter() {
            let _ = c.send(n.clone());
        }
    }
}

/// The world's service in memory (like `support::FakeNet`) that also speaks `fw`.
struct FwNet {
    world: Arc<World>,
    fw: FwSide,
}

impl Dialer for FwNet {
    fn dial<'a>(
        &'a self,
        _endpoint: &'a str,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxStream>> + Send + 'a>> {
        Box::pin(async move {
            let Some(pid) = self.world.live_pid() else {
                return Err(io::ErrorKind::ConnectionRefused.into());
            };
            let (a, b) = tokio::io::duplex(1 << 16);
            let (tx, rx) = mpsc::unbounded_channel();
            self.fw.conns.lock().unwrap().push(tx);
            tokio::spawn(serve_fw(b, ServiceSpec::own(pid), self.fw.clone(), rx));
            Ok(Box::new(a) as BoxStream)
        })
    }
}

async fn serve_fw<S: AsyncRead + AsyncWrite + Send + 'static>(
    stream: S,
    spec: ServiceSpec,
    fw: FwSide,
    mut push: mpsc::UnboundedReceiver<Value>,
) {
    let (rd, mut wr) = tokio::io::split(stream);
    let mut lines = BufReader::new(rd).lines();
    let mut fw_subscribed = false;
    loop {
        let out: Vec<Value> = tokio::select! {
            l = lines.next_line() => {
                let Ok(Some(line)) = l else { return };
                let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
                let id = req["id"].clone();
                let method = req["method"].as_str().unwrap_or_default().to_owned();
                let params = req["params"].clone();
                let current = fw.status.lock().unwrap().clone();
                let mut pushes = Vec::new();
                let result = match method.as_str() {
                    "status" => spec.status(),
                    "subscribe" => {
                        if params["topics"].as_array().unwrap().contains(&json!("fw")) && !fw_subscribed {
                            fw_subscribed = true;
                            pushes.push(json!({"jsonrpc": "2.0", "method": "fw", "params": current}));
                        }
                        json!({"topics": params["topics"]})
                    }
                    "fw.status" => current,
                    _ => json!({"method": method, "params": params}),
                };
                std::iter::once(json!({"jsonrpc": "2.0", "id": id, "result": result})).chain(pushes).collect()
            }
            p = push.recv() => match p {
                Some(n) if fw_subscribed => vec![n],
                Some(_) => continue,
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

#[tokio::test(start_paused = true)]
async fn the_services_job_withholds_restart_and_stop_end_to_end() {
    let world = World::new(Platform::Macos);
    world.up(ServiceSpec::own(51515));
    let fw_side = FwSide::default();
    // At connection the service is writing the keyboard's firmware.
    fw_side.set(fw_status_at(Some("writing")));

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("m80d"), b"fake").unwrap();
    let empty = dir.path().join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    let env = AppEnv {
        platform: Platform::Macos,
        exe_dir: app,
        m80d_bin: None,
        path_var: Some(empty.into_os_string()),
        socket_override: Some(SOCKET_FIX.into()),
        state_dir: dir.path().join("state"),
        spawn_stderr: dir.path().join("logs").join("m80d.log"),
    };
    world.with(|w| w.state_file = Some(env.state_file()));

    // As lib.rs wires them.
    let rec = Arc::new(Recorder::default());
    let sink: Arc<dyn EventSink> = rec.clone();
    let (relay, bridge_sink) = FwRelay::new(sink.clone());
    let bridge = Arc::new(Bridge::new(DEFAULT_ENDPOINT.into(), bridge_sink));
    let sup = Supervisor::new(
        env,
        Arc::new(FakeRunner(world.clone())),
        Arc::new(FwNet {
            world: world.clone(),
            fw: fw_side.clone(),
        }),
        bridge.clone(),
        sink,
        Timing::default(),
    );
    let s2 = sup.clone();
    let relay_task = tokio::spawn(
        relay
            .clone()
            .run(bridge.clone(), Arc::new(move |on| s2.set_fw_job(on))),
    );
    fw::remember_topic(&bridge).await;
    let s3 = sup.clone();
    let sup_task = tokio::spawn(async move { s3.run().await });

    let names = |s: &Supervisor| -> Vec<String> {
        serde_json::from_value(serde_json::to_value(s.state().actions).unwrap()).unwrap()
    };
    let until = |what: &'static str, f: Box<dyn Fn() -> bool>| async move {
        for _ in 0..3000 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for {what}");
    };
    let s = sup.clone();
    until(
        "running",
        Box::new(move || s.state().state.as_str() == "running"),
    )
    .await;
    let s = sup.clone();
    until(
        "the job withheld",
        Box::new(move || !names(&s).contains(&"restart".to_owned())),
    )
    .await;
    assert_eq!(names(&sup), ["open_logs", "copy_details"]);
    // The webview hears about it too: `m80:fw` with the job, and `m80:service` without the two actions.
    let r = rec.clone();
    until("m80:fw", Box::new(move || !r.of(EV_FW).is_empty())).await;
    assert_eq!(rec.of(EV_FW)[0]["job"]["stage"], "writing");
    let r = rec.clone();
    until(
        "m80:service without restart",
        Box::new(move || {
            r.of("m80:service").last().is_some_and(|v| {
                v["state"] == "running" && v["actions"] == json!(["open_logs", "copy_details"])
            })
        }),
    )
    .await;
    // Restart and Stop change nothing while the job runs.
    assert_eq!(sup.restart().await.state.as_str(), "running");
    assert_eq!(sup.stop().await.state.as_str(), "running");
    assert!(world.calls_of("stop").is_empty() && world.calls_of("start").is_empty());

    // The job finishes (cancelled): both come back.
    fw_side.set(fw_status_at(Some("finished")));
    let s = sup.clone();
    until(
        "restart offered again",
        Box::new(move || names(&s).contains(&"restart".to_owned())),
    )
    .await;
    assert_eq!(
        names(&sup),
        ["restart", "stop", "open_logs", "copy_details"]
    );
    let r = rec.clone();
    until(
        "m80:fw finished",
        Box::new(move || {
            r.of(EV_FW)
                .last()
                .is_some_and(|v| v["job"]["stage"] == "finished")
        }),
    )
    .await;

    relay_task.abort();
    sup_task.abort();
}
