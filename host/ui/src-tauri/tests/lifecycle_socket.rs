//! The Supervisor over real temporary Unix sockets (real time, shortened timings): confirmed means
//! `m80:connection` `connected: true` exactly while `running`; passthrough calls answer `service_down` in
//! `wrong_version`; two missed probes → `not_responding`; and the real m80d's `status` (an in-process
//! service against m80-sim) is confirmed. Temporary directories only.

#![cfg(unix)]

#[path = "../../../tests/common/mod.rs"]
mod common;
mod support;

use std::sync::Arc;
use std::time::Duration;

use m80_ipc::local::Listener;
use m80_ui_lib::bridge::UiError;
use m80_ui_lib::lifecycle::{LocalDialer, Platform, Timing};
use serde_json::json;
use support::*;
use tokio_util::sync::CancellationToken;

fn quick() -> Timing {
    Timing {
        first_connect: Duration::from_secs(2),
        handshake: Duration::from_secs(3),
        confirm: Duration::from_secs(10),
        probe_every: Duration::from_millis(300),
        probe_timeout: Duration::from_millis(250),
        launchd_restart_wait: Duration::from_millis(500),
        restart_delay: Duration::from_millis(100),
        diagnose_every: Duration::from_millis(500),
        reconnect_every: Duration::from_millis(200),
        wrong_version_recheck: Duration::from_millis(200),
        start_poll: Duration::from_millis(50),
        start_diagnose_every: Duration::from_millis(200),
        ..Timing::default()
    }
}

fn socket_rig(dir: &tempfile::TempDir) -> (Rig, std::path::PathBuf) {
    let sock = dir.path().join("m80d.sock");
    let r = Rig::new(RigOpts {
        socket_override: Some(sock.display().to_string()),
        timing: quick(),
        dialer: Some(Arc::new(LocalDialer)),
        ..RigOpts::new(Platform::Macos)
    });
    (r, sock)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connected_exactly_while_running() {
    let dir = tempfile::tempdir().unwrap();
    let (mut r, sock) = socket_rig(&dir);
    let server = r.world.listen_unix(&sock);
    r.world.up(ServiceSpec::own(51515));
    r.world.with(|w| {
        w.on_start = OnStart::Up {
            how: "login_item",
            after: Duration::ZERO,
            spec: ServiceSpec::own(51990),
        }
    });
    r.run();
    r.until_state("running", 10.0).await;
    assert_eq!(r.rec.connection_flags(), vec![false, true]);
    assert_eq!(
        r.bridge.rpc("power.get", None).await.unwrap(),
        json!({"method": "power.get", "params": {}})
    );
    // Two missed probes: not_responding, and the pages lose the service.
    r.world.set_answering(false);
    r.until_state("not_responding", 10.0).await;
    assert_eq!(r.rec.connection_flags(), vec![false, true, false]);
    assert!(matches!(
        r.bridge.rpc("power.get", None).await,
        Err(UiError::ServiceDown { .. })
    ));
    // It answers again.
    r.world.set_answering(true);
    r.until_state("running", 10.0).await;
    assert_eq!(r.rec.connection_flags(), vec![false, true, false, true]);
    // It crashes; launchd does not bring it back in time, the app's `m80d start` does.
    r.world.crash(11);
    r.until_state("restarting", 10.0).await;
    assert_eq!(r.bridge.connection_state()["connected"], json!(false));
    r.until_state("running", 15.0).await;
    assert_eq!(
        r.rec.connection_flags(),
        vec![false, true, false, true, false, true]
    );
    let events: Vec<&str> = r.history().iter().map(|t| t.event).collect();
    assert_eq!(
        events,
        [
            "boot",
            "connected_ok",
            "probe_missed_twice",
            "probe_ok",
            "lost_own",
            "connected_ok"
        ]
    );
    // Every state change was an `m80:service` event (or coalesced into a later one), the last `running`.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.rec.of("m80:service").last().unwrap()["state"], "running");
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_version_is_not_driven() {
    let dir = tempfile::tempdir().unwrap();
    let (mut r, sock) = socket_rig(&dir);
    let server = r.world.listen_unix(&sock);
    r.world.up(ServiceSpec::elsewhere(6100).api(2, "0.9.0"));
    r.run();
    r.until_state("wrong_version", 10.0).await;
    // It is re-checked (every 200 ms here) and never confirmed.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(r.state_name(), "wrong_version");
    for m in ["status", "power.get", "devices.list"] {
        assert!(
            matches!(
                r.bridge.rpc(m, None).await,
                Err(UiError::ServiceDown { .. })
            ),
            "{m}"
        );
    }
    assert!(matches!(
        r.bridge.status().await,
        Err(UiError::ServiceDown { .. })
    ));
    assert!(r.rec.connection_flags().iter().all(|c| !c));
    assert_eq!(
        r.sup.state().reason.unwrap().text,
        "The running service (version 0.9.0) is newer than this app works with."
    );
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_listening_at_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let (mut r, _sock) = socket_rig(&dir);
    r.world
        .with(|w| w.on_start = OnStart::Silent { how: "login_item" });
    r.run();
    r.until_state("starting", 10.0).await;
    assert!(matches!(
        r.bridge.rpc("status", None).await,
        Err(UiError::ServiceDown { .. })
    ));
    assert_eq!(r.rec.connection_flags(), vec![false]);
}

/// The real m80d (in process, against m80-sim): its `status` is confirmed; a test service reports the
/// defaults (`api_major` 1, `started_by` other, `exe` null), so it counts as started elsewhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_real_service_is_confirmed() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let dir = tempfile::tempdir().unwrap();
    let (mut r, sock) = socket_rig(&dir);
    let stop = CancellationToken::new();
    let listener = Listener::bind(&sock.display().to_string()).await.unwrap();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    r.run();
    r.until_state("running", 15.0).await;
    let s = r.sup.state();
    let svc = s.service.clone().unwrap();
    assert_eq!(svc.api_major, 1);
    assert_eq!(svc.exe, None);
    assert_eq!(serde_json::to_value(svc.started_by).unwrap(), "other");
    assert_eq!(svc.pid, std::process::id());
    assert_eq!(serde_json::to_value(s.managed).unwrap(), "elsewhere");
    // Left alone: only Open logs / Copy details.
    assert!(!s.actions.iter().any(|a| matches!(
        serde_json::to_value(a).unwrap().as_str(),
        Some("stop" | "restart")
    )));
    // The passthrough reaches the real service, and its problems are in `status`.
    let st = r.bridge.status().await.unwrap();
    assert!(st["problems"].is_array());
    assert_eq!(st["service"]["api_major"], 1);
    // The probe keeps it confirmed.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(r.state_name(), "running");
    stop.cancel();
    drop(r);
    t.shutdown().await;
}
