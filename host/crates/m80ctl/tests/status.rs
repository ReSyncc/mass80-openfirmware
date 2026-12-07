//! `m80ctl status` shows what the device's INFO carries beyond the base keys: hw-align's `panel`
//! (the path `link.device.status.panel` that tools/hw/hw_firstboot.py reads), m80fw's `pogo`, and
//! keys this version does not know (passed through in `extra`, e.g. a build id and build profile a
//! newer firmware adds). The real m80ctl binary against an in-process m80d serving IPC, linked to
//! m80-sim; every location the service uses is in a temp dir.
#![cfg(unix)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use m80_ipc::local::Listener;
use m80_proto::chan::control::PanelInfo;
use m80_proto::Value;
use m80_sim::{Sim, SimConfig};
use m80d::config::Config;
use m80d::features::activity::ActivityDataDir;
use m80d::features::imaging::ImagingStoreDir;
use m80d::features::media::MediaDataDir;
use m80d::features::theme::{ThemeFeature, ThemeStoreDir};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, Service, ServiceOptions, StaticLister};
use serde_json::{json, Value as Json};
use tokio_util::sync::CancellationToken;

const M80CTL: &str = env!("CARGO_BIN_EXE_m80ctl");

fn m80ctl(socket: &Path, args: &[&str]) -> Json {
    let out = std::process::Command::new(M80CTL)
        .arg("--socket")
        .arg(socket)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[tokio::test]
async fn status_shows_panel_pogo_and_unknown_info_keys() {
    let dir = tempfile::tempdir().unwrap();
    let mut sc = SimConfig::new(dir.path().join("sd"));
    std::fs::create_dir_all(&sc.root).unwrap();
    sc.info_panel = Some(PanelInfo {
        early: Some(0xDF),
        late: None,
        seen: Some(0xDF),
        armed: true,
    });
    sc.info_pogo = Some(0xDF);
    sc.info_extra = vec![
        ("build_id".into(), Value::text("0123456789abcdef")),
        ("build".into(), Value::text("hw")),
    ];
    let sim = Sim::new(sc).unwrap();

    // every location of its own in the temp dir (never the owner's real data or config directory)
    // never the computer's real now-playing source in a test
    let mut config = Config::parse("[media]\nsource = \"none\"\n", "test").unwrap();
    config.link.keepalive_secs = 1; // INFO is the keepalive: the first one comes within a second
    config.plugins.store_dir = dir.path().join("plugins").display().to_string();
    let mut extensions = Extensions::default();
    extensions.insert(ThemeStoreDir(dir.path().join("themes")));
    extensions.insert(ImagingStoreDir(dir.path().join("wallpapers")));
    extensions.insert(ActivityDataDir(dir.path().to_path_buf()));
    extensions.insert(MediaDataDir(dir.path().join("media")));
    let socket = dir.path().join("m80d.sock");
    let service = Service::start(ServiceOptions {
        config,
        config_path: dir.path().join("config/config.toml"),
        connector: sim.connector(),
        stats: Box::new(SyntheticSource::default()),
        devices: Arc::new(StaticLister(vec![])),
        plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
        ipc_path: socket.display().to_string(),
        extensions,
    });
    let h = service.handle();
    assert!(h
        .feature::<ThemeFeature>()
        .unwrap()
        .store_dir()
        .starts_with(dir.path()));
    assert!(h.config().plugin_store().starts_with(dir.path()));
    let listener = Listener::bind(&socket.display().to_string()).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, h.clone(), stop.clone()));

    // the keepalive's INFO lands in status; wait for it, then ask m80ctl
    let mut rx = h.watch_link();
    tokio::time::timeout(
        Duration::from_secs(60),
        rx.wait_for(|s| s.linked().is_some()),
    )
    .await
    .expect("linked")
    .unwrap();
    tokio::time::timeout(Duration::from_secs(60), async {
        while h.link_status().device.and_then(|d| d.status).is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("INFO received");
    let sock = socket.clone();
    let st = tokio::task::spawn_blocking(move || m80ctl(&sock, &["--json", "status"]))
        .await
        .unwrap();
    let status = &st["link"]["device"]["status"];
    assert_eq!(
        status["panel"],
        json!({"early": 0xDF, "late": null, "seen": 0xDF, "armed": true}),
        "{st:#}"
    );
    assert_eq!(status["pogo"], json!(0xDF));
    assert_eq!(
        status["extra"],
        json!({"build_id": "0123456789abcdef", "build": "hw"})
    );
    assert_eq!(status["reset_reason"], json!("poweron"));
    // the text form names them too
    let sock = socket.clone();
    let text = tokio::task::spawn_blocking(move || {
        let out = std::process::Command::new(M80CTL)
            .arg("--socket")
            .arg(&sock)
            .arg("status")
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    })
    .await
    .unwrap();
    assert!(
        text.contains("panel early 0xdf, late -, seen 0xdf, armed"),
        "{text}"
    );
    assert!(text.contains("build_id \"0123456789abcdef\""), "{text}");

    stop.cancel();
    service.shutdown().await;
}
