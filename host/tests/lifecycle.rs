//! lifecycle-host acceptance tests (`docs/contracts/lifecycle/` README "Acceptance tests",
//! lifecycle-host): the login item, `m80d start`, `stop` and `diagnose` as functions of
//! `LifecycleEnv`, against the contract's fixtures; the `status` members; `service.stop`;
//! `service.log_file`.
//!
//! Nothing here installs or removes a real login item, runs `launchctl` or `reg`, or touches the
//! owner's configuration, data, log or sockets: every `LifecycleEnv` has a temporary home and data
//! directory, a recording `CommandRunner` answering with `fixtures/launchctl_cases.json` outputs,
//! and a fake `Spawner`; services are in-process test services (`common`) or fake JSON-RPC servers
//! on temporary sockets. The fixtures' macOS paths (a user `me`, the app in `/Applications`) are
//! moved into the temporary root ([`Sandbox::sub`]).

mod common;

/// `serde_json::to_value(..).unwrap()` (this package does not name serde).
macro_rules! to_value {
    ($v:expr) => {
        serde_json::to_value($v).unwrap()
    };
}

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ipc::api::service::{ExitReason, ExitRecord, Severity, StartedBy};
use m80_ipc::api::Status;
use m80_ipc::local::Listener;
use m80_ipc::Client;
use m80d::features::lifecycle::control::{self, Diagnosis};
use m80d::features::lifecycle::login_item::{LaunchAgent, RunKey, Unsupported};
use m80d::features::lifecycle::{
    diagnose, login_item_cmd, problems, start, stop, stop_requested, CommandOutput, CommandRunner,
    LifecycleEnv, LogFileError, LoginItem, LoginOp, Platform, Spawner,
};
use m80d::install::{launchd, windows as runkey, with_program, LOGIN_ARGS};
use m80d::{instance, Extensions};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio_util::sync::CancellationToken;

// ---- fixtures and the sandbox ------------------------------------------------------------------

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/contracts/lifecycle/fixtures")
}

fn fixture(name: &str) -> Value {
    let p = fixtures_dir().join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The fixtures' paths.
const APP_M80D: &str = "/Applications/MASS80 Manager.app/Contents/MacOS/m80d";
const MOVED_M80D: &str = "/Users/me/Apps/MASS80 Manager.app/Contents/MacOS/m80d";
const SOCKET: &str = "/Users/me/Library/Application Support/dev.m80.m80d/m80d.sock";
const WIN_EXE: &str = r"C:\Users\me\AppData\Local\MASS80 Manager\m80d.exe";
const LABEL_LINE_HEAD: &str = "PID\tStatus\tLabel\n";

/// A temporary root standing in for `/` of the fixtures.
struct Sandbox {
    root: tempfile::TempDir,
    /// What the fixtures' socket path becomes (a short path: `sun_path` is 104 bytes).
    endpoint: String,
    _sockdir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Sandbox {
        let root = tempfile::tempdir().unwrap();
        let rs = root.path().display().to_string();
        assert!(
            !rs.contains("/Users/me") && !rs.contains("/Applications/"),
            "{rs}"
        );
        let sockdir = tempfile::tempdir().unwrap();
        let endpoint = sockdir.path().join("s.sock").display().to_string();
        let sb = Sandbox {
            root,
            endpoint,
            _sockdir: sockdir,
        };
        std::fs::create_dir_all(sb.home()).unwrap();
        sb
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.path().join(rel.trim_start_matches('/'))
    }

    fn home(&self) -> PathBuf {
        self.path("/Users/me")
    }

    /// A fixture text with its paths moved into the sandbox.
    fn sub(&self, s: &str) -> String {
        let root = self.root.path().display().to_string();
        s.replace(SOCKET, &self.endpoint)
            .replace(
                WIN_EXE,
                &self
                    .path("/win/MASS80 Manager/m80d.exe")
                    .display()
                    .to_string(),
            )
            .replace("/Applications/", &format!("{root}/Applications/"))
            .replace("/Users/me", &format!("{root}/Users/me"))
    }

    fn sub_json(&self, v: &Value) -> Value {
        match v {
            Value::String(s) => Value::String(self.sub(s)),
            Value::Array(a) => Value::Array(a.iter().map(|x| self.sub_json(x)).collect()),
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, x)| (k.clone(), self.sub_json(x)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    /// Removes the file at the fixture path `p` (a program that must not exist).
    fn remove(&self, p: &str) {
        let _ = std::fs::remove_file(self.sub(p));
    }

    /// Creates the (empty) file at the fixture path `p`; returns its sandbox path.
    fn touch(&self, p: &str) -> PathBuf {
        let p = PathBuf::from(self.sub(p));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"#!/bin/sh\n").unwrap();
        p
    }
}

/// Replaces every number `from` in `v` by `to` (a fixture's pid by the test service's).
fn renumber(v: &Value, from: u64, to: u64) -> Value {
    match v {
        Value::Number(n) if n.as_u64() == Some(from) => json!(to),
        Value::Array(a) => Value::Array(a.iter().map(|x| renumber(x, from, to)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), renumber(x, from, to)))
                .collect(),
        ),
        other => other.clone(),
    }
}

// ---- the fakes ---------------------------------------------------------------------------------

type Answer = Box<dyn Fn(&[String]) -> CommandOutput + Send + Sync>;

/// A `CommandRunner` that records every argv and answers from a closure.
struct Recorder {
    calls: Mutex<Vec<Vec<String>>>,
    answer: Answer,
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recorder")
            .field("calls", &self.calls())
            .finish()
    }
}

impl Recorder {
    fn new(answer: impl Fn(&[String]) -> CommandOutput + Send + Sync + 'static) -> Arc<Recorder> {
        Arc::new(Recorder {
            calls: Mutex::new(vec![]),
            answer: Box::new(answer),
        })
    }

    fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for Recorder {
    fn run(&self, argv: &[String]) -> std::io::Result<CommandOutput> {
        self.calls.lock().unwrap().push(argv.to_vec());
        Ok((self.answer)(argv))
    }
}

/// Every command a lifecycle function may run: the `launchctl` forms of
/// `fixtures/launchd_commands.json` (for uid 501) and `reg` on the two keys.
fn assert_allowed(calls: &[Vec<String>]) {
    for c in calls {
        let s: Vec<&str> = c.iter().map(String::as_str).collect();
        let ok = match s.as_slice() {
            ["launchctl", "list"] => true,
            ["launchctl", "bootout", "gui/501/dev.m80.m80d"] => true,
            ["launchctl", "bootstrap", "gui/501", plist] => plist.ends_with("/dev.m80.m80d.plist"),
            ["launchctl", "print-disabled", "gui/501"] => true,
            ["reg", "query", key, "/v", "m80d"] => {
                *key == runkey::RUN_KEY || *key == runkey::APPROVED_KEY
            }
            ["reg", "add", key, "/v", "m80d", "/t", "REG_SZ", "/d", _, "/f"] => {
                *key == runkey::RUN_KEY
            }
            ["reg", "delete", key, "/v", "m80d", "/f"] => *key == runkey::RUN_KEY,
            _ => false,
        };
        assert!(ok, "a command outside the contract's list: {c:?}");
    }
}

/// A `Spawner` that starts nothing.
#[derive(Debug, Default)]
struct FakeSpawner {
    spawned: Mutex<Vec<(Vec<String>, PathBuf)>>,
    signals: Mutex<Vec<(u32, bool)>>,
    alive: Mutex<BTreeSet<u32>>,
    /// The process ignores SIGTERM (needs SIGKILL).
    stubborn: AtomicBool,
}

impl FakeSpawner {
    fn with_alive(pids: &[u32]) -> Arc<FakeSpawner> {
        let s = FakeSpawner::default();
        s.alive.lock().unwrap().extend(pids);
        Arc::new(s)
    }
}

impl Spawner for FakeSpawner {
    fn spawn_detached(&self, argv: &[String], stderr_to: &Path) -> std::io::Result<u32> {
        self.spawned
            .lock()
            .unwrap()
            .push((argv.to_vec(), stderr_to.to_path_buf()));
        Ok(7000)
    }

    fn signal(&self, pid: u32, kill: bool) -> std::io::Result<()> {
        self.signals.lock().unwrap().push((pid, kill));
        if kill || !self.stubborn.load(Ordering::SeqCst) {
            self.alive.lock().unwrap().remove(&pid);
        }
        Ok(())
    }

    fn alive(&self, pid: u32) -> bool {
        self.alive.lock().unwrap().contains(&pid)
    }
}

/// `launchctl list` output with the label at `pid` (None: not loaded).
fn list_stdout(pid: Option<u64>) -> String {
    match pid {
        Some(p) => format!(
            "{LABEL_LINE_HEAD}-\t0\tcom.apple.SafariHistoryServiceAgent\n{p}\t0\tdev.m80.m80d\n"
        ),
        None => format!("{LABEL_LINE_HEAD}-\t0\tcom.apple.SafariHistoryServiceAgent\n"),
    }
}

fn print_disabled_stdout(name: &str) -> String {
    let cases = fixture("launchctl_cases.json");
    cases["print_disabled"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap()["stdout"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A temporary `LifecycleEnv` for `platform`: home `<root>/Users/me`, the fixtures' data dir, log and
/// config under it, this m80d at the fixtures' app path (created).
fn env_for(
    sb: &Sandbox,
    platform: Platform,
    runner: Arc<Recorder>,
    spawner: Arc<FakeSpawner>,
) -> LifecycleEnv {
    let home = sb.home();
    let exe = if platform == Platform::Windows {
        sb.touch(WIN_EXE)
    } else {
        sb.touch(APP_M80D)
    };
    let login_item: Arc<dyn LoginItem> = match platform {
        Platform::Macos => Arc::new(LaunchAgent {
            home: home.clone(),
            uid: 501,
            runner: runner.clone(),
        }),
        Platform::Windows => Arc::new(RunKey {
            runner: runner.clone(),
        }),
        Platform::Linux => Arc::new(Unsupported),
    };
    let data_dir = home.join("Library/Application Support/dev.m80.m80d");
    LifecycleEnv {
        platform,
        uid: (platform == Platform::Macos).then_some(501),
        log_file: home.join("Library/Logs/m80d.log"),
        config_path: data_dir.join("config.toml"),
        data_dir,
        home,
        endpoint: sb.endpoint.clone(),
        exe,
        runner,
        spawner,
        login_item,
    }
}

fn write_plist(sb: &Sandbox, args: &[String]) {
    let p = launchd::plist_path(&sb.home());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, launchd::plist(args, &launchd::log_path(&sb.home()))).unwrap();
}

fn login_args(program: &str) -> Vec<String> {
    with_program(program, &LOGIN_ARGS)
}

// ---- in-process services -----------------------------------------------------------------------

/// A test service (the guarded harness) serving IPC at `endpoint`; the token stops the server.
async fn serve_service(endpoint: &str) -> (common::Harness, CancellationToken) {
    let t = common::start(|_| {}, |_| {});
    let listener = Listener::bind(endpoint).await.unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(m80d::ipc::serve(listener, t.h.clone(), stop.clone()));
    (t, stop)
}

/// A fake JSON-RPC server at `endpoint`: answers `status` with `service.pid` = `pid` and never
/// answers `service.stop` (it records the methods it was asked).
async fn hung_on_stop(endpoint: &str, pid: u64) -> (Arc<Mutex<Vec<String>>>, CancellationToken) {
    let mut listener = Listener::bind(endpoint).await.unwrap();
    let asked = Arc::new(Mutex::new(vec![]));
    let stop = CancellationToken::new();
    let (a, s) = (asked.clone(), stop.clone());
    tokio::spawn(async move {
        loop {
            let stream = tokio::select! {
                _ = s.cancelled() => break,
                r = listener.accept() => r.unwrap(),
            };
            let a = a.clone();
            tokio::spawn(async move {
                let (rd, mut wr) = tokio::io::split(stream);
                let mut lines = BufReader::new(rd).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let m = req["method"].as_str().unwrap().to_owned();
                    a.lock().unwrap().push(m.clone());
                    if m == "status" {
                        let rsp = json!({"jsonrpc": "2.0", "id": req["id"],
                                         "result": {"service": {"pid": pid}}});
                        wr.write_all(format!("{rsp}\n").as_bytes()).await.unwrap();
                    }
                }
            });
        }
    });
    (asked, stop)
}

// ---- the login item ----------------------------------------------------------------------------

/// `on` writes `plist_login_item` byte for byte; `status` reads it (`print-disabled` asked, its
/// errors ignored); `off` removes it, and removing a missing one is fine.
#[test]
fn login_item_on_off_with_the_launch_agent() {
    let sb = Sandbox::new();
    let files = fixture("login_item_files.json");
    let r = Recorder::new(|argv| match argv[1].as_str() {
        "print-disabled" => CommandOutput::new(1, ""), // an error: ignored
        _ => panic!("unexpected {argv:?}"),
    });
    let env = env_for(&sb, Platform::Macos, r.clone(), Arc::default());
    let on = login_item_cmd(&env, LoginOp::On).unwrap();
    assert_eq!(
        to_value!(&on),
        sb.sub_json(&fixture("cli_login_item_on.json")["stdout_json"])
    );
    let plist = PathBuf::from(sb.sub(files["plist_login_item"]["path"].as_str().unwrap()));
    assert_eq!(
        std::fs::read_to_string(&plist).unwrap(),
        sb.sub(files["plist_login_item"]["text"].as_str().unwrap()),
        "the plist, byte for byte"
    );
    assert_eq!(
        to_value!(&login_item_cmd(&env, LoginOp::Status).unwrap()),
        sb.sub_json(&fixture("cli_login_item_status_ok.json")["stdout_json"])
    );
    let off = login_item_cmd(&env, LoginOp::Off).unwrap();
    assert_eq!(
        to_value!(&off),
        sb.sub_json(&fixture("cli_login_item_off.json")["stdout_json"])
    );
    assert!(!plist.exists());
    assert_eq!(
        to_value!(&login_item_cmd(&env, LoginOp::Off).unwrap()),
        sb.sub_json(&fixture("cli_login_item_status_off.json")["stdout_json"]),
        "removing a missing item is not an error"
    );
    // never loaded, started or stopped: only print-disabled was asked
    let calls = r.calls();
    assert!(calls.iter().all(|c| c[1] == "print-disabled"), "{calls:?}");
    assert_allowed(&calls);
}

/// `repair` keeps every argument of `plist_install_extra_args` and replaces the program.
#[test]
fn login_item_repair_keeps_the_arguments() {
    let sb = Sandbox::new();
    let files = fixture("login_item_files.json");
    let extra = &files["plist_install_extra_args"];
    let path = PathBuf::from(sb.sub(extra["path"].as_str().unwrap()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, sb.sub(extra["text"].as_str().unwrap())).unwrap();
    let r = Recorder::new(|_| CommandOutput::new(0, &print_disabled_stdout("enabled_word")));
    let mut env = env_for(&sb, Platform::Macos, r.clone(), Arc::default());
    env.exe = sb.touch(MOVED_M80D);
    sb.remove(APP_M80D);
    let before = login_item_cmd(&env, LoginOp::Status).unwrap();
    assert_eq!(
        to_value!(&before),
        sb.sub_json(&fixture("cli_login_item_status_missing_program.json")["stdout_json"]),
        "the app moved: its old path does not exist"
    );
    let after = login_item_cmd(&env, LoginOp::Repair).unwrap();
    assert_eq!(
        to_value!(&after),
        sb.sub_json(&fixture("cli_login_item_repair.json")["stdout_json"])
    );
    let expected = sb
        .sub(extra["text"].as_str().unwrap())
        .replace(&sb.sub(APP_M80D), &sb.sub(MOVED_M80D));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    assert!(
        expected.contains("<string>--endpoint</string>\n\t\t<string>tcp://127.0.0.1:7880</string>")
    );
    // without an item: no_item
    std::fs::remove_file(&path).unwrap();
    let e = login_item_cmd(&env, LoginOp::Repair).unwrap_err();
    assert_eq!(to_value!(&e.kind), json!("no_item"));
    assert_allowed(&r.calls());
}

/// A plist that cannot be written: error kind `io` with the file's path (`cli_login_item_error.json`).
#[cfg(unix)]
#[test]
fn login_item_on_reports_an_unwritable_place() {
    use std::os::unix::fs::PermissionsExt;
    let sb = Sandbox::new();
    let agents = sb.home().join("Library/LaunchAgents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::set_permissions(&agents, std::fs::Permissions::from_mode(0o500)).unwrap();
    let env = env_for(
        &sb,
        Platform::Macos,
        Recorder::new(|_| CommandOutput::new(1, "")),
        Arc::default(),
    );
    let e = login_item_cmd(&env, LoginOp::On).unwrap_err();
    std::fs::set_permissions(&agents, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        e.to_json(),
        sb.sub_json(&fixture("cli_login_item_error.json")["stdout_json"])
    );
}

/// Every case of `login_item_health.json` (macOS with `print-disabled` outputs of
/// `launchctl_cases.json`, Windows with `reg` outputs, Linux), and `cli_login_item_status_*.json`.
#[test]
fn login_item_health_cases() {
    let cases = fixture("login_item_health.json");
    for case in cases["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let input = &case["input"];
        let sb = Sandbox::new();
        let platform = match input["platform"].as_str().unwrap() {
            "macos" => Platform::Macos,
            "windows" => Platform::Windows,
            _ => Platform::Linux,
        };
        let item = input["item"].as_bool().unwrap();
        let program = input["program"].as_str().map(|p| sb.sub(p));
        let disabled = input["disabled"].as_bool().unwrap_or(false);
        let approved = input["startup_approved_hex"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        let reg_program = program.clone();
        let r = Recorder::new(move |argv| {
            match (argv[0].as_str(), argv[1].as_str()) {
            ("launchctl", "print-disabled") => CommandOutput::new(
                0,
                &print_disabled_stdout(if disabled { "disabled_word" } else { "enabled_word" }),
            ),
            ("reg", "query") if argv[2] == runkey::RUN_KEY => match (&reg_program, item) {
                (Some(p), true) => CommandOutput::new(
                    0,
                    &format!(
                        "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\r\n    m80d    REG_SZ    {}\r\n\r\n",
                        runkey::command_line(&login_args(p))
                    ),
                ),
                _ => CommandOutput::new(1, ""),
            },
            ("reg", "query") => CommandOutput::new(0, &format!("\r\n    m80d    REG_BINARY    {approved}\r\n")),
            _ => panic!("unexpected {argv:?}"),
        }
        });
        let mut env = env_for(&sb, platform, r.clone(), Arc::default());
        if let Some(exe) = input["exe"].as_str() {
            env.exe = sb.touch(exe);
        }
        if let (Some(p), true) = (input["program"].as_str(), item) {
            if input["program_exists"].as_bool().unwrap() {
                sb.touch(p);
            } else {
                sb.remove(p);
            }
            if platform == Platform::Macos {
                write_plist(&sb, &login_args(&sb.sub(p)));
            }
        }
        let st = login_item_cmd(&env, LoginOp::Status).unwrap();
        assert_eq!(to_value!(&st.health), case["health"], "{name}");
        assert_eq!(to_value!(&st), sb.sub_json(&case["login_item"]), "{name}");
        assert_allowed(&r.calls());
        if platform == Platform::Linux {
            assert!(r.calls().is_empty());
            assert_eq!(
                to_value!(&st),
                fixture("cli_login_item_status_unsupported.json")["stdout_json"]
            );
            let e = login_item_cmd(&env, LoginOp::On).unwrap_err();
            assert_eq!(to_value!(&e.kind), json!("unsupported"));
            assert_eq!(
                login_item_cmd(&env, LoginOp::Off).unwrap(),
                st,
                "nothing to remove"
            );
        }
    }
    // the status fixtures are the health cases' objects
    let by_name = |n: &str| -> Value {
        cases["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()["login_item"]
            .clone()
    };
    for (file, case) in [
        ("off", "off"),
        ("ok", "ok"),
        ("missing_program", "missing_program"),
        ("blocked", "blocked"),
        ("windows", "windows_ok"),
    ] {
        assert_eq!(
            fixture(&format!("cli_login_item_status_{file}.json"))["stdout_json"],
            by_name(case),
            "{file}"
        );
    }
}

/// Windows: the exact `reg` argv and the command line of `run_value`; on, status, off.
#[test]
fn run_key_writes_the_run_value() {
    let sb = Sandbox::new();
    let files = fixture("login_item_files.json");
    let rv = &files["run_value"];
    let args: Vec<String> = serde_json::from_value(rv["args"].clone()).unwrap();
    assert_eq!(
        runkey::command_line(&args),
        rv["command_line"].as_str().unwrap()
    );
    assert_eq!(
        runkey::split_command_line(rv["command_line"].as_str().unwrap()),
        args
    );
    assert_eq!(rv["key"].as_str().unwrap(), runkey::RUN_KEY);
    // a registry of one value
    let value: Arc<Mutex<Option<String>>> = Arc::default();
    let v = value.clone();
    let r = Recorder::new(move |argv| match argv[1].as_str() {
        "add" => {
            *v.lock().unwrap() = Some(argv[8].clone());
            CommandOutput::new(0, "The operation completed successfully.\r\n")
        }
        "delete" => match v.lock().unwrap().take() {
            Some(_) => CommandOutput::new(0, ""),
            None => CommandOutput::new(1, ""),
        },
        "query" if argv[2] == runkey::RUN_KEY => match &*v.lock().unwrap() {
            Some(d) => CommandOutput::new(0, &format!("\r\n    m80d    REG_SZ    {d}\r\n")),
            None => CommandOutput::new(1, ""),
        },
        "query" => CommandOutput::new(1, ""),
        _ => panic!("unexpected {argv:?}"),
    });
    let env = env_for(&sb, Platform::Windows, r.clone(), Arc::default());
    let on = login_item_cmd(&env, LoginOp::On).unwrap();
    let expected_line = sb.sub(rv["command_line"].as_str().unwrap());
    assert_eq!(
        r.calls()[0],
        runkey::reg_add_argv(
            &sb.sub_json(&rv["args"])
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(r.calls()[0][8], expected_line);
    assert_eq!(
        to_value!(&on),
        sb.sub_json(&fixture("cli_login_item_status_windows.json")["stdout_json"])
    );
    let off = login_item_cmd(&env, LoginOp::Off).unwrap();
    assert_eq!(to_value!(&off.health), json!("off"));
    assert_eq!(
        off.path.as_deref(),
        Some(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\m80d")
    );
    assert!(value.lock().unwrap().is_none());
    login_item_cmd(&env, LoginOp::Off).unwrap();
    assert_allowed(&r.calls());
}

// ---- launchctl ---------------------------------------------------------------------------------

/// Every `launchctl list` and `print-disabled` case of `launchctl_cases.json`.
#[test]
fn launchctl_outputs_parse() {
    use m80d::features::lifecycle::launchctl::{parse_list, parse_print_disabled};
    let cases = fixture("launchctl_cases.json");
    assert_eq!(cases["label"], launchd::LABEL);
    for c in cases["list"].as_array().unwrap() {
        let got = parse_list(c["stdout"].as_str().unwrap());
        assert_eq!(to_value!(&got), c["parsed"], "{}", c["name"]);
    }
    for c in cases["print_disabled"].as_array().unwrap() {
        assert_eq!(
            json!(parse_print_disabled(c["stdout"].as_str().unwrap())),
            c["disabled"],
            "{}",
            c["name"]
        );
    }
}

// ---- start -------------------------------------------------------------------------------------

/// Every `start_*` case of `launchd_commands.json`: the argv in order (the ignored `bootout` fails,
/// to show it is ignored), the files written, the spawn, the result.
#[tokio::test]
async fn start_cases_of_launchd_commands() {
    let all = fixture("launchd_commands.json");
    let files = fixture("login_item_files.json");
    for (name, case) in all.as_object().unwrap() {
        if !name.starts_with("start_") {
            continue;
        }
        let sb = Sandbox::new();
        let given = case["given"].clone();
        let pid = given["launchd_pid"].as_u64();
        let bootstrap_exit = given["bootstrap_exit"].as_i64().unwrap_or(0) as i32;
        let bootstrap_err = given["bootstrap_stderr"].as_str().unwrap_or("").to_owned();
        let r = Recorder::new(move |argv| match argv[1].as_str() {
            "list" => CommandOutput::new(0, &list_stdout(pid)),
            "bootout" => CommandOutput {
                code: Some(3),
                stdout: String::new(),
                stderr: "Boot-out failed: 3: No such process\n".into(),
            },
            "bootstrap" => CommandOutput {
                code: Some(bootstrap_exit),
                stdout: String::new(),
                stderr: bootstrap_err.clone(),
            },
            _ => panic!("unexpected {argv:?}"),
        });
        let spawner = Arc::new(FakeSpawner::default());
        let mut env = env_for(&sb, Platform::Macos, r.clone(), spawner.clone());
        let login_plist = launchd::plist_path(&sb.home());
        match given["health"].as_str().unwrap() {
            "ok" | "blocked" => write_plist(&sb, &login_args(&env.exe_text())),
            "missing_program" => {
                // the item points at the old place; this m80d was moved
                env.exe = sb.touch(MOVED_M80D);
                sb.remove(APP_M80D);
                write_plist(&sb, &login_args(&sb.sub(APP_M80D)));
            }
            "off" => {}
            other => panic!("{other}"),
        }
        let before = std::fs::read_to_string(&login_plist).ok();
        let got = match start(&env).await {
            Ok(v) => to_value!(&v),
            Err(e) => e.to_json(),
        };
        assert_eq!(got, sb.sub_json(&case["result"]), "{name}: result");
        let argv: Vec<Vec<String>> = serde_json::from_value(sb.sub_json(&case["argv"])).unwrap();
        assert_eq!(r.calls(), argv, "{name}: argv");
        assert_eq!(
            case["ignore_errors"].as_array().unwrap().len(),
            argv.len(),
            "{name}"
        );
        assert_allowed(&r.calls());
        let writes: Vec<String> =
            serde_json::from_value(sb.sub_json(&case["writes"])).unwrap_or_default();
        let session = env.session_plist_path();
        if writes.contains(&session.display().to_string()) {
            assert_eq!(
                std::fs::read_to_string(&session).unwrap(),
                sb.sub(files["plist_session"]["text"].as_str().unwrap()),
                "{name}: the session plist, byte for byte"
            );
        } else {
            assert!(!session.exists(), "{name}: no session plist");
        }
        let after = std::fs::read_to_string(&login_plist).ok();
        if writes.contains(&login_plist.display().to_string()) {
            assert_eq!(
                after.unwrap(),
                launchd::plist(&login_args(&env.exe_text()), &launchd::log_path(&sb.home())),
                "{name}: repaired to this m80d"
            );
        } else {
            assert_eq!(after, before, "{name}: the login item is not changed");
        }
        let spawned = spawner.spawned.lock().unwrap().clone();
        match case.get("spawn") {
            Some(s) => {
                let argv: Vec<String> = serde_json::from_value(sb.sub_json(s)).unwrap();
                let argv: Vec<String> = argv
                    .into_iter()
                    .enumerate()
                    .map(|(i, a)| if i == 0 { env.exe_text() } else { a })
                    .collect();
                assert_eq!(spawned, [(argv, env.log_file.clone())], "{name}: spawn");
            }
            None => assert!(spawned.is_empty(), "{name}: nothing spawned"),
        }
    }
}

/// `start` with the endpoint answering: `already_running` with its pid, nothing run.
#[tokio::test]
async fn start_when_already_running() {
    let sb = Sandbox::new();
    let (t, ipc) = serve_service(&sb.endpoint).await;
    let r = Recorder::new(|argv| panic!("nothing is run: {argv:?}"));
    let env = env_for(&sb, Platform::Macos, r.clone(), Arc::default());
    let got = start(&env).await.unwrap();
    assert_eq!(
        to_value!(&got),
        renumber(
            &fixture("cli_start_already_running.json")["stdout_json"],
            51515,
            u64::from(std::process::id())
        )
    );
    assert!(r.calls().is_empty());
    ipc.cancel();
    t.shutdown().await;
}

/// Windows and Linux: `start` spawns (the only way), with the exact arguments.
#[tokio::test]
async fn start_spawns_on_windows_and_linux() {
    for platform in [Platform::Windows, Platform::Linux] {
        let sb = Sandbox::new();
        let r = Recorder::new(|argv| panic!("nothing is run: {argv:?}"));
        let spawner = Arc::new(FakeSpawner::default());
        let env = env_for(&sb, platform, r.clone(), spawner.clone());
        let got = start(&env).await.unwrap();
        assert_eq!(
            to_value!(&got),
            fixture("cli_start_spawned.json")["stdout_json"]
        );
        assert_eq!(
            spawner.spawned.lock().unwrap().clone(),
            [(
                with_program(
                    &env.exe_text(),
                    &["run", "--log-file", "default", "--started-by", "app"]
                ),
                env.log_file.clone()
            )]
        );
        assert!(r.calls().is_empty(), "{platform:?}");
    }
    // the start fixtures are the commands fixture's results
    let all = fixture("launchd_commands.json");
    for (file, case) in [
        ("login_item", "start_with_login_item"),
        ("repaired", "start_repairs_missing_program"),
        ("session", "start_without_login_item"),
        ("spawned", "start_bootstrap_refused_falls_back_to_spawn"),
        ("not_answering_error", "start_while_hung"),
    ] {
        assert_eq!(
            fixture(&format!("cli_start_{file}.json"))["stdout_json"],
            all[case]["result"],
            "{file}"
        );
    }
    assert_eq!(
        fixture("cli_start_not_answering_error.json")["exit_code"],
        1
    );
}

// ---- stop --------------------------------------------------------------------------------------

/// `stop_by_ipc`: `service.stop` answered, the endpoint closes within 400 ms, launchd shows no pid.
#[tokio::test]
async fn stop_by_ipc() {
    let case = &fixture("launchd_commands.json")["stop_by_ipc"];
    let sb = Sandbox::new();
    let (t, ipc) = serve_service(&sb.endpoint).await;
    let requested = stop_requested(&t.h);
    let gone_ms = case["given"]["gone_within_ms"].as_u64().unwrap();
    // what main.rs does on `service.stop`: the IPC server closes
    tokio::spawn({
        let (requested, ipc) = (requested.clone(), ipc.clone());
        async move {
            requested.cancelled().await;
            tokio::time::sleep(Duration::from_millis(gone_ms)).await;
            ipc.cancel();
        }
    });
    let r = Recorder::new(|argv| match argv[1].as_str() {
        "list" => CommandOutput::new(0, &list_stdout(None)),
        _ => panic!("unexpected {argv:?}"),
    });
    let env = env_for(&sb, Platform::Macos, r.clone(), Arc::default());
    let got = stop(
        &env,
        Duration::from_millis(control::STOP_TIMEOUT_DEFAULT_MS),
    )
    .await
    .unwrap();
    assert!(requested.is_cancelled(), "service.stop was sent");
    let me = u64::from(std::process::id());
    assert_eq!(to_value!(&got), renumber(&case["result"], 51515, me));
    assert_eq!(
        to_value!(&got),
        renumber(&fixture("cli_stop_ipc.json")["stdout_json"], 51515, me)
    );
    let argv: Vec<Vec<String>> = serde_json::from_value(case["argv"].clone()).unwrap();
    assert_eq!(r.calls(), argv);
    assert_eq!(case["ipc"], json!(["service.stop"]));
    t.shutdown().await;
}

/// `stop_falls_back_to_bootout`: `service.stop` never answered, launchd runs the job → bootout.
#[tokio::test]
async fn stop_falls_back_to_bootout() {
    let case = &fixture("launchd_commands.json")["stop_falls_back_to_bootout"];
    let sb = Sandbox::new();
    let pid = case["given"]["launchd_pid"].as_u64().unwrap();
    let (asked, server) = hung_on_stop(&sb.endpoint, pid).await;
    let r = Recorder::new(move |argv| match argv[1].as_str() {
        "list" => CommandOutput::new(0, &list_stdout(Some(pid))),
        "bootout" => CommandOutput::new(0, ""),
        _ => panic!("unexpected {argv:?}"),
    });
    let env = env_for(&sb, Platform::Macos, r.clone(), Arc::default());
    let got = stop(&env, Duration::from_millis(2000)).await.unwrap();
    assert_eq!(to_value!(&got), case["result"]);
    assert_eq!(
        to_value!(&got),
        fixture("cli_stop_launchd.json")["stdout_json"]
    );
    let argv: Vec<Vec<String>> = serde_json::from_value(case["argv"].clone()).unwrap();
    assert_eq!(r.calls(), argv);
    assert!(asked.lock().unwrap().contains(&"service.stop".to_string()));
    server.cancel();
}

/// Nothing answers and launchd has no job: the lock holder gets SIGTERM (`cli_stop_signal.json`);
/// a stale lock (not held) is never signalled; nothing at all → `not_running`.
#[tokio::test]
async fn stop_signals_the_lock_holder_only() {
    for platform in [Platform::Macos, Platform::Linux] {
        let sb = Sandbox::new();
        let r = Recorder::new(|argv| match argv[1].as_str() {
            "list" => CommandOutput::new(0, &list_stdout(None)),
            _ => panic!("unexpected {argv:?}"),
        });
        let spawner = FakeSpawner::with_alive(&[7000]);
        let env = env_for(&sb, platform, r.clone(), spawner.clone());
        // a stale lock file naming 7000: nobody holds it, so 7000 is someone else now
        std::fs::create_dir_all(&env.data_dir).unwrap();
        std::fs::write(env.lock_path(), "7000").unwrap();
        let got = stop(&env, Duration::from_millis(200)).await.unwrap();
        assert_eq!(
            to_value!(&got),
            fixture("cli_stop_not_running.json")["stdout_json"]
        );
        assert!(
            spawner.signals.lock().unwrap().is_empty(),
            "a stale pid is never signalled"
        );
        // held (by this test) with 7000 recorded: SIGTERM, and it ends
        let lock = instance::acquire(&env.lock_path()).unwrap();
        std::fs::write(env.lock_path(), "7000").unwrap();
        let got = stop(&env, Duration::from_millis(200)).await.unwrap();
        assert_eq!(
            to_value!(&got),
            fixture("cli_stop_signal.json")["stdout_json"]
        );
        assert_eq!(spawner.signals.lock().unwrap().clone(), [(7000, false)]);
        // a process that ignores SIGTERM gets SIGKILL after 2 s
        spawner.alive.lock().unwrap().insert(7000);
        spawner.stubborn.store(true, Ordering::SeqCst);
        spawner.signals.lock().unwrap().clear();
        let t0 = std::time::Instant::now();
        stop(&env, Duration::from_millis(200)).await.unwrap();
        assert!(t0.elapsed() >= control::SIGTERM_GRACE);
        assert_eq!(
            spawner.signals.lock().unwrap().clone(),
            [(7000, false), (7000, true)]
        );
        drop(lock);
        let expected: Vec<Vec<String>> = if platform == Platform::Macos {
            vec![vec!["launchctl".into(), "list".into()]; 3]
        } else {
            vec![]
        };
        assert_eq!(r.calls(), expected, "{platform:?}");
    }
}

// ---- diagnose ----------------------------------------------------------------------------------

fn log_lines_of(case: &Value) -> Vec<String> {
    serde_json::from_value(case["stdout_json"]["log"]["lines"].clone()).unwrap()
}

/// Writes the files a `cli_diagnose_*.json` case describes into the sandbox and returns its expected
/// output there.
fn diagnose_setup(sb: &Sandbox, env: &LifecycleEnv, case: &Value) -> Value {
    let out = &case["stdout_json"];
    std::fs::create_dir_all(&env.data_dir).unwrap();
    if let Some(pid) = out["lock"]["pid"].as_u64() {
        std::fs::write(env.lock_path(), pid.to_string()).unwrap();
    }
    if !out["exit_record"].is_null() {
        let rec: ExitRecord = serde_json::from_value(sb.sub_json(&out["exit_record"])).unwrap();
        m80d::features::lifecycle::exit::write(&env.exit_record_path(), &rec).unwrap();
    }
    if out["config"]["ok"] == false {
        std::fs::write(&env.config_path, "# a typo on line 3\n[log]\nlevel = \n").unwrap();
    }
    if out["log"]["exists"] == true {
        let lines = log_lines_of(case);
        let text = if lines.is_empty() {
            "an earlier line\n".to_string()
        } else {
            lines.join("\n") + "\n"
        };
        std::fs::create_dir_all(env.log_file.parent().unwrap()).unwrap();
        std::fs::write(&env.log_file, sb.sub(&text)).unwrap();
    }
    write_plist(sb, &login_args(&env.exe_text()));
    let mut expected = sb.sub_json(out);
    expected["version"] = json!(env!("CARGO_PKG_VERSION"));
    expected
}

/// Every `cli_diagnose_*.json` case with its exit record, config, log and launchd state in a
/// temporary data dir; the config message is compared by its first line (the TOML parser's
/// wording is its own).
#[tokio::test]
async fn diagnose_cases() {
    for name in ["running", "config_invalid", "crashed", "already_running"] {
        let mut case = fixture(&format!("cli_diagnose_{name}.json"));
        let answering = case["stdout_json"]["answering"] == true;
        let me = u64::from(std::process::id());
        if answering {
            // the answering service is an in-process test service: this process
            case = renumber(&case, 51515, me);
        }
        let out = case["stdout_json"].clone();
        let lines: usize = case["argv"][3].as_str().unwrap().parse().unwrap();
        let sb = Sandbox::new();
        let launchd_state = out["launchd"].clone();
        let r = Recorder::new(move |argv| match argv[1].as_str() {
            "list" => match &launchd_state {
                Value::Null => CommandOutput::new(0, &list_stdout(None)),
                j => {
                    let pid = j["pid"].as_u64().map_or("-".to_string(), |p| p.to_string());
                    let st = match (
                        j["last_exit"]["code"].as_i64(),
                        j["last_exit"]["signal"].as_i64(),
                    ) {
                        (Some(c), _) => c.to_string(),
                        (_, Some(s)) => (-s).to_string(),
                        _ => "-".into(),
                    };
                    CommandOutput::new(0, &format!("{LABEL_LINE_HEAD}{pid}\t{st}\tdev.m80.m80d\n"))
                }
            },
            "print-disabled" => CommandOutput::new(0, &print_disabled_stdout("enabled_word")),
            _ => panic!("unexpected {argv:?}"),
        });
        let mut alive = vec![];
        if out["lock"]["alive"] == true {
            alive.push(out["lock"]["pid"].as_u64().unwrap() as u32);
        }
        let env = env_for(
            &sb,
            Platform::Macos,
            r.clone(),
            FakeSpawner::with_alive(&alive),
        );
        let expected = diagnose_setup(&sb, &env, &case);
        let service = if answering {
            Some(serve_service(&sb.endpoint).await)
        } else {
            None
        };
        let mut got = to_value!(&diagnose(&env, lines).await);
        if out["config"]["ok"] == false {
            let first = |v: &Value| v.as_str().unwrap().lines().next().unwrap().to_owned();
            assert_eq!(
                first(&got["config"]["error"]),
                first(&expected["config"]["error"]),
                "{name}"
            );
            assert_eq!(got["config"]["line"], json!(3), "{name}");
            got["config"]["error"] = expected["config"]["error"].clone();
        }
        assert_eq!(got, expected, "{name}");
        assert_allowed(&r.calls());
        if let Some((t, ipc)) = service {
            ipc.cancel();
            t.shutdown().await;
        }
    }
}

/// `diagnose` never takes the lock: while a test holds it, the probe reads its pid, and a second
/// acquire still fails only because it is held.
#[tokio::test]
async fn diagnose_never_takes_the_lock() {
    let sb = Sandbox::new();
    let me = std::process::id();
    let r = Recorder::new(|argv| match argv[1].as_str() {
        "list" => CommandOutput::new(0, &list_stdout(None)),
        _ => CommandOutput::new(1, ""),
    });
    let env = env_for(
        &sb,
        Platform::Macos,
        r.clone(),
        FakeSpawner::with_alive(&[me]),
    );
    let held = instance::acquire(&env.lock_path()).unwrap();
    let d: Diagnosis = diagnose(&env, 5).await;
    assert_eq!((d.lock.pid, d.lock.alive), (Some(me), true));
    assert!(!d.answering);
    assert_eq!(
        d.launchd, None,
        "not loaded: no launchd member (cli_diagnose_already_running.json)"
    );
    match instance::acquire(&env.lock_path()) {
        Err(instance::LockError::AlreadyRunning { pid, .. }) => assert_eq!(pid, Some(me)),
        other => panic!("expected AlreadyRunning, got {other:?}"),
    }
    drop(held);
    // and the log cases of log_tail_cases.json through the same file
    let cases = fixture("log_tail_cases.json");
    for c in cases["cases"].as_array().unwrap() {
        let spec = &c["spec"];
        let nl = spec["newline"].as_str().unwrap_or("\n");
        let count = spec["count"].as_u64().unwrap();
        let pad = spec["pad_to"].as_u64().unwrap_or(0) as usize;
        let lines: Vec<String> = (0..count)
            .map(|i| {
                let l = python_format(spec["line"].as_str().unwrap(), i);
                let n = l.chars().count();
                if n < pad {
                    l + &".".repeat(pad - n)
                } else {
                    l
                }
            })
            .collect();
        let mut body = lines.join(nl);
        if spec["final_newline"].as_bool().unwrap_or(true) {
            body.push_str(nl);
        }
        assert_eq!(
            body.len() as u64,
            c["file_bytes"].as_u64().unwrap(),
            "{}",
            c["name"]
        );
        std::fs::create_dir_all(env.log_file.parent().unwrap()).unwrap();
        std::fs::write(&env.log_file, &body).unwrap();
        let n = c["lines_requested"].as_u64().unwrap() as usize;
        let d = diagnose(&env, n).await;
        let e = &c["expected"];
        assert!(d.log.exists);
        assert_eq!(
            d.log.lines.len() as u64,
            e["count"].as_u64().unwrap(),
            "{}",
            c["name"]
        );
        assert_eq!(json!(d.log.lines.first()), e["first"], "{}", c["name"]);
        assert_eq!(json!(d.log.lines.last()), e["last"], "{}", c["name"]);
        assert_eq!(json!(d.log.truncated), e["truncated"], "{}", c["name"]);
        if let Some(l) = e.get("lines") {
            assert_eq!(json!(d.log.lines), *l, "{}", c["name"]);
        }
    }
    assert_eq!(
        cases["max_bytes"],
        json!(m80d::features::lifecycle::log_tail::MAX_BYTES)
    );
    assert_eq!(
        cases["max_line_bytes"],
        json!(m80d::features::lifecycle::log_tail::MAX_LINE_BYTES)
    );
    assert_eq!(
        cases["max_lines"],
        json!(m80d::features::lifecycle::log_tail::MAX_LINES)
    );
}

/// The two Python format forms the log cases use: `{i}` and `{i:06d}`.
fn python_format(f: &str, i: u64) -> String {
    f.replace("{i:06d}", &format!("{i:06}"))
        .replace("{i}", &i.to_string())
}

/// A broken config is reported with its line, a good one as ok; a missing one is ok.
#[test]
fn config_check() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    let c = control::check_config(&p);
    assert!(c.ok && c.error.is_none() && c.line.is_none(), "missing: ok");
    std::fs::write(&p, "[link]\nretries = 2\n").unwrap();
    assert!(control::check_config(&p).ok);
    std::fs::write(&p, "[link]\nretries = 2\nretries = 3\n").unwrap();
    let c = control::check_config(&p);
    assert!(!c.ok);
    assert_eq!(c.line, Some(3));
    assert!(c
        .error
        .unwrap()
        .starts_with(&format!("invalid config {}", p.display())));
}

// ---- the exit codes and records ----------------------------------------------------------------

#[test]
fn exit_codes_and_records_have_the_contracts_shape() {
    for row in fixture("exit_codes.json").as_array().unwrap() {
        let code = row["code"].as_i64().unwrap() as i32;
        let reason = ExitReason::from_code(code).unwrap();
        assert_eq!(to_value!(&reason), row["reason"], "{code}");
    }
    for name in [
        "config_invalid",
        "already_running",
        "socket",
        "panic",
        "stopped",
    ] {
        let v = fixture(&format!("exit_record_{name}.json"));
        let r: ExitRecord = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(to_value!(&r), v, "{name}");
        assert_eq!(r.reason.code(), r.code, "{name}");
        assert_eq!(to_value!(&r.reason), json!(name), "{name}");
    }
}

// ---- status, service.stop, service.log_file ----------------------------------------------------

/// `status` decodes the fixtures, the old service's with the defaults a client assumes.
#[test]
fn status_fixtures_decode() {
    for name in ["ipc_status.json", "ipc_status_no_problems.json"] {
        let v = fixture(name);
        let st: Status = serde_json::from_value(v["result"].clone()).unwrap();
        let p = &st.service.process;
        assert_eq!(p.api_major, 1);
        assert_eq!(p.started_by, StartedBy::LoginItem);
        assert_eq!(p.exe.as_deref(), Some(APP_M80D));
        assert_eq!(
            p.log_path.as_deref(),
            Some("/Users/me/Library/Logs/m80d.log")
        );
        assert_eq!(
            st.problems.len(),
            v["result"]["problems"].as_array().unwrap().len()
        );
        assert_eq!(to_value!(&st.problems), v["result"]["problems"], "{name}");
    }
    let old = fixture("ipc_status_old_service.json");
    let st: Status = serde_json::from_value(old["result"].clone()).unwrap();
    let d = &old["decoded_defaults"];
    assert_eq!(json!(st.service.process.api_major), d["api_major"]);
    assert_eq!(json!(st.service.process.exe), d["exe"]);
    assert_eq!(to_value!(&st.service.process.started_by), d["started_by"]);
    assert_eq!(json!(st.service.process.log_path), d["log_path"]);
    assert_eq!(to_value!(&st.problems), d["problems"]);
    // an unknown started_by decodes as other
    let mut v = old["result"].clone();
    v["service"]["started_by"] = json!("someone_new");
    let st: Status = serde_json::from_value(v).unwrap();
    assert_eq!(st.service.process.started_by, StartedBy::Other);
}

/// A test service reports the defaults (api_major 1, started_by other, exe and log_path null) and
/// has no `service.log_file`; `service.stop` answers `{}` (twice) and asks main.rs to stop.
#[tokio::test]
async fn test_service_reports_defaults_and_serves_service_stop() {
    let sb = Sandbox::new();
    let (t, ipc) = serve_service(&sb.endpoint).await;
    let c = Client::connect(&sb.endpoint).await.unwrap();
    let st = c.status().await.unwrap();
    assert_eq!(
        st.service.process,
        m80_ipc::api::service::ProcessInfo::default()
    );
    assert_eq!(
        st.service.process.api_major,
        m80_ipc::api::service::API_MAJOR
    );
    assert_eq!(st.service.process.started_by, StartedBy::Other);
    assert!(st.service.process.exe.is_none() && st.service.process.log_path.is_none());
    assert!(!st.problems.iter().any(|p| p.id == "service.log_file"));
    let raw: Value = c.call_raw("status", json!({})).await.unwrap();
    for k in ["api_major", "exe", "started_by", "log_path"] {
        assert!(
            raw["service"].get(k).is_some(),
            "status.service.{k} present"
        );
    }
    assert!(raw["problems"].is_array());
    let requested = stop_requested(&t.h);
    let f = fixture("ipc_service_stop.json");
    assert!(!requested.is_cancelled());
    for _ in 0..2 {
        let r = c
            .call_raw("service.stop", f["params"].clone())
            .await
            .unwrap();
        assert_eq!(r, f["result"]);
    }
    assert!(requested.is_cancelled());
    ipc.cancel();
    t.shutdown().await;
}

/// `service.log_file` is set when `main.rs` could not open the log file (its extension).
#[tokio::test]
async fn log_file_problem_when_the_log_cannot_be_opened() {
    let example = &fixture("problems_examples.json")["service.log_file"];
    let mut ext = Extensions::default();
    ext.insert(LogFileError {
        path: "/Users/me/Library/Logs/m80d.log".into(),
        error: "Permission denied (os error 13)".into(),
    });
    let t = common::start_ext(|_| {}, |_| {}, ext);
    let p = problems(&t.h)
        .list()
        .into_iter()
        .find(|p| p.id == "service.log_file")
        .expect("service.log_file is set");
    assert_eq!(p.severity, Severity::Warning);
    assert_eq!(json!(p.title), example["title"]);
    assert_eq!(json!(p.detail), example["detail"]);
    assert_eq!(json!(p.feature), example["feature"]);
    assert_eq!(p.action, None);
    assert_eq!(
        t.h.status()
            .problems
            .iter()
            .filter(|p| p.id == "service.log_file")
            .count(),
        1
    );
    t.shutdown().await;
}

// ---- the seam ----------------------------------------------------------------------------------

/// The real system (`LifecycleEnv::real`) is used only by `main.rs`.
#[test]
fn the_real_system_is_used_only_by_main() {
    let needle = concat!("LifecycleEnv::", "real(");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = vec![];
    let mut stack = vec![
        root.join("crates"),
        root.join("tests"),
        root.join("ui/src-tauri/src"),
    ];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd {
            let p = e.unwrap().path();
            if p.is_dir() {
                if p.file_name()
                    .is_some_and(|n| n != "target" && n != "node_modules")
                {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs")
                && std::fs::read_to_string(&p).is_ok_and(|t| t.contains(needle))
            {
                found.push(p.strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    assert_eq!(found, ["crates/m80d/src/main.rs"], "{found:?}");
}
