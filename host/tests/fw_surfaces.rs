//! Who and what can reach a firmware update (`docs/contracts/fw-update/README.md` "Who may start an update",
//! "Seams" FU-S3): the real environment is constructed only by `m80d run` (`main.rs`) and is the only place that
//! switches the guard crate's real devices on, so no test can reach a port; plugins have no way to the `fw`
//! namespace (request R-P1); only the `fw` feature serves `fw.*`.

mod common;
mod fw_world;

use std::path::{Path, PathBuf};

use fw_world::*;

fn host() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if name == "target" || name == "node_modules" || name.starts_with('.') {
                continue;
            }
            rust_files(&p, out);
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

fn files_containing(needle: &str) -> Vec<String> {
    // the host tree, `ui/src-tauri` (the bridge) included; each file once
    let mut files = vec![];
    rust_files(&host(), &mut files);
    files.sort();
    files.dedup();
    assert!(
        files
            .iter()
            .any(|f| f.starts_with(host().join("ui/src-tauri"))),
        "the scan covers the bridge"
    );
    assert!(files.len() > 100, "the scan found the host tree");
    // code only: a comment may name the function (the bridge's packaging test says where it looks)
    let in_code = |text: &str| {
        text.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .any(|l| l.contains(needle))
    };
    files
        .into_iter()
        .filter(|f| in_code(&std::fs::read_to_string(f).unwrap_or_default()))
        .map(|f| {
            f.strip_prefix(host())
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// FU-S3: `FwEnv::real` is constructed by `main.rs` only (for `m80d run`); no test, no other code.
#[test]
fn the_real_environment_is_constructed_by_main_only() {
    let needle = concat!("FwEnv::", "real(");
    let mut found = files_containing(needle);
    found.sort();
    assert_eq!(
        found,
        ["crates/m80d/src/main.rs"],
        "constructed elsewhere: {found:?}"
    );
}

/// The guard crate's real devices are switched on only inside `FwEnv::real` (the guard's own test scans the tree
/// for the file; this one for the function).
#[test]
fn the_real_devices_are_switched_on_only_inside_fw_env_real() {
    let needle = concat!("enable_real", "_devices(");
    let env = std::fs::read_to_string(host().join("crates/m80d/src/features/fw/env.rs")).unwrap();
    let at = env.find(needle).expect("FwEnv::real switches them on");
    assert_eq!(env.matches(needle).count(), 1);
    let real = env.find("pub fn real() -> FwEnv").unwrap();
    let next = env[real + 1..]
        .find("pub fn ")
        .map(|i| i + real + 1)
        .unwrap();
    assert!(real < at && at < next, "the call is in FwEnv::real's body");
    let main = std::fs::read_to_string(host().join("crates/m80d/src/main.rs")).unwrap();
    assert!(
        !main.contains(needle),
        "main.rs calls FwEnv::real, not the switch itself"
    );
    let mut found = files_containing(needle);
    found.sort();
    assert_eq!(
        found,
        [
            "crates/m80-flash/src/lib.rs",
            "crates/m80d/src/features/fw/env.rs"
        ]
    );
}

/// R-P1: a plugin's host half runs behind `m80_plugin::PluginHost` (channel messages only): the plugin crate
/// depends on no IPC, service or flashing crate, and nothing of it or of the service's plugins feature names the
/// `fw` namespace.
#[test]
fn plugins_have_no_way_to_the_fw_namespace() {
    let cargo = std::fs::read_to_string(host().join("crates/m80-plugin/Cargo.toml")).unwrap();
    for dep in ["m80-ipc", "m80d", "m80-flash", "m80-link"] {
        assert!(!cargo.contains(dep), "m80-plugin depends on {dep}");
    }
    let mut files = vec![];
    rust_files(&host().join("crates/m80-plugin/src"), &mut files);
    rust_files(&host().join("crates/m80d/src/features/plugins"), &mut files);
    assert!(!files.is_empty());
    for f in files {
        let t = std::fs::read_to_string(&f).unwrap();
        for bad in ["\"fw.", "api::fw", "features::fw", "m80_flash", "FwFeature"] {
            assert!(!t.contains(bad), "{} names {bad}", f.display());
        }
    }
    // the trait a plugin's host half gets: lifecycle and channel messages, nothing else
    let host_rs = std::fs::read_to_string(host().join("crates/m80-plugin/src/host.rs")).unwrap();
    let tr = &host_rs[host_rs.find("pub trait PluginHost").unwrap()..];
    let tr = &tr[..tr.find("\n}\n").unwrap()];
    let mut methods: Vec<&str> = tr
        .lines()
        .filter_map(|l| l.trim().strip_prefix("fn "))
        .map(|l| l.split(['(', '<']).next().unwrap())
        .collect();
    methods.sort();
    assert_eq!(
        methods,
        ["load", "loaded", "on_message", "open_channel", "unload"]
    );
}

/// Only the `fw` feature serves `fw.*`, with exactly the six methods of ipc.md §1 and the topic `fw`.
#[tokio::test(start_paused = true)]
async fn only_the_fw_feature_serves_fw() {
    let w = World::new(Setup::default()).await;
    for f in w.t.h.features() {
        let fw: Vec<&str> = f
            .methods()
            .iter()
            .copied()
            .filter(|m| m.starts_with("fw."))
            .collect();
        if f.name() == "fw" {
            assert_eq!(
                fw,
                [
                    "fw.status",
                    "fw.check",
                    "fw.start",
                    "fw.cancel",
                    "fw.retry",
                    "fw.dismiss"
                ]
            );
            assert_eq!(f.topics(), ["fw"]);
        } else {
            assert!(fw.is_empty(), "{} serves {fw:?}", f.name());
            assert!(!f.topics().contains(&"fw"));
        }
    }
    w.shutdown().await;
}
