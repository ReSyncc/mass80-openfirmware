//! The Supervisor against the **real m80d** (built from this tree's `host/` workspace), end to end
//! (integration of the lifecycle lanes): start, confirmed running, Stop, Start, a crash restarted, the
//! crash loop's give-up, a bad config explained by the exit record, a service from elsewhere, a wrong API
//! major that goes away. The bridge's real `RealRunner` and `LocalDialer` drive it.
//!
//! Nothing touches the real system. The app's m80d (`$M80D_BIN`) is a wrapper script that pins every
//! place m80d resolves into a temporary directory (`HOME`, `XDG_*`, `M80D_SOCKET`, `M80D_CONFIG`, the
//! config's device endpoint an unused TCP port, so no serial port is opened) and puts a **fake
//! `launchctl`** first on `PATH` (m80d runs `launchctl` by name), then `exec`s the real binary. The fake
//! records every call and refuses `bootstrap`, so on macOS `m80d start` falls back to its detached spawn;
//! it never reaches launchd. Every m80d process these tests start is stopped at the end (only processes
//! holding this test's own lock file or started by it). Crashes are SIGKILL (a SIGSEGV would write a
//! crash report into the user's real ~/Library/Logs/DiagnosticReports).

#![cfg(unix)]

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use m80_ui_lib::bridge::Bridge;
use m80_ui_lib::lifecycle::{AppEnv, LocalDialer, Platform, RealRunner, Supervisor, Timing};
use serde_json::{json, Value};
use support::Recorder;

/// The host workspace (`host/`).
fn host_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The real m80d: `$M80_E2E_M80D`, else built once from `host/` (`cargo build -p m80d`).
fn real_m80d() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Some(p) = std::env::var_os("M80_E2E_M80D").filter(|p| !p.is_empty()) {
            return PathBuf::from(p);
        }
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let st = Command::new(cargo)
            .args(["build", "-p", "m80d", "--bin", "m80d"])
            .current_dir(host_dir())
            .env_remove("CARGO_TARGET_DIR")
            .status()
            .expect("cargo build -p m80d");
        assert!(st.success(), "building m80d failed");
        let bin = host_dir().join("target/debug/m80d");
        assert!(bin.is_file(), "{}", bin.display());
        bin.canonicalize().unwrap()
    })
}

fn unused_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn quick() -> Timing {
    Timing {
        first_connect: Duration::from_secs(2),
        handshake: Duration::from_secs(5),
        confirm: Duration::from_secs(20),
        probe_every: Duration::from_millis(500),
        probe_timeout: Duration::from_millis(2000),
        launchd_restart_wait: Duration::from_millis(400),
        restart_delay: Duration::from_millis(200),
        diagnose_every: Duration::from_millis(500),
        reconnect_every: Duration::from_millis(200),
        wrong_version_recheck: Duration::from_millis(300),
        start_poll: Duration::from_millis(50),
        start_diagnose_every: Duration::from_millis(300),
        command_timeout: Duration::from_secs(20),
        ..Timing::default()
    }
}

const FAKE_LAUNCHCTL: &str = r#"#!/bin/sh
# A fake launchctl for tests: records every call, never talks to launchd.
printf '%s\n' "$*" >> "$FAKE_LAUNCHCTL_LOG"
case "$1" in
  list) printf 'PID\tStatus\tLabel\n-\t0\tcom.apple.fake\n'; exit 0 ;;
  print-disabled) printf 'disabled services = {\n}\n\nlogin item associations = {\n}\n'; exit 0 ;;
  bootout) echo "Boot-out failed: 3: No such process" >&2; exit 3 ;;
  bootstrap) echo "Bootstrap failed: 5: Input/output error" >&2; exit 5 ;;
  *) echo "fake launchctl: unexpected: $*" >&2; exit 64 ;;
esac
"#;

/// One app with its own world in a temporary directory.
struct World {
    dir: tempfile::TempDir,
    _sockdir: tempfile::TempDir,
    sock: PathBuf,
    port: u16,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let sockdir = tempfile::tempdir().unwrap();
        let sock = sockdir.path().join("m80d.sock");
        let w = World {
            dir,
            _sockdir: sockdir,
            sock,
            port: unused_port(),
        };
        std::fs::create_dir_all(w.home()).unwrap();
        std::fs::create_dir_all(w.path("fakebin")).unwrap();
        std::fs::create_dir_all(w.path("app")).unwrap();
        std::fs::create_dir_all(w.path("empty-path")).unwrap();
        w.write_config("");
        write_exec(&w.path("fakebin/launchctl"), FAKE_LAUNCHCTL);
        let env = [
            ("HOME", w.home()),
            ("XDG_CONFIG_HOME", w.home().join(".config")),
            ("XDG_DATA_HOME", w.home().join(".local/share")),
            ("XDG_STATE_HOME", w.home().join(".local/state")),
            ("XDG_RUNTIME_DIR", w.path("run")),
            ("M80D_SOCKET", w.sock.clone()),
            ("M80D_CONFIG", w.config()),
            ("FAKE_LAUNCHCTL_LOG", w.launchctl_log()),
        ];
        let mut script = String::from(
            "#!/bin/sh\n# the app's m80d in a test: every place in the test's directory\n",
        );
        for (k, v) in env {
            script.push_str(&format!(
                "export {k}={}\n",
                sh_quote(&v.display().to_string())
            ));
        }
        script.push_str("export M80D_LOG=info\nunset M80D_BIN\n");
        script.push_str(&format!(
            "export PATH={}:/usr/bin:/bin\nexec {} \"$@\"\n",
            sh_quote(&w.path("fakebin").display().to_string()),
            sh_quote(&real_m80d().display().to_string())
        ));
        write_exec(&w.wrapper(), &script);
        w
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
    fn wrapper(&self) -> PathBuf {
        self.path("bin/m80d")
    }
    fn launchctl_log(&self) -> PathBuf {
        self.path("launchctl.log")
    }
    fn data_dir(&self) -> PathBuf {
        self.home().join("Library/Application Support/dev.m80.m80d")
    }
    fn log_file(&self) -> PathBuf {
        self.home().join("Library/Logs/m80d.log")
    }
    fn exit_record(&self) -> Value {
        let t =
            std::fs::read_to_string(self.data_dir().join("m80d.exit.json")).expect("exit record");
        serde_json::from_str(&t).unwrap()
    }

    /// The config (`extra` appended): the device endpoint is an unused TCP port.
    fn write_config(&self, extra: &str) {
        std::fs::write(
            self.config(),
            format!(
                "# lifecycle end-to-end test\n[link]\nendpoint = \"tcp://127.0.0.1:{}\"\n\n[stats]\ntemperatures = false\n\n[media]\nsource = \"none\"\n\n[sound]\nsource = \"none\"\n\n[plugins]\nstore_dir = {}\n{extra}",
                self.port,
                toml_str(&self.path("plugins").display().to_string())
            ),
        )
        .unwrap();
    }

    fn app_env(&self, platform: Platform) -> AppEnv {
        AppEnv {
            platform,
            exe_dir: self.path("app"),
            m80d_bin: Some(self.wrapper()),
            path_var: Some(self.path("empty-path").into_os_string()),
            socket_override: Some(self.sock.display().to_string()),
            state_dir: self.path("state"),
            spawn_stderr: self.log_file(),
        }
    }

    /// Every fake launchctl call; checks each is one the contract allows, with paths in the test's dir.
    fn launchctl_calls(&self) -> Vec<String> {
        let calls: Vec<String> = std::fs::read_to_string(self.launchctl_log())
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        let root = self
            .dir
            .path()
            .canonicalize()
            .unwrap()
            .display()
            .to_string();
        let root2 = self.dir.path().display().to_string();
        for c in &calls {
            let w: Vec<&str> = c.split(' ').collect();
            let ok = match w.as_slice() {
                ["list"] => true,
                ["print-disabled", d] | ["bootout", d] => d.starts_with("gui/"),
                ["bootstrap", d, rest @ ..] => {
                    let p = rest.join(" ");
                    d.starts_with("gui/")
                        && (p.starts_with(&root) || p.starts_with(&root2))
                        && p.ends_with("/dev.m80.m80d.plist")
                }
                _ => false,
            };
            assert!(ok, "a launchctl call outside the contract's list: {c:?}");
        }
        calls
    }

    /// The pid recorded in this world's lock file while some process holds it.
    fn lock_holder(&self) -> Option<u32> {
        let lock = self.data_dir().join("m80d.lock");
        let pid: u32 = std::fs::read_to_string(&lock).ok()?.trim().parse().ok()?;
        let f = std::fs::File::open(&lock).ok()?;
        match f.try_lock() {
            Ok(()) => None,
            Err(_) => Some(pid),
        }
    }
}

impl Drop for World {
    /// Stops what this world started: the holder of its own lock file (an m80d of this test).
    fn drop(&mut self) {
        for _ in 0..50 {
            let Some(pid) = self.lock_holder() else {
                return;
            };
            signal(pid, "-TERM");
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(pid) = self.lock_holder() {
            signal(pid, "-KILL");
        }
    }
}

fn write_exec(p: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn toml_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Signals `pid`, a process this test started (an m80d of its world).
fn signal(pid: u32, sig: &str) {
    assert!(pid > 1);
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

struct App {
    sup: Arc<Supervisor>,
    rec: Arc<Recorder>,
    run: tokio::task::JoinHandle<()>,
}

impl App {
    fn start(w: &World, platform: Platform) -> App {
        let rec = Arc::new(Recorder::default());
        let bridge = Arc::new(Bridge::new("unused://default".into(), rec.clone()));
        let sup = Supervisor::new(
            w.app_env(platform),
            Arc::new(RealRunner),
            Arc::new(LocalDialer),
            bridge,
            rec.clone(),
            quick(),
        );
        let s = sup.clone();
        let run = tokio::spawn(async move { s.run().await });
        App { sup, rec, run }
    }

    fn snap(&self) -> Value {
        serde_json::to_value(self.sup.state()).unwrap()
    }

    async fn until(&self, what: &str, secs: u64, pred: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            let s = self.snap();
            if pred(&s) {
                return s;
            }
            if t.elapsed() > Duration::from_secs(secs) {
                panic!(
                    "timed out waiting for {what}: {s:#}\nhistory {:#?}",
                    self.sup.history()
                );
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn until_state(&self, state: &str, secs: u64) -> Value {
        self.until(state, secs, |s| s["state"] == state).await
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.run.abort();
    }
}

fn actions(s: &Value) -> Vec<String> {
    serde_json::from_value(s["actions"].clone()).unwrap()
}

/// macOS: the first run enables Start at login through the real `m80d login-item`, the start goes
/// through `m80d start` (launchd refuses, so m80d spawns itself), the service is confirmed with the
/// contract's `status.service` members; Stop is the user's; Start again; the switch off and on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn macos_start_confirm_stop_start() {
    let w = World::new();
    let app = App::start(&w, Platform::Macos);
    let s = app.until_state("running", 60).await;
    let exe = real_m80d().display().to_string();
    assert_eq!(s["managed"], "app", "{s:#}");
    assert_eq!(s["service"]["started_by"], "app");
    assert_eq!(s["service"]["api_major"], 1);
    assert_eq!(s["service"]["exe"], json!(exe));
    assert_eq!(
        s["service"]["log_path"],
        json!(w.log_file().display().to_string())
    );
    assert_eq!(s["app"]["m80d"], json!(w.wrapper().display().to_string()));
    assert_eq!(s["app"]["m80d_version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(s["update"], false);
    assert_eq!(
        s["notice"], "login_item_enabled",
        "the first run enabled Start at login"
    );
    let state_file: Value =
        serde_json::from_str(&std::fs::read_to_string(w.path("state/lifecycle.json")).unwrap())
            .unwrap();
    assert_eq!(state_file["login_item_default"], "enabled");
    let plist = w.home().join("Library/LaunchAgents/dev.m80.m80d.plist");
    let text = std::fs::read_to_string(&plist).unwrap();
    assert!(text.contains(&format!("<string>{exe}</string>")), "{text}");
    assert!(text.contains("<string>login-item</string>"));
    assert_eq!(
        actions(&s),
        ["restart", "stop", "open_logs", "copy_details"]
    );
    // the commands m80d ran: list, the login item's bootstrap (refused), the session job's (refused)
    let calls = w.launchctl_calls();
    let boots: Vec<&String> = calls
        .iter()
        .filter(|c| c.starts_with("bootstrap"))
        .collect();
    assert_eq!(boots.len(), 2, "{calls:#?}");
    assert!(
        boots[0].ends_with("Library/LaunchAgents/dev.m80.m80d.plist"),
        "{calls:#?}"
    );
    assert!(
        boots[1].ends_with("dev.m80.m80d/launchd/dev.m80.m80d.plist"),
        "{calls:#?}"
    );
    let pid = s["service"]["pid"].as_u64().unwrap() as u32;
    assert_eq!(w.lock_holder(), Some(pid));

    // Stop: `m80d stop` → service.stop → the record says stopped, the user's reason
    let s = app.sup.stop().await;
    let s = serde_json::to_value(s).unwrap();
    assert_eq!(s["state"], "stopped", "{s:#}");
    assert_eq!(s["reason"]["kind"], "stopped_by_user");
    assert_eq!(actions(&s), ["start", "open_logs", "copy_details"]);
    let rec = w.exit_record();
    assert_eq!(
        (
            rec["reason"].clone(),
            rec["code"].clone(),
            rec["pid"].clone()
        ),
        (json!("stopped"), json!(0), json!(pid))
    );
    assert_eq!(rec["message"], "stopped on request (service.stop)");
    assert_eq!(w.lock_holder(), None);
    // it stays stopped (nothing restarts a stop the user asked for)
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(app.snap()["state"], "stopped");

    // Start again
    let s = serde_json::to_value(app.sup.start().await).unwrap();
    assert_eq!(s["state"], "running", "{s:#}");
    assert_ne!(s["service"]["pid"], json!(pid));
    assert_eq!(s["restarts"]["recent"], 0);

    // the switch, through the real m80d login-item
    let li = serde_json::to_value(app.sup.set_login_item(false).await.unwrap()).unwrap();
    assert_eq!(li["health"], "off", "{li:#}");
    assert!(!plist.exists());
    let li = serde_json::to_value(app.sup.set_login_item(true).await.unwrap()).unwrap();
    assert_eq!(li["health"], "ok", "{li:#}");
    assert_eq!(li["program"], json!(exe));
    // the log tail and the details come from the real `m80d diagnose`
    let tail = serde_json::to_value(app.sup.service_log(Some(50)).await).unwrap();
    assert_eq!(tail["path"], json!(w.log_file().display().to_string()));
    assert!(
        tail["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().contains("m80d starting")),
        "{tail:#}"
    );
    let details = app.sup.service_details().await;
    let text = details["text"].as_str().unwrap();
    assert!(text.contains("Service state: running"), "{text}");
    assert!(
        text.contains(&format!("App's m80d: {}", w.wrapper().display())),
        "{text}"
    );
    drop(app);
    let _ = w.launchctl_calls();
}

/// macOS: an unexpected end is restarted (the app runs `m80d start` after launchd's wait), counted and
/// kept as an incident; the third within a minute gives up, and the state still says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn macos_crash_restart_and_give_up() {
    let w = World::new();
    let app = App::start(&w, Platform::Macos);
    let mut s = app.until_state("running", 60).await;
    for n in 1..=3u64 {
        let pid = s["service"]["pid"].as_u64().unwrap() as u32;
        assert_eq!(w.lock_holder(), Some(pid));
        signal(pid, "-KILL");
        if n < 3 {
            s = app
                .until(&format!("running again after crash {n}"), 60, |s| {
                    s["state"] == "running" && s["service"]["pid"] != json!(pid)
                })
                .await;
            assert_eq!(s["restarts"]["recent"], json!(n), "{s:#}");
            assert_eq!(s["incident"]["recovered"], true, "{s:#}");
            assert!(s["incident"]["reason"]["kind"].is_string());
        } else {
            s = app.until_state("crashed", 60).await;
        }
    }
    assert_eq!(s["restarts"]["gave_up"], true, "{s:#}");
    assert_eq!(s["restarts"]["recent"], 3);
    assert!(
        s["reason"]["kind"].is_string(),
        "the crashed state says why: {s:#}"
    );
    assert!(s["reason"]["text"].as_str().is_some_and(|t| !t.is_empty()));
    assert_eq!(actions(&s), ["start", "open_logs", "copy_details"]);
    // it stays down; the give-up ran `m80d stop` (nothing to stop: launchd has no job)
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(app.snap()["state"], "crashed");
    assert_eq!(w.lock_holder(), None);
    // Start resets the count
    let s = serde_json::to_value(app.sup.start().await).unwrap();
    assert_eq!(s["state"], "running", "{s:#}");
    assert_eq!(
        (
            s["restarts"]["recent"].clone(),
            s["restarts"]["gave_up"].clone()
        ),
        (json!(0), json!(false))
    );
    let _ = w.launchctl_calls();
}

/// Windows / Linux rules on this Mac: the bridge spawns `m80d run --log-file default --started-by app`
/// itself and holds the child, so a crash is explained by the child's exit status (SIGKILL → killed);
/// Restart; Stop through the real `m80d stop`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spawned_child_crash_reason_restart_and_stop() {
    let w = World::new();
    let app = App::start(&w, Platform::Linux);
    let s = app.until_state("running", 60).await;
    assert_eq!(s["managed"], "app", "{s:#}");
    assert_eq!(s["service"]["started_by"], "app");
    // (the first-run step asks m80d; this macOS m80d supports a login item, a Linux one says unsupported)
    let pid = s["service"]["pid"].as_u64().unwrap() as u32;
    signal(pid, "-KILL");
    let s = app
        .until("running again", 60, |s| {
            s["state"] == "running" && s["service"]["pid"] != json!(pid)
        })
        .await;
    let inc = &s["incident"]["reason"];
    assert_eq!(inc["kind"], "killed", "{s:#}");
    assert_eq!(inc["source"], "process");
    assert_eq!(inc["exit"], json!({"signal": 9, "name": "SIGKILL"}));
    assert_eq!(s["restarts"]["recent"], 1);
    // Restart: stop, then start; the count starts again (Restart resets it as Start does)
    let pid2 = s["service"]["pid"].clone();
    let s = serde_json::to_value(app.sup.restart().await).unwrap();
    assert_eq!(s["state"], "running", "{s:#}");
    assert_ne!(s["service"]["pid"], pid2);
    assert_eq!(s["restarts"]["recent"], 0, "{s:#}");
    // Stop
    let s = serde_json::to_value(app.sup.stop().await).unwrap();
    assert_eq!(s["state"], "stopped", "{s:#}");
    assert_eq!(s["reason"]["kind"], "stopped_by_user");
    assert_eq!(w.exit_record()["reason"], "stopped");
}

/// A typo in the config: `m80d run` exits 4 and its record gives the file and the line, which the
/// app shows (`failed_to_start`, `config_invalid`, Show the configuration file).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bad_config_fails_to_start_with_its_line() {
    for platform in [Platform::Macos, Platform::Linux] {
        let w = World::new();
        std::fs::write(w.config(), "# a typo\n[log]\nlevel = \n").unwrap();
        let app = App::start(&w, platform);
        let s = app.until_state("failed_to_start", 60).await;
        let r = &s["reason"];
        assert_eq!(r["kind"], "config_invalid", "{platform:?} {s:#}");
        assert_eq!(
            r["file"],
            json!(w.config().display().to_string()),
            "{platform:?}"
        );
        assert_eq!(r["line"], 3, "{platform:?}");
        assert_eq!(r["source"], "exit_record", "{platform:?} {s:#}");
        assert!(
            r["detail"]
                .as_str()
                .unwrap()
                .contains("TOML parse error at line 3"),
            "{s:#}"
        );
        assert!(actions(&s).contains(&"show_config".to_string()), "{s:#}");
        let rec = w.exit_record();
        assert_eq!(
            (rec["code"].clone(), rec["line"].clone()),
            (json!(4), json!(3))
        );
        // fixed: Try again starts it
        w.write_config("");
        let s = serde_json::to_value(app.sup.start().await).unwrap();
        assert_eq!(s["state"], "running", "{platform:?} {s:#}");
        drop(app);
    }
}

/// A service someone started from a terminal (`m80d run`, started_by other): the app confirms it,
/// names it elsewhere and offers no Stop or Restart; it does not start its own while that one runs, and
/// does not restart it when its owner stops it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn already_running_elsewhere_is_left_alone() {
    let w = World::new();
    let mut theirs = Command::new(w.wrapper())
        .args(["run"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    while !w.sock.exists() {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "their m80d did not start"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let app = App::start(&w, Platform::Macos);
    let s = app.until_state("running", 60).await;
    assert_eq!(s["managed"], "elsewhere", "{s:#}");
    assert_eq!(s["service"]["pid"], json!(theirs.id()));
    assert_eq!(s["service"]["started_by"], "other");
    // no Stop or Restart; no Open logs either: it writes no log file (`actions.json`)
    assert_eq!(s["service"]["log_path"], Value::Null);
    assert_eq!(actions(&s), ["copy_details"], "{s:#}");
    // the real `m80d start` would say so too
    let out = Command::new(w.wrapper())
        .args(["start", "--json"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["how"], "already_running");
    assert_eq!(v["pid"], json!(theirs.id()));
    // its owner stops it: stopped (exit 0, record stopped), and the app does not start its own
    signal(theirs.id(), "-TERM");
    assert_eq!(theirs.wait().unwrap().code(), Some(0));
    let s = app.until_state("stopped", 30).await;
    assert_eq!(s["reason"]["kind"], "stopped", "{s:#}");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(app.snap()["state"], "stopped");
    assert_eq!(w.lock_holder(), None, "the app started nothing");
}

/// A service of another API major answers on the endpoint (here a stand-in: the real m80d speaks 1):
/// `wrong_version`, not driven; when it goes away the app starts its own, the real m80d.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_api_major_then_the_apps_own() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let w = World::new();
    let mut listener = m80_ipc::local::Listener::bind(&w.sock.display().to_string())
        .await
        .unwrap();
    // a pid that cannot exist (macOS pids stay below 100000), so nothing could ever signal a real one
    let server = tokio::spawn(async move {
        loop {
            let Ok(stream) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let (rd, mut wr) = tokio::io::split(stream);
                let mut lines = BufReader::new(rd).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let rsp = if req["method"] == "status" {
                        json!({"jsonrpc": "2.0", "id": req["id"], "result": {
                            "service": {"version": "9.0.0", "pid": 4_000_000u32, "uptime_ms": 5,
                                        "ipc_path": "x", "config_path": "y", "api_major": 2,
                                        "exe": "/opt/other/m80d", "started_by": "other"},
                            "problems": []}})
                    } else {
                        json!({"jsonrpc": "2.0", "id": req["id"],
                               "error": {"code": -32601, "message": "unknown method"}})
                    };
                    if wr.write_all(format!("{rsp}\n").as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    let app = App::start(&w, Platform::Macos);
    let s = app.until_state("wrong_version", 30).await;
    assert_eq!(s["reason"]["kind"], "wrong_api", "{s:#}");
    assert_eq!(s["managed"], "elsewhere");
    assert_eq!(w.lock_holder(), None, "nothing started while it answers");
    // it goes away (the listener closes and its socket file goes)
    server.abort();
    let _ = server.await;
    let _ = std::fs::remove_file(&w.sock);
    let s = app.until_state("running", 60).await;
    assert_eq!(s["service"]["api_major"], 1, "{s:#}");
    assert_eq!(s["managed"], "app");
    assert!(w.lock_holder().is_some());
    assert!(app.rec.events().iter().any(|(e, _)| e == "m80:service"));
}
