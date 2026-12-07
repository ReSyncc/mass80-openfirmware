//! The real `m80d run` stopped by `service.stop` during its start-up work: it ends within a bounded time with its
//! exit record written, and its shutdown does not wait for a feature's start-up processing (the imaging feature's
//! starter wallpapers, ≈0.5 s in a debug build). `m80d stop` returns once the socket is gone, which comes before
//! the shutdown; the app reads the exit record and starts the service again right then
//! (`host/ui/src-tauri/tests/lifecycle_real_m80d.rs`), so a shutdown that waits for start-up work is a stop without
//! a record and a restart that finds the lock held.
//!
//! Everything is in a temporary directory: `HOME`, `XDG_*`, `M80D_SOCKET`, `M80D_CONFIG`, `--config`, `--socket`,
//! `--lock-file`, `--log-file`; the device endpoint is an unused TCP port (no serial port is opened); a fake
//! `launchctl` is first on `PATH`.
// The file lives in the m80d package because only its integration tests get `CARGO_BIN_EXE_m80d`.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_m80d");

fn unused_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Place {
        let p = Place {
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(p.path("home")).unwrap();
        std::fs::create_dir_all(p.path("fakebin")).unwrap();
        let fake = p.path("fakebin/launchctl");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"fake launchctl: $*\" >&2\nexit 64\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            p.path("config.toml"),
            format!(
                "[link]\nendpoint = \"tcp://127.0.0.1:{}\"\n\n[stats]\ntemperatures = false\n\n[plugins]\nstore_dir = \"{}\"\n\n[media]\nsource = \"none\"\n\n[sound]\nsource = \"none\"\n",
                unused_port(),
                p.path("plugins").display()
            ),
        )
        .unwrap();
        p
    }
    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
    fn socket(&self) -> PathBuf {
        self.path("m80d.sock")
    }
    fn record(&self) -> PathBuf {
        // next to the lock file (`exit::record_path`)
        self.path("m80d.exit.json")
    }
    fn run(&self) -> Child {
        let home = self.path("home");
        Command::new(BIN)
            .arg("--config")
            .arg(self.path("config.toml"))
            .arg("run")
            .arg("--socket")
            .arg(self.socket())
            .arg("--lock-file")
            .arg(self.path("m80d.lock"))
            .arg("--log-file")
            .arg(self.path("m80d.log"))
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("XDG_RUNTIME_DIR", self.dir.path())
            .env("M80D_SOCKET", self.socket())
            .env("M80D_CONFIG", self.path("config.toml"))
            .env("M80D_LOG", "info,m80d::features::imaging::starters=debug")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("fakebin").display()),
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
}

fn wait_exit(child: &mut Child, within: Duration) -> bool {
    let until = Instant::now() + within;
    while Instant::now() < until {
        if child.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn stop(socket: &Path) {
    let mut s = UnixStream::connect(socket).unwrap();
    s.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"service.stop\"}\n")
        .unwrap();
    let mut line = String::new();
    BufReader::new(&s).read_line(&mut line).unwrap();
    assert!(line.contains("\"result\""), "{line}");
}

/// Lines of the log before the first one containing `marker` that contain `what`; None without `marker`.
fn count_before(log: &str, marker: &str, what: &str) -> Option<usize> {
    let at = log.lines().position(|l| l.contains(marker))?;
    Some(log.lines().take(at).filter(|l| l.contains(what)).count())
}

#[test]
fn service_stop_during_start_up_ends_promptly_with_the_exit_record() {
    // the stop must come while the starters are still being processed: tried again if they were all done first
    for attempt in 1..=3 {
        let p = Place::new();
        let mut child = p.run();
        let until = Instant::now() + Duration::from_secs(60);
        while !p.socket().exists() {
            assert!(Instant::now() < until, "no socket");
            if child.try_wait().unwrap().is_some() {
                panic!(
                    "m80d ended: {:?}",
                    std::fs::read_to_string(p.path("m80d.log"))
                );
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        stop(&p.socket());
        let exited = wait_exit(&mut child, Duration::from_secs(30));
        if !exited {
            let _ = child.kill();
            let _ = child.wait();
            panic!("m80d did not exit within 30 s of service.stop");
        }
        let log = std::fs::read_to_string(p.path("m80d.log")).unwrap();
        let rec: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(p.record()).expect("the exit record"))
                .unwrap();
        assert_eq!(rec["reason"], "stopped", "{rec}");
        assert_eq!(rec["code"], 0);
        let starters = "starter processed";
        let at_stop = count_before(&log, "stop requested over IPC", starters)
            .expect("the stop request is logged");
        if at_stop == 6 {
            eprintln!("attempt {attempt}: the starters were done before the stop; trying again");
            continue;
        }
        let at_stopped =
            count_before(&log, "m80d: stopped", starters).expect("`stopped` is logged");
        assert!(
            at_stopped < 6,
            "the shutdown waited for every starter wallpaper ({at_stop} done at the stop request):\n{log}"
        );
        return;
    }
    panic!("the starters were done before the stop in every attempt: the test cannot tell");
}
