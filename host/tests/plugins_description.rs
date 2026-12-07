//! plugins: `PluginEntry.description` (`docs/contracts/gaps1/README.md` "Row 18") from the service's own
//! plugin store against m80-sim: the manifest's description, trimmed; cut to 1024 bytes at a character
//! boundary; null without a description and without a copy in the store (a plugin installed from another
//! computer); and the fixture's shape.

mod common;

use std::path::{Path, PathBuf};

use m80_ipc::api::PluginsList;
use serde_json::{json, Value};

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/gaps1/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// A plugin package directory with `description` in its manifest (None: no key).
fn package(dir: &Path, id: &str, description: Option<&str>) -> PathBuf {
    let root = dir.join(format!("pkg-{id}"));
    let mut m = json!({"id": id, "name": format!("Plugin {id}"), "version": "1.0.0",
                       "device_wasm": "device.wasm", "permissions": ["time"]});
    if let Some(d) = description {
        m["description"] = json!(d);
    }
    common::write_file(&root, "manifest.json", m.to_string().as_bytes());
    common::write_file(&root, "device.wasm", b"\0asm\x01\0\0\0device");
    root
}

#[tokio::test(start_paused = true)]
async fn descriptions_come_from_the_store() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let src = tempfile::tempdir().unwrap();
    let long = format!("{}é tail", "d".repeat(1023));
    for (id, d) in [
        (
            "dev.example.clock",
            Some("  A large clock with the date, for across the room.\n"),
        ),
        ("dev.example.weather", None),
        ("dev.example.blank", Some("   ")),
        ("dev.example.long", Some(long.as_str())),
        (
            "dev.example.elsewhere",
            Some("Installed from another computer."),
        ),
    ] {
        let pkg = package(src.path(), id, d);
        t.h.plugins_install(pkg.to_str().unwrap(), true)
            .await
            .unwrap();
    }
    // the store has no copy of a plugin installed from another computer
    std::fs::remove_dir_all(t.store.path().join("dev.example.elsewhere")).unwrap();

    let v = m80d::ipc::dispatch(&t.h, "plugins.list", None)
        .await
        .unwrap();
    let l: PluginsList = serde_json::from_value(v.clone()).unwrap();
    let d = |id: &str| {
        l.plugins
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("{id}"))
            .description
            .clone()
    };
    assert_eq!(
        d("dev.example.clock").as_deref(),
        Some("A large clock with the date, for across the room.")
    );
    assert_eq!(d("dev.example.weather"), None, "no description");
    assert_eq!(d("dev.example.blank"), None, "blank");
    assert_eq!(
        d("dev.example.long"),
        Some("d".repeat(1023)),
        "1024 bytes, never half a character"
    );
    assert_eq!(d("dev.example.elsewhere"), None, "no copy in the store");
    // `description` is always present (null when there is none)
    for p in v["plugins"].as_array().unwrap() {
        assert!(p.get("description").is_some(), "{p}");
    }
    // the fixture's entries have the same members
    let fx = fixture("ipc_plugins_list.json");
    let keys = |v: &Value| {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    let clock = v["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "dev.example.clock")
        .unwrap()
        .clone();
    assert_eq!(keys(&clock), keys(&fx["result"]["plugins"][0]));
    let typed: PluginsList = serde_json::from_value(fx["result"].clone()).unwrap();
    assert_eq!(
        typed.plugins[0].description.as_deref(),
        Some("A large clock with the date, for across the room.")
    );
    assert_eq!(typed.plugins[1].description, None);
    t.shutdown().await;
}
