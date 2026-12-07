//! `m80d run`'s ends and process facts, by running the built binary (`docs/contracts/lifecycle/`
//! README "Acceptance tests", lifecycle-host: the exit codes, the exit record, the log file,
//! `--started-by`, `service.stop`, SIGTERM, `service.log_file`), and the control subcommands' command
//! line where that is safe.
//!
//! Everything is in a temporary directory: `--config`, `--socket`, `--lock-file`, `--log-file`, and
//! `HOME` / `XDG_*` / `M80D_*` for every default (the theme and plugin stores, the profile state).
//! The device endpoint is an unused TCP port (no serial port is opened). The control subcommands
//! that would drive launchd (`start`, `stop`, `diagnose`) are never run here: they are tested as
//! functions with a recording runner (`host/tests/lifecycle.rs`); `login-item status` runs only
//! with an empty temporary home (no item: nothing is run).
// The file lives in the m80d package because only its integration tests get `CARGO_BIN_EXE_m80d`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use m80_ipc::api::service::{ExitReason, ExitRecord, StartedBy};
use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_m80d");

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/lifecycle/fixtures")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn unused_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// One private directory for one m80d.
struct Place {
    dir: tempfile::TempDir,
    port: u16,
}

impl Place {
    fn new() -> Place {
        let p = Place {
            dir: tempfile::tempdir().unwrap(),
            port: unused_port(),
        };
        std::fs::create_dir_all(p.home()).unwrap();
        std::fs::write(
            p.config(),
            format!(
                "# lifecycle test config\n[link]\nendpoint = \"tcp://127.0.0.1:{}\"\n\n[stats]\ntemperatures = false\n\n[plugins]\nstore_dir = \"{}\"\n\n[media]\nsource = \"none\"\n\n[sound]\nsource = \"none\"\n",
                p.port,
                p.path("plugins").display()
            ),
        )
        .unwrap();
        p
    }
    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
    fn home(&self) -> PathBuf {
        self.path("home")
    }
    fn config(&self) -> PathBuf {
        self.path("config.toml")
    }
    fn socket(&self) -> PathBuf {
        self.path("m80d.sock")
    }
    fn lock(&self) -> PathBuf {
        self.path("m80d.lock")
    }
    fn record_path(&self) -> PathBuf {
        self.path("m80d.exit.json")
    }
    fn record(&self) -> ExitRecord {
        let text = std::fs::read_to_string(self.record_path()).expect("the exit record");
        serde_json::from_str(&text).unwrap()
    }

    /// `m80d` with every default location in this place.
    fn cmd(&self) -> Command {
        let mut c = Command::new(BIN);
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().starts_with("M80D_") {
                c.env_remove(k);
            }
        }
        let home = self.home();
        c.env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("XDG_RUNTIME_DIR", self.dir.path())
            .env("M80D_SOCKET", self.socket())
            .env("M80D_CONFIG", self.config())
            .env("M80D_LOG", "info")
            .stdin(Stdio::null());
        c
    }

    /// `m80d run` with this place's config, socket and lock, plus `extra`.
    fn run(&self, extra: &[&str], stderr: Stdio) -> Child {
        self.cmd()
            .arg("--config")
            .arg(self.config())
            .arg("run")
            .arg("--endpoint")
            .arg(format!("tcp://127.0.0.1:{}", self.port))
            .arg("--socket")
            .arg(self.socket())
            .arg("--lock-file")
            .arg(self.lock())
            .args(extra)
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .unwrap()
    }
}

fn wait_exit(child: &mut Child, what: &str) -> ExitStatus {
    let t = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        if t.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            panic!("timed out: {what}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// `status` once the service answers (raw JSON).
fn status(rt: &tokio::runtime::Runtime, sock: &Path, child: &mut Child) -> Value {
    let t = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            panic!("m80d ended before answering: {s:?}");
        }
        let got = rt.block_on(async {
            let c = m80_ipc::Client::connect(sock.to_str().unwrap())
                .await
                .ok()?;
            c.call_raw("status", json!({})).await.ok()
        });
        if let Some(v) = got {
            return v;
        }
        if t.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            panic!("m80d did not answer at {}", sock.display());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The exit record has the contract's shape (every member of `exit_record_stopped.json`).
fn assert_shape(r: &ExitRecord) {
    let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(
        keys(&serde_json::to_value(r).unwrap()),
        keys(&fixture("exit_record_stopped.json"))
    );
    assert_eq!(r.v, 1);
    assert_eq!(r.version, env!("CARGO_PKG_VERSION"));
    assert!(r.started_ms > 0 && r.ended_ms >= r.started_ms);
    assert_eq!(r.code, r.reason.code());
}

#[test]
fn an_invalid_config_exits_4_with_its_line() {
    let p = Place::new();
    std::fs::write(p.config(), "# mine\n[log]\nlevel = \n").unwrap();
    let log = p.path("logs/m80d.log");
    let mut child = p.run(&["--log-file", log.to_str().unwrap()], Stdio::null());
    let st = wait_exit(&mut child, "exit on a bad config");
    assert_eq!(st.code(), Some(4));
    let r = p.record();
    assert_shape(&r);
    let fx = fixture("exit_record_config_invalid.json");
    assert_eq!(serde_json::to_value(r.reason).unwrap(), fx["reason"]);
    assert_eq!(r.code, 4);
    assert_eq!(r.pid, child.id());
    assert_eq!(r.file.as_deref(), Some(p.config().to_str().unwrap()));
    assert_eq!(r.line, Some(3));
    assert!(
        r.message.starts_with(&format!(
            "invalid config {}: TOML parse error at line 3",
            p.config().display()
        )),
        "{}",
        r.message
    );
    // the log file was opened before the config: the error is in it, as `m80d: <message>`
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.starts_with(&format!("m80d: {}", r.message)), "{text}");
}

#[test]
fn a_held_lock_exits_3_with_the_holder() {
    let p = Place::new();
    let held = m80d::instance::acquire(&p.lock()).unwrap();
    let out = p.run(&[], Stdio::piped()).wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    let r = p.record();
    assert_shape(&r);
    assert_eq!(r.reason, ExitReason::AlreadyRunning);
    assert_eq!(r.holder_pid, Some(std::process::id()));
    assert!(r.message.contains("already running"), "{}", r.message);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(&format!("m80d: {}", r.message)),
        "logged to standard error without --log-file"
    );
    drop(held);
}

#[test]
fn an_unwritable_socket_directory_exits_5() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new();
    let ro = p.path("ro");
    std::fs::create_dir(&ro).unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o500)).unwrap();
    let mut child = p
        .cmd()
        .arg("--config")
        .arg(p.config())
        .args(["run", "--endpoint", &format!("tcp://127.0.0.1:{}", p.port)])
        .arg("--socket")
        .arg(ro.join("m80d.sock"))
        .arg("--lock-file")
        .arg(p.lock())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let st = wait_exit(&mut child, "exit on the socket");
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(st.code(), Some(5));
    let r = p.record();
    assert_shape(&r);
    assert_eq!(r.reason, ExitReason::Socket);
    assert!(r.message.starts_with("cannot listen on "), "{}", r.message);
}

#[test]
fn a_command_line_it_does_not_understand_exits_2() {
    let p = Place::new();
    let out = p
        .cmd()
        .args(["run", "--no-such-option", "--lock-file"])
        .arg(p.lock())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let r = p.record();
    assert_shape(&r);
    assert_eq!(r.reason, ExitReason::Usage);
    assert!(r.message.contains("--no-such-option"), "{}", r.message);
}

/// `--log-file` writes the log there and `status.service` reports it, `--started-by app` and the
/// executable; `service.stop` answers `{}`, then the process exits 0 with the record `stopped`.
#[test]
fn log_file_started_by_and_service_stop() {
    let p = Place::new();
    let log = p.path("logs/m80d.log");
    let mut child = p.run(
        &["--log-file", log.to_str().unwrap(), "--started-by", "app"],
        Stdio::piped(),
    );
    let rt = rt();
    let st = status(&rt, &p.socket(), &mut child);
    let svc = &st["service"];
    assert_eq!(svc["api_major"], 1);
    assert_eq!(svc["started_by"], "app");
    assert_eq!(svc["log_path"], json!(log.display().to_string()));
    let exe = std::fs::canonicalize(BIN).unwrap();
    assert_eq!(svc["exe"], json!(exe.display().to_string()));
    assert_eq!(svc["pid"], child.id());
    assert!(st["problems"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["id"] != "service.log_file"));
    let decoded: m80_ipc::api::Status = serde_json::from_value(st.clone()).unwrap();
    assert_eq!(decoded.service.process.started_by, StartedBy::App);
    let r = rt.block_on(async {
        let c = m80_ipc::Client::connect(p.socket().to_str().unwrap())
            .await
            .unwrap();
        c.call_raw("service.stop", json!({})).await.unwrap()
    });
    assert_eq!(r, fixture("ipc_service_stop.json")["result"]);
    let code = wait_exit(&mut child, "exit after service.stop");
    assert_eq!(code.code(), Some(0));
    let rec = p.record();
    assert_shape(&rec);
    assert_eq!(rec.reason, ExitReason::Stopped);
    assert_eq!(rec.message, "stopped on request (service.stop)");
    assert_eq!(rec.pid, child.id());
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("m80d starting"), "{text}");
    assert!(text.contains("stopped"), "{text}");
    assert!(!text.contains('\u{1b}'), "no ANSI colours in the file");
    assert!(!p.socket().exists(), "socket cleaned up");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&log).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

/// SIGTERM: exit 0 and the record `stopped`. Without `--log-file`, with standard error going to a
/// regular file, `log_path` is that file (L3: `fcntl(F_GETPATH)` / `/proc/self/fd/2`).
#[test]
fn sigterm_stops_and_log_path_follows_standard_error() {
    let p = Place::new();
    let err_path = p.path("stderr.log");
    let err = std::fs::File::create(&err_path).unwrap();
    let mut child = p.run(&["--started-by", "login-item"], Stdio::from(err));
    let rt = rt();
    let st = status(&rt, &p.socket(), &mut child);
    assert_eq!(st["service"]["started_by"], "login_item");
    let reported = PathBuf::from(st["service"]["log_path"].as_str().expect("log_path"));
    assert_eq!(
        std::fs::canonicalize(reported).unwrap(),
        std::fs::canonicalize(&err_path).unwrap()
    );
    let ok = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(ok.success());
    let code = wait_exit(&mut child, "exit on SIGTERM");
    assert_eq!(code.code(), Some(0));
    let rec = p.record();
    assert_shape(&rec);
    assert_eq!(rec.reason, ExitReason::Stopped);
    assert_eq!(rec.message, "stopped by SIGTERM");
}

/// A log file that cannot be opened: the service runs, logs to standard error, sets
/// `service.log_file`, and `log_path` follows standard error (a pipe: null).
#[test]
fn an_unopenable_log_file_is_a_problem() {
    let p = Place::new();
    std::fs::write(p.path("plain"), "x").unwrap();
    let bad = p.path("plain/m80d.log");
    let mut child = p.run(&["--log-file", bad.to_str().unwrap()], Stdio::null());
    let rt = rt();
    let st = status(&rt, &p.socket(), &mut child);
    assert_eq!(st["service"]["log_path"], Value::Null);
    let prob = st["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "service.log_file")
        .cloned()
        .unwrap_or_else(|| panic!("service.log_file in {st:#}"));
    let example = &fixture("problems_examples.json")["service.log_file"];
    assert_eq!(prob["severity"], example["severity"]);
    assert_eq!(prob["title"], example["title"]);
    assert_eq!(prob["feature"], "service");
    assert!(
        prob["detail"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{}: ", bad.display())),
        "{prob}"
    );
    let _ = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status();
    assert_eq!(wait_exit(&mut child, "exit").code(), Some(0));
}

#[test]
fn version_and_safe_control_subcommands() {
    let p = Place::new();
    let out = p.cmd().arg("--version").output().unwrap();
    assert!(out.status.success());
    let fx = fixture("cli_version.json");
    assert_eq!(fx["argv"], json!(["--version"]));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("m80d {}\n", env!("CARGO_PKG_VERSION"))
    );
    // no item in an empty home: `status` runs nothing and prints the fixture's object
    let out = p
        .cmd()
        .args(["login-item", "status", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let got: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut want = fixture(if cfg!(target_os = "macos") {
        "cli_login_item_status_off.json"
    } else {
        "cli_login_item_status_unsupported.json"
    })["stdout_json"]
        .clone();
    if cfg!(target_os = "macos") {
        want["path"] = json!(p
            .home()
            .join("Library/LaunchAgents/dev.m80.m80d.plist")
            .display()
            .to_string());
    }
    assert_eq!(got, want);
    // `--json` errors are one JSON object, exit 1 (the control subcommands keep 0 / 1)
    let out = p
        .cmd()
        .args(["login-item", "sideways", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let got: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(got["error"]["kind"], "usage");
    assert!(got["error"]["message"]
        .as_str()
        .unwrap()
        .contains("sideways"));
    let out = p
        .cmd()
        .args(["stop", "--json", "--timeout-ms", "soon"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let got: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(got["error"]["kind"], "usage");
    assert!(
        !p.record_path().exists()
            && !p
                .home()
                .join("Library/Application Support/dev.m80.m80d/m80d.exit.json")
                .exists(),
        "the control subcommands write no exit record"
    );
}
