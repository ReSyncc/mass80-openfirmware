//! Plugin install / enable / disable / uninstall end-to-end.

mod common;

use common::*;
use m80_proto::msg::ErrorCode;
use m80d::ServiceError;

#[tokio::test(start_paused = true)]
async fn install_enable_disable_uninstall_flow() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let pkg = make_plugin(src.path(), "dev.example.clock", true);

    assert!(t.h.plugins_list().await.unwrap().plugins.is_empty());
    let r =
        t.h.plugins_install(pkg.to_str().unwrap(), true)
            .await
            .unwrap();
    assert_eq!(r.id, "dev.example.clock");
    assert_eq!(r.version, "1.2.3");
    assert_eq!(
        r.files, 3,
        "manifest, device.wasm, asset — not host.wasm or .DS_Store"
    );
    assert!(r.enabled);

    let dev = t.sim.root().join("plugins/dev.example.clock");
    assert!(dev.join("manifest.json").is_file());
    assert!(dev.join("device.wasm").is_file());
    assert_eq!(
        std::fs::read(dev.join("assets/img/icon.png")).unwrap(),
        std::fs::read(pkg.join("assets/img/icon.png")).unwrap()
    );
    assert!(
        !dev.join("host.wasm").exists(),
        "host half stays on the computer"
    );
    assert!(!dev.join(".DS_Store").exists());
    // Local store keeps the full package including the host half.
    assert!(t.store.path().join("dev.example.clock/host.wasm").is_file());

    let l = t.h.plugins_list().await.unwrap().plugins;
    assert_eq!(l.len(), 1);
    let p = &l[0];
    assert_eq!(
        (
            p.enabled,
            p.running,
            p.has_device,
            p.has_host,
            p.host_loaded
        ),
        (true, true, true, true, true)
    );
    assert_eq!(p.name, "Plugin dev.example.clock");

    t.h.plugins_disable("dev.example.clock").await.unwrap();
    let p = &t.h.plugins_list().await.unwrap().plugins[0];
    assert_eq!((p.enabled, p.running, p.host_loaded), (false, false, false));

    t.h.plugins_enable("dev.example.clock").await.unwrap();
    let p = &t.h.plugins_list().await.unwrap().plugins[0];
    assert_eq!((p.enabled, p.running, p.host_loaded), (true, true, true));

    // Enabled state survives a device restart (device NVS) and the host half is reloaded.
    t.sim.restart();
    t.linked(2).await;
    let p = &t.h.plugins_list().await.unwrap().plugins[0];
    assert!(p.enabled && p.host_loaded);

    t.h.plugins_uninstall("dev.example.clock").await.unwrap();
    assert!(t.h.plugins_list().await.unwrap().plugins.is_empty());
    assert!(!dev.exists());
    assert!(!t.store.path().join("dev.example.clock").exists());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn install_without_enable_and_reinstall_upgrades() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let pkg = make_plugin(src.path(), "p2", false);
    let r =
        t.h.plugins_install(pkg.to_str().unwrap(), false)
            .await
            .unwrap();
    assert!(!r.enabled);
    let p = &t.h.plugins_list().await.unwrap().plugins[0];
    assert!(!p.enabled && !p.has_host);

    // Re-install with a new version replaces the files.
    write_file(
        &pkg,
        "manifest.json",
        br#"{"id":"p2","name":"P2","version":"2.0.0","device_wasm":"device.wasm"}"#,
    );
    t.h.plugins_install(pkg.to_str().unwrap(), true)
        .await
        .unwrap();
    let p = &t.h.plugins_list().await.unwrap().plugins[0];
    assert_eq!((p.version.as_str(), p.enabled), ("2.0.0", true));
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn invalid_package_is_rejected_before_upload() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let pkg = src.path().join("bad");
    write_file(
        &pkg,
        "manifest.json",
        br#"{"id":"Bad Id","name":"x","version":"1.0.0"}"#,
    );
    let e =
        t.h.plugins_install(pkg.to_str().unwrap(), true)
            .await
            .unwrap_err();
    assert!(matches!(e, ServiceError::InvalidPackage(_)), "{e:?}");
    assert_eq!(e.to_rpc().code, m80_ipc::rpc::code::INVALID_PACKAGE);
    write_file(
        &pkg,
        "manifest.json",
        br#"{"id":"ok","name":"x","version":"1.0.0","device_wasm":"missing.wasm"}"#,
    );
    assert!(matches!(
        t.h.plugins_install(pkg.to_str().unwrap(), true).await,
        Err(ServiceError::InvalidPackage(_))
    ));
    assert_eq!(
        t.sim
            .with(|s| s.count(2, m80_proto::chan::files::method::WRITE_BEGIN)),
        0
    );
    assert!(!t.sim.root().join("plugins").exists());
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn unknown_plugin_and_missing_capability() {
    let t = start(|_| {}, |_| {});
    t.linked(1).await;
    match t.h.plugins_enable("ghost").await.unwrap_err() {
        ServiceError::Device { code, .. } => assert_eq!(code, ErrorCode::NotFound),
        e => panic!("{e:?}"),
    }
    t.shutdown().await;

    let t = start(|c| c.caps = vec!["stats".into(), "files".into()], |_| {});
    t.linked(1).await;
    assert!(matches!(
        t.h.plugins_list().await,
        Err(ServiceError::Unsupported(_))
    ));
    t.shutdown().await;
}
