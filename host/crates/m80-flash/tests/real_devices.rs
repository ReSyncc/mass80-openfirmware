//! Nothing in this crate can reach a real device by accident: the real USB world and the real connector refuse every
//! operation (nothing listed, opened or sent) until the process called `m80_flash::enable_real_devices`, and only the
//! service's `FwEnv::real` may call it — this test scans the whole host tree, so a test (or anything else) that
//! enables real devices fails the suite. No test here touches the real bus.
mod common;

use common::*;
use m80_flash::ports::{PortWorld, SystemPorts};
use m80_flash::{fake, real_devices_enabled, Connector, EspflashConnector, FlashError};
use std::path::{Path, PathBuf};

#[test]
fn without_the_switch_the_real_world_refuses_everything() {
    assert!(!real_devices_enabled());
    let e = SystemPorts.list().unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{e}");
    let entry = fake::console_entry("/dev/cu.usbmodem21401", Some("A0:B1:C2:d4:e5:f6"));
    let e = SystemPorts.open_console(&entry).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{e}");
    // a link port is refused for what it is, before the switch is even asked
    let e = SystemPorts
        .open_console(&fake::link_entry("/dev/cu.usbmodem21401"))
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
    // the real connector takes only a console SystemPorts opened
    let e = EspflashConnector.connect(Box::new(Opened)).unwrap_err();
    assert!(
        matches!(&e, FlashError::Other(m) if m.contains("not opened by SystemPorts")),
        "{e}"
    );
    assert!(!real_devices_enabled());
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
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

#[test]
fn only_the_services_real_environment_enables_real_devices() {
    let host = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let needle = concat!("enable_real", "_devices(");
    // the definition, and the two places the contract lets construct the real environment (FU-S3: FwEnv::real is
    // in env.rs, and only main.rs calls it)
    let allowed = [
        "crates/m80-flash/src/lib.rs",
        "crates/m80d/src/features/fw/env.rs",
        "crates/m80d/src/main.rs",
    ];
    let mut files = vec![];
    rust_files(&host, &mut files);
    // the tests of the UI's bridge too (host/ui/src-tauri)
    rust_files(&host.join("ui/src-tauri"), &mut files);
    assert!(
        files.len() > 50,
        "the scan found the host tree ({} files)",
        files.len()
    );
    let mut offenders = vec![];
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        if !text.contains(needle) {
            continue;
        }
        let rel = f
            .strip_prefix(&host)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        let rel = rel.trim_start_matches("./").to_string();
        if !allowed.iter().any(|a| rel.ends_with(a)) {
            offenders.push(rel);
        }
    }
    assert!(
        offenders.is_empty(),
        "enable_real_devices is called outside the service's real environment: {offenders:?}"
    );
}
