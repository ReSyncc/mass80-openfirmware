//! status: the page the keyboard shows (`docs/contracts/gaps1/README.md` "Row 3", service side) against
//! m80-sim: GET `ui.page` after the handshake, PAGE_SHOWN, `status.link.device.page` omitted while unknown,
//! one `link.state` notification per change over the real IPC socket, a GET answer older than a PAGE_SHOWN
//! not winning, a firmware without the key, and the page gone with the session. Also the fixtures'
//! `status` shapes with the two new members (`page`, `last_time_sync_ms`).

mod common;

use std::path::Path;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::{LinkStatus, Status, Topic};
use m80_ipc::local::Listener;
use m80_ipc::rpc::Notification;
use m80_ipc::Client;
use m80_proto::chan::control::method as cm;
use m80_sim::chan::control;
use m80_sim::Faults;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

const S: fn(u64) -> Duration = Duration::from_secs;

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/gaps1/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

fn page(t: &Harness) -> Option<String> {
    t.h.link_status().device.and_then(|d| d.page)
}

/// Waits (bounded) until the page is `want`.
async fn until_page(t: &Harness, want: Option<&str>) {
    timeout(S(60), async {
        while page(t).as_deref() != want {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("page stayed {:?}, wanted {want:?}", page(t)));
}

async fn ipc(t: &Harness, dir: &Path) -> (Client, CancellationToken) {
    let path = if cfg!(windows) {
        format!(r"\\.\pipe\m80d-status-page-test-{}", std::process::id())
    } else {
        dir.join("m80d.sock").display().to_string()
    };
    let listener = Listener::bind(&path).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    (Client::connect(&path).await.unwrap(), stop)
}

async fn next_link(rx: &mut mpsc::Receiver<Notification>) -> LinkStatus {
    loop {
        let n = timeout(S(30), rx.recv())
            .await
            .expect("a link.state notification")
            .expect("open");
        if n.method == "link.state" {
            return serde_json::from_value(n.params).unwrap();
        }
    }
}

/// The handshake's GET gives the page; each PAGE_SHOWN is one `link.state` notification carrying it.
#[tokio::test]
async fn the_page_after_the_handshake_and_on_every_change() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    until_page(&t, Some("home")).await;
    assert!(t.sim.with(|s| s.count(0, cm::GET)) >= 1, "GET ui.page sent");

    let dir = tempfile::tempdir().unwrap();
    let (mut c, stop) = ipc(&t, dir.path()).await;
    let mut notes = c.take_notifications().unwrap();
    c.subscribe(&[Topic::named("link").unwrap()]).await.unwrap();
    let first = next_link(&mut notes).await;
    assert_eq!(
        first.device.unwrap().page.as_deref(),
        Some("home"),
        "the current status on subscribe"
    );

    control::show_page(&t.sim, "stats").await;
    let n = next_link(&mut notes).await;
    assert_eq!(n.state, "linked");
    assert_eq!(n.device.as_ref().unwrap().page.as_deref(), Some("stats"));
    assert_eq!(page(&t).as_deref(), Some("stats"));
    let st = c.status().await.unwrap();
    assert_eq!(st.link.device.unwrap().page.as_deref(), Some("stats"));
    assert!(
        timeout(Duration::from_millis(300), notes.recv())
            .await
            .is_err(),
        "one notification per change"
    );

    // the fixture's notification: the keyboard moved to Settings
    let fx = fixture("ipc_link_state_page.json");
    control::show_page(&t.sim, fx["device"]["page"].as_str().unwrap()).await;
    let n = next_link(&mut notes).await;
    let v = serde_json::to_value(&n).unwrap();
    assert_eq!(v["device"]["page"], fx["device"]["page"]);
    let keys = |v: &Value| {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    assert_eq!(
        keys(&v["device"]),
        keys(&fx["device"]),
        "the fixture's DeviceInfo members"
    );

    // the same page again is no change
    control::show_page(&t.sim, "settings").await;
    assert!(timeout(Duration::from_millis(300), notes.recv())
        .await
        .is_err());
    stop.cancel();
    t.shutdown().await;
}

/// A PAGE_SHOWN that arrives after the GET was sent wins over the GET's (older) answer.
#[tokio::test]
async fn a_get_answer_older_than_a_page_shown_does_not_win() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    // the device works on GET for 1.5 s before it answers (its answer is the page at the request)
    t.sim.set_faults(Faults {
        slow_requests: vec![(0, cm::GET, Duration::from_millis(1500))],
        ..Faults::default()
    });
    t.sim.restart();
    let info = t.linked(2).await;
    t.sim_until("GET ui.page received", |s| s.count(0, cm::GET) >= 1)
        .await;
    assert_eq!(page(&t), None, "no answer yet");
    control::show_page(&t.sim, "settings").await;
    until_page(&t, Some("settings")).await;
    // the GET's answer ("home", the page when it was asked) arrives meanwhile and is ignored
    tokio::time::sleep(S(3)).await;
    assert_eq!(
        t.h.link().state().linked().unwrap().generation,
        info.generation
    );
    assert_eq!(page(&t).as_deref(), Some("settings"));
    t.sim.set_faults(Faults::default());
    t.shutdown().await;
}

/// A firmware without `ui.page` (GET → ERR 4): `page` is omitted, from the typed status and the JSON.
#[tokio::test]
async fn a_firmware_without_the_key_leaves_the_page_omitted() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    until_page(&t, Some("home")).await;
    control::set_ui_page_supported(&t.sim, false);
    let gets = t.sim.with(|s| s.count(0, cm::GET));
    t.sim.restart();
    t.linked(2).await;
    t.sim_until("GET ui.page asked again", |s| s.count(0, cm::GET) > gets)
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(page(&t), None);
    let v = serde_json::to_value(t.h.status()).unwrap();
    assert!(v["link"]["device"].is_object());
    assert!(
        v["link"]["device"].get("page").is_none(),
        "omitted while unknown: {v}"
    );
    // and no PAGE_SHOWN from it either
    control::show_page(&t.sim, "stats").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(page(&t), None);
    t.shutdown().await;
}

/// The page goes with the session, and the next session reads it again.
#[tokio::test]
async fn the_page_is_forgotten_when_the_session_ends() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    until_page(&t, Some("home")).await;
    control::show_page(&t.sim, "stats").await;
    until_page(&t, Some("stats")).await;
    t.sim.set_online(false);
    let mut rx = t.h.watch_link();
    timeout(S(60), rx.wait_for(|s| s.linked().is_none()))
        .await
        .unwrap()
        .unwrap();
    assert!(t.h.link_status().device.is_none());
    assert_eq!(
        t.h.feature_ref::<m80d::features::devices::DevicesFeature>()
            .page(1),
        None
    );
    let gets = t.sim.with(|s| s.count(0, cm::GET));
    t.sim.set_online(true);
    t.linked(2).await;
    until_page(&t, Some("stats")).await;
    assert!(
        t.sim.with(|s| s.count(0, cm::GET)) > gets,
        "read again after the new handshake"
    );
    t.shutdown().await;
}

/// `status` decodes the contract's fixtures with the new members, and an older service's `status`
/// (without them) decodes with them absent.
#[test]
fn status_fixtures_decode_with_the_new_members() {
    let linked: Status =
        serde_json::from_value(fixture("ipc_status.json")["result"].clone()).unwrap();
    assert_eq!(linked.service.last_time_sync_ms, Some(1_794_528_614_612));
    assert_eq!(
        linked.link.device.as_ref().unwrap().page.as_deref(),
        Some("stats")
    );
    let v = serde_json::to_value(&linked).unwrap();
    assert_eq!(v["link"]["device"]["page"], json!("stats"));
    assert_eq!(
        v["service"]["last_time_sync_ms"],
        json!(1_794_528_614_612u64)
    );

    let not_linked: Status =
        serde_json::from_value(fixture("ipc_status_not_linked.json")["result"].clone()).unwrap();
    assert_eq!(not_linked.service.last_time_sync_ms, None);
    let v = serde_json::to_value(&not_linked).unwrap();
    assert_eq!(
        v["service"]["last_time_sync_ms"],
        Value::Null,
        "always present, null before the first"
    );

    let mut old = fixture("ipc_status.json")["result"].clone();
    old["service"]
        .as_object_mut()
        .unwrap()
        .remove("last_time_sync_ms");
    old["link"]["device"]
        .as_object_mut()
        .unwrap()
        .remove("page");
    let old: Status = serde_json::from_value(old).unwrap();
    assert_eq!(old.service.last_time_sync_ms, None);
    assert_eq!(old.link.device.unwrap().page, None);
}
