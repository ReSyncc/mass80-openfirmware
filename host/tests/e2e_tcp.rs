//! Real TCP transport (as used with the emulator's UART bridge and the `m80-sim` binary), with the
//! service configured from a TOML file.

mod common;

use std::time::Duration;

use common::*;
use m80_link::LinkState;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use tokio::time::timeout;

async fn tcp_sim() -> (Sim, u16, tempfile::TempDir) {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let s = sim.clone();
    tokio::spawn(async move { s.serve_tcp(listener).await });
    (sim, port, sd)
}

#[tokio::test]
async fn config_file_tcp_endpoint_links_and_reconnects() {
    let (sim, port, sd) = tcp_sim().await;
    let store = tempfile::tempdir().unwrap();
    let cfg_dir = tempfile::tempdir().unwrap();
    let cfg_path = cfg_dir.path().join("config.toml");
    std::fs::write(
        &cfg_path,
        format!(
            "[link]\nendpoint = \"tcp://127.0.0.1:{port}\"\nkeepalive_secs = 5\n\n[stats]\ndefault_interval_ms = 250\n\n[plugins]\nstore_dir = {:?}\n",
            store.path().display().to_string()
        ),
    )
    .unwrap();
    let cfg = Config::load(&cfg_path).unwrap();
    assert_eq!(cfg.link.endpoint, format!("tcp://127.0.0.1:{port}"));
    let connector =
        m80_link::connector_for(&cfg.endpoint().unwrap(), &cfg.usb_filter(), cfg.link.baud)
            .unwrap();
    assert_eq!(connector.describe(), format!("tcp://127.0.0.1:{port}"));

    let t = start_with(sim.clone(), connector, cfg, sd, store);
    timeout(Duration::from_secs(10), t.linked(1)).await.unwrap();
    timeout(
        Duration::from_secs(10),
        sim.wait_until(|s| !s.time_sets.is_empty() && s.stats_total >= 2),
    )
    .await
    .expect("time sync and stats over TCP");

    // Device restart drops the TCP connection; the service reconnects (first backoff 250 ms).
    sim.restart();
    timeout(Duration::from_secs(10), t.linked(2)).await.unwrap();
    timeout(
        Duration::from_secs(10),
        sim.wait_until(|s| s.time_sets.len() >= 2),
    )
    .await
    .unwrap();
    assert_eq!(sim.with(|s| s.connections), 2);

    // Push a file over TCP.
    let src = tempfile::tempdir().unwrap();
    let data = bytes(50_000, 11);
    let f = write_file(src.path(), "f.bin", &data);
    t.h.files_push(f.to_str().unwrap(), "/f.bin").await.unwrap();
    assert_eq!(std::fs::read(sim.root().join("f.bin")).unwrap(), data);
    t.shutdown().await;
}

#[tokio::test]
async fn unreachable_endpoint_reports_waiting() {
    // Bind and drop a listener to get a port with nothing behind it.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut cfg = Config::default();
    cfg.link.endpoint = format!("tcp://127.0.0.1:{port}");
    let store = tempfile::tempdir().unwrap();
    cfg.plugins.store_dir = store.path().display().to_string();
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let connector =
        m80_link::connector_for(&cfg.endpoint().unwrap(), &cfg.usb_filter(), cfg.link.baud)
            .unwrap();
    let t = start_with(sim, connector, cfg, sd, store);
    let mut rx = t.h.watch_link();
    let st = timeout(
        Duration::from_secs(5),
        rx.wait_for(|s| matches!(s, LinkState::Waiting { .. })),
    )
    .await
    .unwrap()
    .unwrap()
    .clone();
    let LinkState::Waiting { error, attempt, .. } = st else {
        unreachable!()
    };
    assert!(attempt >= 1);
    assert!(!error.is_empty());
    let status = t.h.status();
    assert!(status.link.last_error.is_some() || status.link.state == "connecting");
    t.shutdown().await;
}
