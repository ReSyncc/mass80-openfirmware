//! The link reporter end to end (`docs/contracts/lifecycle/README.md` "The link reporter"): a service whose
//! connector fails the way a held or refused port fails, or reaches a device the handshake refuses, then
//! m80-sim. `link.port_busy`, `link.port_denied` and `link.incompatible` are set with the contract's texts
//! (`fixtures/problems_examples.json`, the paths substituted) and cleared when the link comes up or fails
//! for another reason; the activity entries are `fixtures/activity_problem_entries.json`.
//!
//! No serial port is opened: the connectors are `FnConnector`s and the ports come from the harness's
//! fake lister (or the configured path).

mod common;

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use m80_ipc::api::service::{Problem, Severity};
use m80_link::{BoxTransport, FnConnector, IncomingRequest, Session, SessionConfig};
use m80_proto::chan::control::{self, HelloRsp, Info};
use m80_proto::msg::{Bytes, ErrorCode};
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::activity::activity;
use m80d::features::lifecycle::problems;
use m80d::{Extensions, ServiceHandle, WithoutFeatures};
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tokio::time::timeout;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/lifecycle/fixtures")
        .join(name);
    let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The example of `id`, with `since_ms` and the port's path as the test has them.
fn example(id: &str, since_ms: u64, path: Option<(&str, &str)>) -> Problem {
    let mut v = fixture("problems_examples.json")[id].clone();
    v["since_ms"] = since_ms.into();
    if let (Some((from, to)), Some(d)) = (path, v["detail"].as_str()) {
        v["detail"] = d.replace(from, to).into();
    }
    serde_json::from_value(v).unwrap()
}

#[derive(Clone)]
enum Mode {
    Fail(Arc<dyn Fn() -> io::Error + Send + Sync>),
    /// A scripted device answering HELLO with this protocol major and frame limit.
    Device {
        proto: u32,
        max_frame: u32,
    },
    Sim,
}

fn fail(k: io::ErrorKind, msg: &'static str) -> Mode {
    Mode::Fail(Arc::new(move || io::Error::new(k, msg)))
}

/// A connector the test switches between failing, a scripted device and the simulator.
#[derive(Clone)]
struct Switch(Arc<Mutex<Mode>>);

impl Switch {
    fn set(&self, m: Mode) {
        *self.0.lock().unwrap() = m;
    }
}

fn switch(mode: Mode, sim: &Sim) -> (Switch, Arc<FnConnector>) {
    let s = Switch(Arc::new(Mutex::new(mode)));
    let sim_conn = sim.connector();
    let sw = s.clone();
    let conn = Arc::new(FnConnector::new("fake://switch", move || {
        let mode = sw.0.lock().unwrap().clone();
        let sim_conn = sim_conn.clone();
        Box::pin(async move {
            match mode {
                Mode::Fail(e) => Err(e()),
                Mode::Sim => m80_link::Connector::connect(&*sim_conn).await,
                Mode::Device { proto, max_frame } => {
                    let (a, b) = tokio::io::duplex(64 * 1024);
                    let (in_tx, in_rx) = mpsc::channel(8);
                    let (ev_tx, _) = broadcast::channel(8);
                    let s = Session::spawn(b, SessionConfig::default(), in_tx, ev_tx);
                    tokio::spawn(device(s, in_rx, proto, max_frame));
                    Ok(Box::new(a) as BoxTransport)
                }
            }
        })
    }));
    (s, conn)
}

async fn device(
    _session: m80_link::SessionHandle,
    mut incoming: mpsc::Receiver<IncomingRequest>,
    proto: u32,
    max_frame: u32,
) {
    while let Some(req) = incoming.recv().await {
        match (req.chan, req.method) {
            (0, control::method::HELLO) => {
                req.respond(&HelloRsp {
                    proto,
                    fw: "m80fw".into(),
                    fw_ver: "9.0.0".into(),
                    device_id: Bytes(vec![1, 2, 3, 4, 5, 6]),
                    max_frame,
                    caps: vec![],
                    boot_id: Some(1),
                })
                .await
            }
            (0, control::method::INFO) => req.respond(&Info::default()).await,
            _ => req.error(ErrorCode::UnknownMethod, "unknown method").await,
        }
    }
}

/// A service on the switchable connector.
fn service(mode: Mode, cfg: impl FnOnce(&mut Config), extensions: Extensions) -> (Harness, Switch) {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let (sw, conn) = switch(mode, &sim);
    let mut c = base_config(store.path());
    // The incompatible device is retried after backoff_max.
    c.link.backoff_max_secs = 1;
    cfg(&mut c);
    (start_with_ext(sim, conn, c, sd, store, extensions), sw)
}

/// Waits until the link problems (ids `link.*`) satisfy `pred`; returns them.
async fn link_problems(
    h: &ServiceHandle,
    what: &str,
    pred: impl Fn(&[Problem]) -> bool,
) -> Vec<Problem> {
    let ps = problems(h);
    let mut w = ps.watch();
    timeout(Duration::from_secs(120), async {
        loop {
            let l: Vec<Problem> = ps
                .list()
                .into_iter()
                .filter(|p| p.feature == "link")
                .collect();
            if pred(&l) {
                return l;
            }
            w.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

fn ids(l: &[Problem]) -> Vec<&str> {
    l.iter().map(|p| p.id.as_str()).collect()
}

fn problem_entries(h: &ServiceHandle) -> Vec<(String, String, Value)> {
    let mut v = activity(h).unwrap().recent(100);
    v.reverse();
    v.into_iter()
        .filter(|e| e.kind == "problem")
        .map(|e| (e.title, e.detail, e.data.unwrap_or(Value::Null)))
        // Only the link reporter's (other features may report while the sim is linked).
        .filter(|e| e.2["feature"] == "link")
        .collect()
}

/// The fixture's port: the configured serial path names it in the detail.
const FIXTURE_PORT: &str = "/dev/cu.usbmodem1101";

#[tokio::test]
async fn a_busy_port_until_the_keyboard_links() {
    let (t, sw) = service(
        fail(io::ErrorKind::ResourceBusy, "Resource busy"),
        |c| c.link.endpoint = format!("serial://{FIXTURE_PORT}"),
        Extensions::default(),
    );
    let l = link_problems(&t.h, "link.port_busy", |l| ids(l) == ["link.port_busy"]).await;
    assert_eq!(l[0], example("link.port_busy", l[0].since_ms, None));
    // status.problems carries it as the fixture's status does.
    let st = fixture("ipc_status.json");
    let want: Problem = serde_json::from_value(st["result"]["problems"][0].clone()).unwrap();
    let got =
        t.h.status()
            .problems
            .into_iter()
            .find(|p| p.id == "link.port_busy")
            .unwrap();
    assert_eq!(
        got,
        Problem {
            since_ms: got.since_ms,
            ..want
        }
    );
    let since = got.since_ms;

    // Still busy at the next attempts: unchanged.
    let mut rx = t.h.watch_link();
    rx.wait_for(|s| matches!(s, m80_link::LinkState::Waiting { attempt, .. } if *attempt >= 2))
        .await
        .unwrap();
    assert_eq!(problems(&t.h).list()[0].since_ms, since);

    sw.set(Mode::Sim);
    t.linked(1).await;
    link_problems(&t.h, "cleared", |l| l.is_empty()).await;

    // The activity entries: set, then cleared.
    let want: Vec<(String, String, Value)> = fixture("activity_problem_entries.json")
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["title"].as_str().unwrap().into(),
                e["detail"].as_str().unwrap().into(),
                e["data"].clone(),
            )
        })
        .collect();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while problem_entries(&t.h).len() < 2 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(problem_entries(&t.h), want);
    t.shutdown().await;
}

#[tokio::test]
async fn the_port_is_found_by_enumeration() {
    // `auto`: the harness's lister has one matching port, /dev/cu.usbmodem-fake.
    let (t, _sw) = service(
        fail(io::ErrorKind::ResourceBusy, "Resource busy"),
        |_| {},
        Extensions::default(),
    );
    let l = link_problems(&t.h, "link.port_busy", |l| ids(l) == ["link.port_busy"]).await;
    assert_eq!(
        l[0],
        example(
            "link.port_busy",
            l[0].since_ms,
            Some((FIXTURE_PORT, "/dev/cu.usbmodem-fake"))
        )
    );
    t.shutdown().await;
}

#[tokio::test]
async fn a_refused_port_then_another_reason() {
    let (t, sw) = service(
        fail(io::ErrorKind::PermissionDenied, "Permission denied"),
        |c| c.link.endpoint = "/dev/ttyACM0".into(),
        Extensions::default(),
    );
    let l = link_problems(&t.h, "link.port_denied", |l| ids(l) == ["link.port_denied"]).await;
    let want = example("link.port_denied", l[0].since_ms, None);
    assert_eq!((l[0].severity, &l[0].title), (Severity::Error, &want.title));
    if cfg!(target_os = "linux") {
        assert_eq!(l[0], want, "the contract's Linux text");
    } else {
        assert_eq!(l[0].detail, "/dev/ttyACM0: permission denied.");
    }
    // Busy now: the one replaces the other.
    sw.set(fail(io::ErrorKind::ResourceBusy, "Resource busy"));
    link_problems(&t.h, "link.port_busy", |l| ids(l) == ["link.port_busy"]).await;
    // No device: every link problem clears.
    sw.set(fail(io::ErrorKind::NotFound, "no USB serial device"));
    link_problems(&t.h, "cleared", |l| l.is_empty()).await;
    t.shutdown().await;
}

#[tokio::test]
async fn an_incompatible_keyboard_until_one_links() {
    let (t, sw) = service(
        Mode::Device {
            proto: 2,
            max_frame: 4096,
        },
        |_| {},
        Extensions::default(),
    );
    let l = link_problems(&t.h, "link.incompatible", |l| {
        ids(l) == ["link.incompatible"]
    })
    .await;
    assert_eq!(l[0], example("link.incompatible", l[0].since_ms, None));

    // Older firmware.
    sw.set(Mode::Device {
        proto: 0,
        max_frame: 4096,
    });
    let l = link_problems(&t.h, "older", |l| {
        l.first().is_some_and(|p| p.title.contains("older"))
    })
    .await;
    assert_eq!(l[0].title, "The keyboard’s firmware is older than this app");
    assert_eq!(
        l[0].detail,
        format!(
            "The keyboard speaks protocol 0; this app speaks protocol {}. Install newer firmware on the keyboard.",
            m80_proto::VERSION
        )
    );
    assert_eq!(
        l[0].action, None,
        "no button until the app can update firmware"
    );

    // A frame limit under 256.
    sw.set(Mode::Device {
        proto: 1,
        max_frame: 128,
    });
    let l = link_problems(&t.h, "cannot talk", |l| {
        l.first().is_some_and(|p| p.title.contains("cannot talk"))
    })
    .await;
    assert_eq!(
        l[0].title,
        "The keyboard’s firmware cannot talk to this app"
    );
    assert!(
        l[0].detail
            .starts_with("The connection could not be set up: ")
            && l[0].detail.contains("max_frame 128")
            && l[0]
                .detail
                .ends_with(". Newer firmware on the keyboard may fix it."),
        "{}",
        l[0].detail
    );
    assert_eq!(
        l[0].action
            .as_ref()
            .map(|a| (a.target.as_str(), a.label.as_str())),
        Some(("device", "Open Device"))
    );

    // The next session is linked: cleared.
    sw.set(Mode::Sim);
    t.linked(1).await;
    link_problems(&t.h, "cleared", |l| l.is_empty()).await;
    t.shutdown().await;
}

#[tokio::test]
async fn link_problems_without_the_activity_feature() {
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["activity"]));
    let (t, sw) = service(
        fail(io::ErrorKind::ResourceBusy, "Resource busy"),
        |_| {},
        ext,
    );
    assert!(activity(&t.h).is_none());
    link_problems(&t.h, "link.port_busy", |l| ids(l) == ["link.port_busy"]).await;
    sw.set(Mode::Sim);
    t.linked(1).await;
    link_problems(&t.h, "cleared", |l| l.is_empty()).await;
    t.shutdown().await;
}
