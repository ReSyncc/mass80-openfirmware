//! fw-bridge's packaging (`docs/contracts/fw-update/README.md` "Where images come from", option (a)): `scripts/bundle.mjs
//! --firmware` stages a release folder's `m80fw.bin` and `m80fw.bin.json` (or an image with its manifest beside it) and
//! merges `tauri.firmware.conf.json`, whose two resources land where the service's `FwEnv::real()` looks for the
//! bundled image. **Dry runs only**: nothing is built, staged or launched; the bad-manifest cases use temporary
//! directories.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo() -> PathBuf {
    here().join("../../..")
}

fn json_file(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn have_node() -> bool {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("SKIP: node is not installed; scripts/bundle.mjs --dry-run not run");
        return false;
    }
    true
}

/// `node scripts/bundle.mjs <args>` in `host/ui`.
fn bundle(args: &[&str]) -> Output {
    Command::new("node")
        .arg("scripts/bundle.mjs")
        .args(args)
        .current_dir(here().join(".."))
        .output()
        .unwrap()
}

fn steps(out: &Output) -> Vec<String> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.starts_with("+ "))
        .map(str::to_owned)
        .collect()
}

fn host_triple() -> String {
    let out = Command::new("rustc").arg("-vV").output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(str::to_owned))
        .unwrap()
}

/// The newest release in the firmware store (`releases/firmware/<version>/`).
fn newest_release() -> String {
    let mut versions: Vec<(Vec<u64>, String)> = std::fs::read_dir(repo().join("releases/firmware"))
        .unwrap()
        .filter_map(|e| {
            let name = e.ok()?.file_name().into_string().ok()?;
            let key = name
                .split('.')
                .map(|p| p.parse().ok())
                .collect::<Option<Vec<u64>>>()?;
            Some((key, name))
        })
        .collect();
    versions.sort();
    versions.pop().expect("a release in releases/firmware").1
}

#[test]
fn bundle_dry_run_with_firmware_stages_a_release_and_its_manifest() {
    if !have_node() {
        return;
    }
    let v = newest_release();
    let host = host_triple();
    let exe = if host.contains("windows") { ".exe" } else { "" };
    let rel = format!("../../releases/firmware/{v}");
    let want = |from: &str| -> Vec<String> {
        vec![
            "+ mkdir -p src-tauri/binaries".to_owned(),
            "+ (cd ..) cargo build --release -p m80d -p m80ctl".to_owned(),
            format!("+ copy ../target/release/m80d{exe} -> src-tauri/binaries/m80d-{host}{exe}"),
            format!("+ copy ../target/release/m80ctl{exe} -> src-tauri/binaries/m80ctl-{host}{exe}"),
            "+ mkdir -p src-tauri/firmware".to_owned(),
            format!("+ copy {from}/m80fw.bin -> src-tauri/firmware/m80fw.bin"),
            format!("+ copy {from}/m80fw.bin.json -> src-tauri/firmware/m80fw.bin.json"),
            "+ (cd .) npm run tauri -- build --config src-tauri/tauri.bundle.conf.json --config src-tauri/tauri.firmware.conf.json"
                .to_owned(),
        ]
    };
    // A release folder (it carries its manifest) ...
    let out = bundle(&["--dry-run", "--firmware", &rel]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(steps(&out), want(&rel));
    let manifest = json_file(&repo().join(format!("releases/firmware/{v}/m80fw.bin.json")));
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains(&format!(
            "bundle.mjs: firmware m80fw {v} ({}), {} bytes, sha256 {}",
            manifest["build"].as_str().unwrap(),
            manifest["size"],
            manifest["sha256"].as_str().unwrap()
        )),
        "{said}"
    );
    // ... or the image itself, with its manifest beside it.
    let out = bundle(&["--dry-run", &format!("--firmware={rel}/m80fw.bin")]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(steps(&out), want(&rel));
    // A universal macOS bundle carries it the same way.
    let out = bundle(&[
        "--dry-run",
        "--target",
        "universal-apple-darwin",
        "--firmware",
        &rel,
    ]);
    assert!(out.status.success());
    let s = steps(&out);
    assert!(s.contains(&format!(
        "+ copy {rel}/m80fw.bin -> src-tauri/firmware/m80fw.bin"
    )));
    assert!(s.last().unwrap().contains(
        "--config src-tauri/tauri.bundle.conf.json --config src-tauri/tauri.firmware.conf.json --target universal-apple-darwin"
    ));
    // Without --firmware: what it was before, and it says so.
    let out = bundle(&["--dry-run"]);
    assert!(steps(&out).iter().all(|l| !l.contains("firmware")));
    assert!(String::from_utf8_lossy(&out.stdout)
        .contains("no --firmware: this app carries no keyboard firmware"));
    // The dry runs staged nothing.
    assert!(!here().join("firmware").exists());
    assert!(!here().join("binaries").exists());
}

/// A synthetic image and its manifest (as `preflight.sh --manifest` writes one) in `dir`.
fn synthetic(dir: &Path) -> (PathBuf, Value) {
    let image = dir.join("m80fw.bin");
    let bytes: Vec<u8> = (0..4096u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&image, &bytes).unwrap();
    let digest = Command::new("shasum")
        .args(["-a", "256"])
        .arg(&image)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8(o.stdout).unwrap()[..64].to_owned())
        .unwrap_or_else(|| {
            // No shasum: node's (the script's own hash) is checked by the good case anyway.
            let o = Command::new("node")
                .args([
                    "-e",
                    "process.stdout.write(require('crypto').createHash('sha256').update(require('fs').readFileSync(process.argv[1])).digest('hex'))",
                ])
                .arg(&image)
                .output()
                .unwrap();
            String::from_utf8(o.stdout).unwrap()
        });
    let mut m = json_file(&repo().join("docs/contracts/fw-update/fixtures/manifest_030.json"));
    m["sha256"] = json!(digest);
    m["size"] = json!(bytes.len());
    (image, m)
}

#[test]
fn bundle_refuses_firmware_its_manifest_does_not_describe() {
    if !have_node() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (image, good) = synthetic(dir.path());
    let manifest = dir.path().join("m80fw.bin.json");
    let path = dir.path().to_string_lossy().into_owned();

    // No manifest beside the image.
    let out = bundle(&["--dry-run", "--firmware", &path]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no manifest beside the image"));
    assert!(steps(&out).is_empty(), "nothing runs");

    let refused = |m: &str, why: &str| {
        std::fs::write(&manifest, m).unwrap();
        let out = bundle(&["--dry-run", "--firmware", &path]);
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success(), "{why}: accepted");
        assert!(
            err.contains("bundle.mjs: --firmware:") && err.contains(why),
            "{why}: {err}"
        );
        assert!(steps(&out).is_empty(), "{why}: steps printed");
    };
    let with = |k: &str, v: Value| {
        let mut m = good.clone();
        m[k] = v;
        m.to_string()
    };
    refused("{not json", "is not JSON");
    refused("[1, 2]", "is not a JSON object");
    refused(&with("sha256", json!("00".repeat(32))), "sha256");
    refused(&with("size", json!(4095)), "size 4095");
    refused(
        &with("build", json!("1a2b3c4d5e6f7a8b-test")),
        "not an hw build",
    );
    refused(&with("project", json!("stock")), "project");
    refused(&with("v", json!(2)), "v 2");

    // The same files, agreeing: accepted.
    std::fs::write(&manifest, good.to_string()).unwrap();
    let out = bundle(&["--dry-run", "--firmware", &image.to_string_lossy()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(steps(&out).contains(&"+ mkdir -p src-tauri/firmware".to_owned()));
    assert!(!here().join("firmware").exists());
}

#[test]
fn the_firmware_lands_where_the_service_looks() {
    // The release-only firmware config: the staged files, under `firmware/` in the bundle's resources.
    let cfg = json_file(&here().join("tauri.firmware.conf.json"));
    assert_eq!(
        cfg,
        json!({
            "$schema": "https://schema.tauri.app/config/2",
            "bundle": {"resources": {
                "firmware/m80fw.bin": "firmware/m80fw.bin",
                "firmware/m80fw.bin.json": "firmware/m80fw.bin.json"
            }}
        })
    );
    // The service's side (fw-host's files): the bundled image's name, and where `FwEnv::real()` looks for it
    // (`m80d::features::fw::env::bundled_dirs`, the directories it tries from where its executable is).
    let fw = repo().join("host/crates/m80d/src/features/fw");
    let module = std::fs::read_to_string(fw.join("mod.rs")).unwrap();
    assert!(module.contains(r#"const BUNDLED_NAME: &str = "m80fw.bin";"#));
    use m80d::features::fw::env::{bundled_dirs, LINUX_APP_PRODUCT_NAME};
    // On Linux it looks under the app's product name, which must be this app's.
    let product = json_file(&here().join("tauri.conf.json"))["productName"].clone();
    assert_eq!(product, json!(LINUX_APP_PRODUCT_NAME));

    // The bundles' layouts (Tauri: sidecars beside the app's executable, except Linux's in <prefix>/bin; resources in
    // Contents/Resources on macOS, in the install directory on Windows, in <prefix>/lib/<productName> on Linux) put
    // each resource target in a directory the service tries, under that name.
    let targets: Vec<&str> = cfg["bundle"]["resources"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_str().unwrap())
        .collect();
    let app = Path::new("/Applications/MASS80 Manager.app/Contents");
    let install = Path::new("C:/Program Files/MASS80 Manager");
    let usr = Path::new("/usr");
    for (os, m80d, resources) in [
        ("macos", app.join("MacOS/m80d"), app.join("Resources")),
        ("windows", install.join("m80d.exe"), install.to_path_buf()),
        (
            "linux",
            usr.join("bin/m80d"),
            usr.join("lib").join(LINUX_APP_PRODUCT_NAME),
        ),
    ] {
        let image = resources.join(targets[0]);
        let manifest = resources.join(targets[1]);
        let bundled = image.parent().unwrap().to_path_buf();
        assert!(
            bundled_dirs(&m80d, os).contains(&bundled),
            "{os}: {bundled:?}"
        );
        assert_eq!(image.file_name().unwrap(), "m80fw.bin");
        assert_eq!(manifest, bundled.join("m80fw.bin.json"));
    }
    // The staged firmware is not committed.
    let ignore = std::fs::read_to_string(here().join(".gitignore")).unwrap();
    assert!(ignore.lines().any(|l| l.trim() == "/firmware/"));
    // The dev config names no firmware: `tauri dev` and `cargo test` need none staged.
    let dev = std::fs::read_to_string(here().join("tauri.conf.json")).unwrap();
    assert!(!dev.contains("m80fw"));
}

/// RFC 7396 JSON merge patch, as Tauri merges `--config` values into `tauri.conf.json`, in order.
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
fn the_release_config_with_firmware_is_a_valid_tauri_config() {
    let mut cfg = json_file(&here().join("tauri.conf.json"));
    let licences = cfg["bundle"]["resources"].clone();
    merge(&mut cfg, &json_file(&here().join("tauri.bundle.conf.json")));
    merge(
        &mut cfg,
        &json_file(&here().join("tauri.firmware.conf.json")),
    );
    let parsed: tauri_utils::config::Config =
        serde_json::from_value(cfg.clone()).unwrap_or_else(|e| panic!("not a Tauri config: {e}"));
    assert!(parsed.bundle.resources.is_some());
    // The licences stay, the firmware joins them, the sidecars are still named.
    let res = cfg["bundle"]["resources"].as_object().unwrap();
    for (k, v) in licences.as_object().unwrap() {
        assert_eq!(res.get(k), Some(v), "{k}");
    }
    assert_eq!(res["firmware/m80fw.bin"], "firmware/m80fw.bin");
    assert_eq!(res["firmware/m80fw.bin.json"], "firmware/m80fw.bin.json");
    assert_eq!(
        parsed.bundle.external_bin,
        Some(vec![
            "binaries/m80d".to_owned(),
            "binaries/m80ctl".to_owned()
        ])
    );
}
