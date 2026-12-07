//! Problems (`docs/contracts/lifecycle/README.md` "Problems", `ipc.md` §1): the registry as a reporter
//! reaches it from its feature's `start` (through the service handle), `status.problems`, the topic
//! `problems` over the real IPC socket (on subscribe, after changes, coalesced over 100 ms) and the
//! activity entries of kind `problem`. Reporters here are test reporters in areas of their own (`probe`,
//! `other`), so the allocated ids stay their features'. The link reporter: `problems_link.rs`.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use m80_ipc::api::service::{ActionKind, Problem, ProblemAction, ProblemsNotification, Severity};
use m80_ipc::api::Status;
use m80_ipc::local::Listener;
use m80_ipc::rpc::Notification;
use m80_ipc::Client;
use m80_link::FnConnector;
use m80_sim::{Sim, SimConfig};
use m80d::features::activity::activity;
use m80d::features::lifecycle::{forward, problems, NewProblem, ProblemSink};
use m80d::{Extensions, ServiceHandle, WithoutFeatures};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/lifecycle/fixtures")
        .join(name);
    let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn np(id: &'static str, severity: Severity, title: &str, detail: &str) -> NewProblem {
    NewProblem {
        id,
        severity,
        title: title.into(),
        detail: detail.into(),
        action: None,
    }
}

/// A service whose link never comes up (no device): nothing but the test's reporters sets problems.
fn offline(extensions: Extensions) -> Harness {
    let sd = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let connector = Arc::new(FnConnector::new("fake://none", || {
        Box::pin(async {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no USB serial device",
            ))
        })
    }));
    let config = base_config(store.path());
    start_with_ext(sim, connector, config, sd, store, extensions)
}

#[tokio::test]
async fn the_registry_through_the_handle() {
    let t = offline(Extensions::default());
    let ps = problems(&t.h);
    assert!(
        Arc::ptr_eq(&ps, &problems(&t.h)),
        "one registry per service"
    );
    let probe = ps.register("probe", &["probe.one", "probe.two"]).unwrap();
    assert!(
        ps.register("probe", &["probe.one"]).is_err(),
        "a claimed id"
    );
    assert!(
        ps.register("other", &["probe.three"]).is_err(),
        "another feature's area"
    );
    assert!(ps.register("other", &["Bad.id"]).is_err(), "an invalid id");
    // The lifecycle feature's link reporter claimed its area at start.
    assert!(ps.register("other", &["link.port_busy"]).is_err());
    assert!(ps.register("other", &["link.something"]).is_err());
    assert!(
        ps.register("probe", &["probe.three"]).is_ok(),
        "its own area again"
    );

    probe.set(np("probe.one", Severity::Warning, "One", "first"));
    probe.set(np("probe.two", Severity::Error, "Two", ""));
    let st = t.h.status();
    let ids: Vec<&str> = st.problems.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["probe.two", "probe.one"], "status.problems in order");
    assert_eq!(st.problems, ps.list());
    assert!(st
        .problems
        .iter()
        .all(|p| p.feature == "probe" && p.since_ms > 0));
    probe.clear("probe.two");
    probe.clear("probe.one");
    assert!(t.h.status().problems.is_empty());
    t.shutdown().await;
}

#[test]
fn the_status_fixtures_decode() {
    let with: Status =
        serde_json::from_value(fixture("ipc_status.json")["result"].clone()).unwrap();
    let want: ProblemsNotification =
        serde_json::from_value(fixture("ipc_problems_notification.json")).unwrap();
    assert_eq!(with.problems, want.problems, "the same two problems");
    let none: Status =
        serde_json::from_value(fixture("ipc_status_no_problems.json")["result"].clone()).unwrap();
    assert!(none.problems.is_empty());
    let old: Status =
        serde_json::from_value(fixture("ipc_status_old_service.json")["result"].clone()).unwrap();
    assert!(old.problems.is_empty(), "absent = []");
    // Every example is a valid Problem that serialises back unchanged.
    let ex = fixture("problems_examples.json");
    for (id, v) in ex.as_object().unwrap() {
        let p: Problem = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(&p.id, id);
        assert_eq!(serde_json::to_value(&p).unwrap(), *v, "{id}");
    }
}

struct Ipc {
    path: String,
    _dir: tempfile::TempDir,
    stop: CancellationToken,
}

async fn serve(h: &ServiceHandle) -> Ipc {
    let dir = tempfile::tempdir().unwrap();
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-test-problems-{}", std::process::id())
    } else {
        dir.path().join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, h.clone(), stop.clone()));
    Ipc {
        path,
        _dir: dir,
        stop,
    }
}

async fn next_problems(rx: &mut mpsc::Receiver<Notification>) -> Vec<Problem> {
    loop {
        let n = timeout(Duration::from_secs(30), rx.recv())
            .await
            .expect("no problems notification")
            .expect("connection closed");
        if n.method == "problems" {
            let p: ProblemsNotification = serde_json::from_value(n.params).unwrap();
            return p.problems;
        }
    }
}

/// No `problems` notification within `d`.
async fn quiet(rx: &mut mpsc::Receiver<Notification>, d: Duration) {
    let r = timeout(d, async {
        loop {
            let n = rx.recv().await.expect("connection closed");
            if n.method == "problems" {
                return n;
            }
        }
    })
    .await;
    assert!(r.is_err(), "unexpected notification: {r:?}");
}

#[tokio::test]
async fn status_and_the_topic_over_ipc() {
    // Not linked, so no other feature reports anything: the lists are exactly the test's.
    let t = offline(Extensions::default());
    let ipc = serve(&t.h).await;
    let mut c = Client::connect(&ipc.path).await.unwrap();
    let mut notes = c.take_notifications().unwrap();

    // subscribe as the fixture; the current list (empty) comes at once.
    let sub = fixture("ipc_subscribe_problems.json");
    let r = c
        .call_raw("subscribe", sub["params"].clone())
        .await
        .unwrap();
    assert_eq!(r, sub["result"]);
    let first = next_problems(&mut notes).await;
    assert_eq!(
        serde_json::to_value(ProblemsNotification { problems: first }).unwrap(),
        fixture("ipc_problems_notification_empty.json")
    );
    assert_eq!(c.status().await.unwrap().problems, vec![]);

    // Three changes at once: one notification, the sorted list, as status has it.
    let probe = problems(&t.h)
        .register("probe", &["probe.info", "probe.err", "probe.gone"])
        .unwrap();
    probe.set(np("probe.info", Severity::Info, "Info", "an info"));
    probe.set(np("probe.gone", Severity::Warning, "Gone", ""));
    probe.set(NewProblem {
        id: "probe.err",
        severity: Severity::Error,
        title: "Err".into(),
        detail: "an error".into(),
        action: Some(ProblemAction {
            kind: ActionKind::Call,
            target: "probe.retry".into(),
            params: Some(json!({})),
            label: "Try again".into(),
        }),
    });
    probe.clear("probe.gone");
    let got = next_problems(&mut notes).await;
    assert_eq!(
        got.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["probe.err", "probe.info"]
    );
    assert_eq!(got, c.status().await.unwrap().problems);
    assert_eq!(got, problems(&t.h).list());
    let json_err = serde_json::to_value(&got[0]).unwrap();
    assert_eq!(
        json_err["action"],
        json!({"kind": "call", "target": "probe.retry", "params": {}, "label": "Try again"})
    );
    assert!(
        serde_json::to_value(&got[1])
            .unwrap()
            .get("action")
            .is_none(),
        "omitted when none"
    );
    quiet(&mut notes, Duration::from_millis(400)).await;

    // An identical set sends nothing; set and cleared again within the window: nothing either.
    probe.set(np("probe.info", Severity::Info, "Info", "an info"));
    probe.set(np("probe.gone", Severity::Warning, "Gone", ""));
    probe.clear("probe.gone");
    quiet(&mut notes, Duration::from_millis(400)).await;

    // An update is sent, with since_ms kept; a clear is sent.
    probe.set(np("probe.info", Severity::Info, "Info", "changed"));
    let upd = next_problems(&mut notes).await;
    assert_eq!(upd[1].detail, "changed");
    assert_eq!(upd[1].since_ms, got[1].since_ms);
    probe.clear("probe.err");
    let cleared = next_problems(&mut notes).await;
    assert_eq!(
        cleared.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["probe.info"]
    );

    // A second subscriber gets the current list at once.
    let mut c2 = Client::connect(&ipc.path).await.unwrap();
    let mut notes2 = c2.take_notifications().unwrap();
    c2.call_raw("subscribe", json!({"topics": ["problems"]}))
        .await
        .unwrap();
    assert_eq!(next_problems(&mut notes2).await, cleared);

    // unsubscribe: no more notifications.
    c.call_raw("unsubscribe", json!({"topics": ["problems"]}))
        .await
        .unwrap();
    probe.clear("probe.info");
    assert!(next_problems(&mut notes2).await.is_empty());
    quiet(&mut notes, Duration::from_millis(400)).await;
    ipc.stop.cancel();
    t.shutdown().await;
}

/// The 100 ms window on the paused clock: changes within it are one notification, later ones another.
#[tokio::test(start_paused = true)]
async fn changes_within_100_ms_are_one_notification() {
    let t = offline(Extensions::default());
    let probe = problems(&t.h)
        .register("probe", &["probe.a", "probe.b", "probe.c"])
        .unwrap();
    let (tx, mut rx) = mpsc::channel::<String>(16);
    let task = forward(&t.h, tx);
    let next = |rx: &mut mpsc::Receiver<String>| {
        let line = rx.try_recv().ok()?;
        let n: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(n["method"], "problems");
        let p: ProblemsNotification = serde_json::from_value(n["params"].clone()).unwrap();
        Some(p.problems.into_iter().map(|p| p.id).collect::<Vec<_>>())
    };
    let settle = || tokio::time::sleep(Duration::from_millis(1));
    settle().await;
    assert_eq!(next(&mut rx), Some(vec![]), "the current list on subscribe");

    probe.set(np("probe.a", Severity::Warning, "A", ""));
    settle().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(next(&mut rx), None, "not yet: within the window");
    probe.set(np("probe.b", Severity::Info, "B", ""));
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(
        next(&mut rx),
        Some(vec!["probe.a".into(), "probe.b".into()])
    );
    assert_eq!(next(&mut rx), None, "one notification for both");

    tokio::time::sleep(Duration::from_millis(200)).await;
    probe.set(np("probe.c", Severity::Error, "C", ""));
    tokio::time::sleep(Duration::from_millis(101)).await;
    assert_eq!(
        next(&mut rx),
        Some(vec!["probe.c".into(), "probe.a".into(), "probe.b".into()])
    );
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(next(&mut rx), None);
    task.abort();
    t.shutdown().await;
}

fn problem_entries(h: &ServiceHandle) -> Vec<(String, String, Value)> {
    let mut v = activity(h).unwrap().recent(100);
    v.reverse();
    v.into_iter()
        .filter(|e| e.kind == "problem")
        .map(|e| (e.title, e.detail, e.data.unwrap_or(Value::Null)))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn activity_entries_of_kind_problem() {
    let t = offline(Extensions::default());
    let log = activity(&t.h).unwrap();
    assert!(
        log.register("other", &["problem"]).is_err(),
        "the lifecycle feature claimed the kind at start"
    );
    let probe = problems(&t.h)
        .register("probe", &["probe.err", "probe.info"])
        .unwrap();
    probe.set(np("probe.info", Severity::Info, "Info", ""));
    probe.clear("probe.info");
    probe.set(np(
        "probe.err",
        Severity::Error,
        "The probe failed",
        &"d".repeat(200),
    ));
    probe.set(np(
        "probe.err",
        Severity::Error,
        "The probe failed",
        "updated",
    ));
    probe.clear("probe.err");
    let data = |event: &str| json!({"event": event, "id": "probe.err", "severity": "error", "feature": "probe"});
    assert_eq!(
        problem_entries(&t.h),
        [
            ("The probe failed".to_string(), "d".repeat(128), data("set")),
            (
                "The probe failed".to_string(),
                "Resolved".to_string(),
                data("cleared")
            ),
        ],
        "an error set (detail cut to 128) and cleared; info and the update not recorded"
    );
    // Within 10 minutes: no second "set" (and so no "cleared"); after them, again.
    tokio::time::sleep(Duration::from_secs(5 * 60)).await;
    probe.set(np("probe.err", Severity::Error, "The probe failed", ""));
    probe.clear("probe.err");
    assert_eq!(problem_entries(&t.h).len(), 2);
    tokio::time::sleep(Duration::from_secs(5 * 60)).await;
    probe.set(np("probe.err", Severity::Error, "The probe failed", ""));
    assert_eq!(problem_entries(&t.h).len(), 3);
    t.shutdown().await;
}

#[tokio::test]
async fn without_the_activity_feature_problems_still_work() {
    let mut ext = Extensions::default();
    ext.insert(WithoutFeatures(vec!["activity"]));
    let t = offline(ext);
    assert!(activity(&t.h).is_none());
    let probe = problems(&t.h).register("probe", &["probe.err"]).unwrap();
    probe.set(np("probe.err", Severity::Error, "Err", ""));
    assert_eq!(t.h.status().problems.len(), 1);
    probe.clear("probe.err");
    assert!(t.h.status().problems.is_empty());
    t.shutdown().await;
}

/// A sink is callable from any task, also outside the runtime's tasks (a plain thread).
#[tokio::test]
async fn sinks_work_from_any_thread() {
    let t = offline(Extensions::default());
    let probe: Arc<dyn ProblemSink> = problems(&t.h).register("probe", &["probe.a"]).unwrap();
    let s = probe.clone();
    std::thread::spawn(move || s.set(np("probe.a", Severity::Warning, "From a thread", "")))
        .join()
        .unwrap();
    assert_eq!(problems(&t.h).list()[0].title, "From a thread");
    probe.clear("probe.a");
    t.shutdown().await;
}
