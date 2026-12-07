//! Test services never touch the owner's real files (wave-2 integration). The features resolve
//! default locations in the real configuration and data directories (`<data dir>/themes`,
//! `<data dir>/plugins`, the profile sync state next to the config file); a test service must get
//! private ones for every one of them. `tests/common` enforces it at every service start
//! (`common::service`, which checks every location the started service resolved); this file checks
//! that the guard itself works, that it knows every registered feature, and that no test starts a
//! service around it.

mod common;

use std::path::{Path, PathBuf};

use m80d::features::profile::ProfileFeature;
use m80d::features::theme::ThemeFeature;
use serde_json::json;

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// Every test file here starts its services through `common::service` (the guarded start), never
/// with `Service::start` directly; a crate's own tests (outside this harness) that start one must
/// at least move the theme store, the wallpaper store, the activity history and the plugin store out
/// of the real data directory.
#[test]
fn no_test_starts_a_service_around_the_guard() {
    let rs_files = |dir: PathBuf| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.map(|e| e.unwrap().path())
                    .filter(|p| p.extension().is_some_and(|x| x == "rs"))
                    .collect()
            })
            .unwrap_or_default()
    };
    let starts = |text: &str| text.contains(concat!("Service::", "start("));
    let mut offenders = vec![];
    for p in rs_files(tests_dir()) {
        if starts(&std::fs::read_to_string(&p).unwrap()) {
            offenders.push(p.display().to_string());
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates");
    for c in std::fs::read_dir(crates).unwrap() {
        for p in rs_files(c.unwrap().path().join("tests")) {
            let text = std::fs::read_to_string(&p).unwrap();
            if starts(&text)
                && !(text.contains("ThemeStoreDir(")
                    && text.contains("ImagingStoreDir(")
                    && text.contains("ActivityDataDir(")
                    && text.contains("plugins.store_dir"))
            {
                offenders.push(p.display().to_string());
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "start test services with common::service (isolated locations + the guard): {offenders:?}"
    );
}

/// The guard flags the real places and only those.
#[test]
fn the_guard_flags_the_real_configuration_and_data_directories_and_home() {
    let real = [
        ("theme store", m80_ipc::paths::data_dir().join("themes")),
        ("plugin store", m80_ipc::paths::data_dir().join("plugins")),
        (
            "config file",
            m80_ipc::paths::config_dir().join("config.toml"),
        ),
        ("relative config file", PathBuf::from("config.toml")),
    ];
    let mut paths: Vec<(String, PathBuf)> = real
        .iter()
        .map(|(w, p)| (w.to_string(), p.clone()))
        .collect();
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(("under home".into(), PathBuf::from(home).join("Documents/x")));
    }
    let bad = common::violations(&paths);
    assert_eq!(bad.len(), paths.len(), "{bad:#?}");
    let t = tempfile::tempdir().unwrap();
    let fine = [
        ("temp".to_string(), t.path().join("config.toml")),
        ("tmp".to_string(), std::env::temp_dir().join("m80-x")),
    ];
    assert!(common::violations(&fine).is_empty());
}

/// A service from the shared harness: every location it resolved is private to it, every
/// registered feature is classified by the guard, and what the features write lands there.
#[tokio::test]
async fn the_shared_harness_gives_every_location_to_the_test() {
    let t = common::start(|_| {}, |_| {});
    let started: Vec<&str> = t.h.features().iter().map(|f| f.name()).collect();
    assert_eq!(started, m80d::features::names(), "all registered features");
    let paths = common::service_paths(&t.h);
    for (what, p) in &paths {
        let private = p.starts_with(t.private.root()) || p.starts_with(t.store.path());
        assert!(
            private,
            "{what}: {} is not private to the test",
            p.display()
        );
    }
    assert!(common::violations(&paths).is_empty());
    let theme = t.h.feature::<ThemeFeature>().unwrap();
    assert_eq!(theme.store_dir(), t.private.data_dir().join("themes"));
    assert_eq!(t.h.config().plugin_store(), t.store.path());
    assert_eq!(
        t.h.status().service.config_path,
        t.private.config_path().display().to_string()
    );
    assert!(t
        .h
        .feature::<ProfileFeature>()
        .unwrap()
        .store_dir()
        .is_none());

    // what the features write goes there: a theme import (the store) and a theme change (config)
    let files = tempfile::tempdir().unwrap();
    let fixture: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../docs/contracts/theme/fixtures/ipc_theme_get.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut src = fixture["result"]["source"].clone();
    src["id"] = json!("isolated");
    let file = files.path().join("isolated.json");
    std::fs::write(&file, serde_json::to_vec(&src).unwrap()).unwrap();
    m80d::ipc::dispatch(
        &t.h,
        "theme.import",
        Some(json!({"path": file.display().to_string()})),
    )
    .await
    .unwrap();
    m80d::ipc::dispatch(&t.h, "theme.set", Some(json!({"id": "isolated"})))
        .await
        .unwrap();
    assert!(t.private.data_dir().join("themes/isolated.json").is_file());
    let cfg = std::fs::read_to_string(t.private.config_path()).unwrap();
    assert!(cfg.contains("isolated"), "{cfg}");
    t.shutdown().await;
}
