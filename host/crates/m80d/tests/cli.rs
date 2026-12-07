//! Tests against the real `m80d` binary: single-instance behaviour, IPC from a separate process,
//! graceful SIGTERM shutdown, `print-config`, `install --dry-run`. No device, serial port or
//! login item is touched (the endpoint is an unreachable TCP port; install is a dry run).

#[cfg(unix)]
use std::path::Path;
use std::process::Command;
#[cfg(unix)]
use std::process::{Child, Stdio};
#[cfg(unix)]
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_m80d");

#[cfg(unix)]
fn unused_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[cfg(unix)]
fn spawn(dir: &Path, port: u16) -> Child {
    // Never the computer's real now-playing or sound source in a test (`[media]`, `[sound]`).
    std::fs::write(
        dir.join("none.toml"),
        "[media]\nsource = \"none\"\n\n[sound]\nsource = \"none\"\n",
    )
    .unwrap();
    Command::new(BIN)
        .args([
            "--config",
            dir.join("none.toml").to_str().unwrap(),
            "run",
            "--endpoint",
            &format!("tcp://127.0.0.1:{port}"),
            "--socket",
            dir.join("m80d.sock").to_str().unwrap(),
            "--lock-file",
            dir.join("m80d.lock").to_str().unwrap(),
        ])
        .env("M80D_LOG", "warn")
        // Defaults that live under the home directory (plugin store) must not touch the real one.
        .env("HOME", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[cfg(unix)]
fn wait_for(cond: impl Fn() -> bool, what: &str) {
    let t = Instant::now();
    while !cond() {
        assert!(t.elapsed() < Duration::from_secs(10), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
#[test]
fn single_instance_ipc_and_graceful_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let port = unused_port();
    let mut first = spawn(dir.path(), port);
    let sock = dir.path().join("m80d.sock");
    wait_for(|| sock.exists(), "IPC socket");

    // A second instance with the same lock file refuses to start.
    let second = spawn(dir.path(), port).wait_with_output().unwrap();
    assert!(!second.status.success());
    let err = String::from_utf8_lossy(&second.stderr);
    assert!(err.contains("already running"), "{err}");
    assert!(
        err.contains(&first.id().to_string()),
        "reports the owner pid: {err}"
    );
    assert!(
        sock.exists(),
        "the second instance did not disturb the first"
    );

    // IPC from another process (this test) works; no device behind the endpoint.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let c = m80_ipc::Client::connect(sock.to_str().unwrap())
            .await
            .unwrap();
        let st = c.status().await.unwrap();
        assert_eq!(st.service.pid, first.id());
        assert_ne!(st.link.state, "linked");
        assert_eq!(st.link.endpoint, format!("tcp://127.0.0.1:{port}"));
        let e = c.time_sync().await.unwrap_err();
        assert_eq!(e.rpc_code(), Some(m80_ipc::rpc::code::NOT_LINKED));
    });

    // SIGTERM → clean exit, socket removed.
    let st = Command::new("kill")
        .args(["-TERM", &first.id().to_string()])
        .status()
        .unwrap();
    assert!(st.success());
    let t = Instant::now();
    let status = loop {
        if let Some(s) = first.try_wait().unwrap() {
            break s;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "m80d did not exit on SIGTERM"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status:?}");
    assert!(!sock.exists(), "socket cleaned up");

    // The lock is free again.
    let mut third = spawn(dir.path(), port);
    wait_for(|| sock.exists(), "IPC socket (third)");
    third.kill().unwrap();
    let _ = third.wait();
}

#[test]
fn print_config_and_bad_config() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("c.toml");
    std::fs::write(&cfg, "[link]\nendpoint = \"tcp://127.0.0.1:7880\"\n").unwrap();
    let out = Command::new(BIN)
        .args(["--config", cfg.to_str().unwrap(), "print-config"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("endpoint = \"tcp://127.0.0.1:7880\""), "{s}");
    assert!(s.contains("[stats]"), "{s}");

    std::fs::write(&cfg, "[link]\nendpont = \"typo\"\n").unwrap();
    let out = Command::new(BIN)
        .args(["--config", cfg.to_str().unwrap(), "print-config"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown field"));
}

#[cfg(target_os = "macos")]
#[test]
fn install_dry_run_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(BIN)
        .args([
            "install",
            "--dry-run",
            "--",
            "--endpoint",
            "tcp://127.0.0.1:7880",
        ])
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("Library/LaunchAgents/dev.m80.m80d.plist"), "{s}");
    assert!(s.contains("<string>--endpoint</string>"), "{s}");
    assert!(s.contains("launchctl bootstrap gui/"), "{s}");
    assert!(
        !home.path().join("Library").exists(),
        "dry run wrote nothing"
    );

    let out = Command::new(BIN)
        .args(["uninstall", "--dry-run"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("launchctl bootout gui/"));
}
