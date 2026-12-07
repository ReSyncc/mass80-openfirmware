//! Packaging (`docs/contracts/lifecycle/README.md` "Packaging"), checked without a release build: the
//! release-only `tauri.bundle.conf.json` names both sidecars and the NSIS hook and, merged as
//! `tauri build --config` merges it, is a valid Tauri config; the dev config names none (so `tauri dev` and
//! `cargo test` need no staged binaries); `scripts/bundle.mjs --dry-run` prints the cargo and copy steps for
//! the host triple; and the bundle's layout is where the bridge looks for its m80d.

use std::path::{Path, PathBuf};
use std::process::Command;

use m80_ui_lib::lifecycle::{AppEnv, Platform};
use serde_json::Value;

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn json(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// RFC 7396 JSON merge patch, as Tauri merges `--config` files into `tauri.conf.json`.
fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                if v.is_null() {
                    b.remove(k);
                } else {
                    merge(b.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

#[test]
fn the_release_config_names_both_sidecars_and_the_nsis_hook() {
    let release = json(&here().join("tauri.bundle.conf.json"));
    assert_eq!(
        release["bundle"]["externalBin"],
        serde_json::json!(["binaries/m80d", "binaries/m80ctl"])
    );
    let hook = release["bundle"]["windows"]["nsis"]["installerHooks"]
        .as_str()
        .unwrap();
    let hook = std::fs::read_to_string(here().join(hook)).unwrap();
    assert!(hook.contains("!macro NSIS_HOOK_PREUNINSTALL"));
    assert!(hook.contains(r#""$INSTDIR\m80d.exe" stop --json"#));
    assert!(hook.contains(r#""$INSTDIR\m80d.exe" login-item off --json"#));
    // The dev config names no sidecar: Tauri's build script would demand the staged files otherwise.
    let dev = json(&here().join("tauri.conf.json"));
    assert!(dev["bundle"].get("externalBin").is_none());
    assert!(dev["bundle"]["windows"].is_null());
    // The staged sidecars are not committed.
    let ignore = std::fs::read_to_string(here().join(".gitignore")).unwrap();
    assert!(ignore.lines().any(|l| l.trim() == "/binaries/"));
}

#[test]
fn the_merged_config_is_a_valid_tauri_config() {
    let mut cfg = json(&here().join("tauri.conf.json"));
    merge(&mut cfg, &json(&here().join("tauri.bundle.conf.json")));
    let parsed: tauri_utils::config::Config =
        serde_json::from_value(cfg.clone()).unwrap_or_else(|e| panic!("not a Tauri config: {e}"));
    assert_eq!(
        parsed.bundle.external_bin,
        Some(vec![
            "binaries/m80d".to_owned(),
            "binaries/m80ctl".to_owned()
        ])
    );
    assert_eq!(
        parsed.bundle.windows.nsis.and_then(|n| n.installer_hooks),
        Some(PathBuf::from("./windows/hooks.nsh"))
    );
    // The rest of the bundle is kept (icons, licences).
    assert_eq!(parsed.identifier, "dev.m80.manager");
    assert!(cfg["bundle"]["resources"].is_object());
    assert!(cfg["bundle"]["icon"].is_array());
}

/// CI's macOS bundle (`.github/workflows/build.yml`, `docs/BUILDS.md`) adds `tauri.adhoc.conf.json` after the release
/// configs: the whole bundle signed ad hoc ("-": no identity, nothing notarised), without the hardened runtime, and
/// nothing else changed. A local `scripts/bundle.mjs` signs nothing unless it is passed.
#[test]
fn the_ci_adhoc_config_only_signs_the_macos_bundle() {
    let adhoc = json(&here().join("tauri.adhoc.conf.json"));
    assert_eq!(
        adhoc,
        serde_json::json!({
            "$schema": "https://schema.tauri.app/config/2",
            "bundle": { "macOS": { "signingIdentity": "-", "hardenedRuntime": false } }
        })
    );
    let mut cfg = json(&here().join("tauri.conf.json"));
    for f in [
        "tauri.bundle.conf.json",
        "tauri.firmware.conf.json",
        "tauri.adhoc.conf.json",
    ] {
        merge(&mut cfg, &json(&here().join(f)));
    }
    let parsed: tauri_utils::config::Config =
        serde_json::from_value(cfg).unwrap_or_else(|e| panic!("not a Tauri config: {e}"));
    assert_eq!(parsed.bundle.macos.signing_identity.as_deref(), Some("-"));
    assert!(!parsed.bundle.macos.hardened_runtime);
    assert!(parsed.bundle.external_bin.is_some());
    // The dev and release configs sign nothing.
    for f in ["tauri.conf.json", "tauri.bundle.conf.json"] {
        assert!(json(&here().join(f))["bundle"]["macOS"].is_null(), "{f}");
    }
}

fn host_triple() -> String {
    let out = Command::new("rustc").arg("-vV").output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(str::to_owned))
        .unwrap()
}

#[test]
fn bundle_script_dry_run_prints_the_steps() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("SKIP: node is not installed; scripts/bundle.mjs --dry-run not run");
        return;
    }
    let ui = here().join("..");
    let run = |args: &[&str]| {
        let out = Command::new("node")
            .arg("scripts/bundle.mjs")
            .args(args)
            .current_dir(&ui)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let host = host_triple();
    let exe = if host.contains("windows") { ".exe" } else { "" };
    let out = run(&["--dry-run"]);
    let lines: Vec<&str> = out.lines().filter(|l| l.starts_with("+ ")).collect();
    assert_eq!(
        lines,
        [
            "+ mkdir -p src-tauri/binaries".to_owned(),
            "+ (cd ..) cargo build --release -p m80d -p m80ctl".to_owned(),
            format!("+ copy ../target/release/m80d{exe} -> src-tauri/binaries/m80d-{host}{exe}"),
            format!(
                "+ copy ../target/release/m80ctl{exe} -> src-tauri/binaries/m80ctl-{host}{exe}"
            ),
            "+ (cd .) npm run tauri -- build --config src-tauri/tauri.bundle.conf.json".to_owned(),
        ]
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
    );
    // universal-apple-darwin: both architectures, joined with lipo.
    let out = run(&["--dry-run", "--target", "universal-apple-darwin"]);
    assert_eq!(out.matches("lipo -create -output").count(), 2);
    assert!(out.contains("src-tauri/binaries/m80d-universal-apple-darwin"));
    assert!(out.contains("--target universal-apple-darwin"));
    // The dry run staged nothing.
    assert!(!here().join("binaries").exists());
}

#[test]
fn the_bundle_layout_is_where_the_bridge_looks() {
    // Tauri puts `externalBin` sidecars next to the app's executable without the triple suffix:
    // MASS80 Manager.app/Contents/MacOS/{m80-ui, m80d, m80ctl}.
    let d = tempfile::tempdir().unwrap();
    let macos = d.path().join("MASS80 Manager.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    for f in ["m80-ui", "m80d", "m80ctl"] {
        std::fs::write(macos.join(f), b"").unwrap();
    }
    let env = AppEnv {
        platform: Platform::Macos,
        exe_dir: macos.clone(),
        m80d_bin: None,
        path_var: None,
        socket_override: None,
        state_dir: d.path().join("state"),
        spawn_stderr: d.path().join("m80d.log"),
    };
    assert_eq!(env.m80d(), Some(macos.join("m80d")));
}
