//! Fakes for the Supervisor's tests: a [`World`] holding a fake service and what the app's m80d would
//! report, a recording [`FakeRunner`] (the m80d control subcommands answer from the world, shaped as
//! `fixtures/cli_*.json`), a [`FakeNet`] dialer serving the world's service in memory (so the tests run on
//! tokio's paused clock), and the same service on a real temporary Unix socket.
//!
//! Nothing here touches the real system: no process is started, no login item, no real path.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m80_ipc::local::BoxStream;
use m80_ui_lib::bridge::{Bridge, EventSink};
use m80_ui_lib::lifecycle::{
    AppEnv, Dialer, ExitInfo, Platform, ProcessRunner, RunOutput, Spawned, Supervisor, Timing,
    Transition,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::watch;

// The fixtures' paths (fixtures/README.md: macOS, user `me`, the app in /Applications).
pub const M80D_FIX: &str = "/Applications/MASS80 Manager.app/Contents/MacOS/m80d";
pub const M80D_CARGO_FIX: &str = "/Users/me/.cargo/bin/m80d";
pub const LOG_FIX: &str = "/Users/me/Library/Logs/m80d.log";
pub const SOCKET_FIX: &str = "/Users/me/Library/Application Support/dev.m80.m80d/m80d.sock";
pub const CONFIG_FIX: &str = "/Users/me/Library/Application Support/dev.m80.m80d/config.toml";
pub const LOGIN_PLIST_FIX: &str = "/Users/me/Library/LaunchAgents/dev.m80.m80d.plist";
pub const APP_VERSION_FIX: &str = "0.2.0";
/// The endpoint the tests' bridge is built with (never the real platform default).
pub const DEFAULT_ENDPOINT: &str = "mem://platform-default";

pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/lifecycle/fixtures")
}

/// A fixture file as JSON.
pub fn fixture(name: &str) -> Value {
    let p = fixtures_dir().join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// A fixture's `stdout_json` (the `cli_*.json` files).
pub fn cli(name: &str) -> Value {
    fixture(name)["stdout_json"].clone()
}

/// The Supervisor's wall clock (it follows tokio's paused clock).
pub use m80_ui_lib::lifecycle::supervisor::wall_ms;

/// Records events (`m80:service`, `m80:connection`, ...).
#[derive(Default)]
pub struct Recorder(pub Mutex<Vec<(String, Value)>>);

impl EventSink for Recorder {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_owned(), payload));
    }
}

impl Recorder {
    pub fn events(&self) -> Vec<(String, Value)> {
        self.0.lock().unwrap().clone()
    }
    pub fn of(&self, name: &str) -> Vec<Value> {
        self.events()
            .into_iter()
            .filter(|e| e.0 == name)
            .map(|e| e.1)
            .collect()
    }
    pub fn connection_flags(&self) -> Vec<bool> {
        self.of("m80:connection")
            .into_iter()
            .map(|v| v["connected"].as_bool().unwrap())
            .collect()
    }
}

/// A service the world can run.
#[derive(Debug, Clone)]
pub struct ServiceSpec {
    pub api_major: u32,
    pub version: String,
    pub pid: u32,
    pub exe: Option<String>,
    pub started_by: String,
    pub log_path: Option<String>,
    /// launchd's job runs it (macOS `launchctl list` shows its pid).
    pub launchd: bool,
}

impl ServiceSpec {
    /// The app's own service under the login item, as the fixtures' `service_info()`.
    pub fn own(pid: u32) -> ServiceSpec {
        ServiceSpec {
            api_major: 1,
            version: APP_VERSION_FIX.into(),
            pid,
            exe: Some(M80D_FIX.into()),
            started_by: "login_item".into(),
            log_path: Some(LOG_FIX.into()),
            launchd: true,
        }
    }
    /// The app's own service started by the bridge (Windows, Linux).
    pub fn spawned(pid: u32) -> ServiceSpec {
        ServiceSpec {
            started_by: "app".into(),
            launchd: false,
            ..ServiceSpec::own(pid)
        }
    }
    /// Someone's `m80d run` in a terminal.
    pub fn elsewhere(pid: u32) -> ServiceSpec {
        ServiceSpec {
            exe: Some(M80D_CARGO_FIX.into()),
            started_by: "other".into(),
            launchd: false,
            ..ServiceSpec::own(pid)
        }
    }
    pub fn api(mut self, major: u32, version: &str) -> ServiceSpec {
        self.api_major = major;
        self.version = version.into();
        self
    }
    pub fn version(mut self, v: &str) -> ServiceSpec {
        self.version = v.into();
        self
    }

    /// `status`: `fixtures/ipc_status_no_problems.json` with this service's facts.
    pub fn status(&self) -> Value {
        let mut st = fixture("ipc_status_no_problems.json")["result"].clone();
        let s = &mut st["service"];
        s["api_major"] = json!(self.api_major);
        s["version"] = json!(self.version);
        s["pid"] = json!(self.pid);
        s["exe"] = json!(self.exe);
        s["started_by"] = json!(self.started_by);
        s["log_path"] = json!(self.log_path);
        st
    }
}

/// What `m80d start --json` does.
#[derive(Debug, Clone)]
pub enum OnStart {
    /// Answers `how`; the service comes up `after` with `spec`.
    Up {
        how: &'static str,
        after: Duration,
        spec: ServiceSpec,
    },
    /// Answers `how`; the process fails at once: this exit record (its `ended_ms` set to now) and
    /// launchd's last exit.
    Fail {
        how: &'static str,
        record: Value,
        last_exit: Value,
    },
    /// Answers `how`; nothing ever answers.
    Silent { how: &'static str },
    /// Prints `{"error": {kind, message}}`, exit 1.
    Error { kind: &'static str, message: String },
}

/// What a child the bridge spawns does (Windows, Linux).
#[derive(Debug, Clone)]
pub enum OnSpawn {
    Up {
        after: Duration,
        spec: ServiceSpec,
    },
    /// Ends at once with this status, writing this exit record (its pid and `ended_ms` filled in).
    Exit {
        status: ExitInfo,
        record: Option<Value>,
    },
    /// The OS refuses to start it.
    Refuse(String),
    Silent,
}

struct Live {
    spec: ServiceSpec,
    gen: u64,
    answering: bool,
}

pub struct WorldState {
    pub platform: Platform,
    pub endpoint: String,
    live: Option<Live>,
    gens: u64,
    pub version_out: String,
    pub login_item: Value,
    pub login_on_error: Option<Value>,
    pub on_start: OnStart,
    pub on_spawn: OnSpawn,
    pub launchd: Value,
    pub exit_record: Value,
    pub config: Value,
    pub log: Value,
    pub lock: Value,
    /// argv (without the program) of every m80d run, in order.
    pub calls: Vec<Vec<String>>,
    /// The program every m80d run used.
    pub programs: Vec<PathBuf>,
    pub spawns: Vec<(PathBuf, Vec<String>, PathBuf)>,
    pub reveals: Vec<PathBuf>,
    pub children: BTreeMap<u32, Option<ExitInfo>>,
    pub next_pid: u32,
    pub hold_dial: bool,
    /// Whether the app's state file existed each time `login-item on` ran.
    pub state_file_at_on: Vec<bool>,
    pub state_file: Option<PathBuf>,
}

/// The fake world.
pub struct World {
    pub s: Mutex<WorldState>,
    alive: watch::Sender<Option<u64>>,
    rt: Mutex<Option<tokio::runtime::Handle>>,
}

impl World {
    pub fn new(platform: Platform) -> Arc<World> {
        let crashed = cli("cli_diagnose_crashed.json");
        Arc::new(World {
            s: Mutex::new(WorldState {
                platform,
                endpoint: SOCKET_FIX.into(),
                live: None,
                gens: 0,
                version_out: format!("m80d {APP_VERSION_FIX}\n"),
                login_item: cli("cli_login_item_status_ok.json"),
                login_on_error: None,
                on_start: OnStart::Silent { how: "login_item" },
                on_spawn: OnSpawn::Silent,
                launchd: if platform == Platform::Macos {
                    json!({"label": "dev.m80.m80d", "loaded": true, "pid": null, "last_exit": null})
                } else {
                    Value::Null
                },
                exit_record: Value::Null,
                config: crashed["config"].clone(),
                log: crashed["log"].clone(),
                lock: json!({"path": "/Users/me/Library/Application Support/dev.m80.m80d/m80d.lock",
                             "pid": null, "alive": false}),
                calls: Vec::new(),
                programs: Vec::new(),
                spawns: Vec::new(),
                reveals: Vec::new(),
                children: BTreeMap::new(),
                next_pid: 7000,
                hold_dial: false,
                state_file_at_on: Vec::new(),
                state_file: None,
            }),
            alive: watch::channel(None).0,
            rt: Mutex::new(None),
        })
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut WorldState) -> R) -> R {
        f(&mut self.s.lock().unwrap())
    }

    /// The service comes up now.
    pub fn up(&self, spec: ServiceSpec) {
        let gen = self.with(|w| {
            w.gens += 1;
            if spec.launchd && w.launchd.is_object() {
                w.launchd["loaded"] = json!(true);
                w.launchd["pid"] = json!(spec.pid);
            }
            w.lock["pid"] = json!(spec.pid);
            w.lock["alive"] = json!(true);
            w.live = Some(Live {
                spec,
                gen: w.gens,
                answering: true,
            });
            w.gens
        });
        self.alive.send_replace(Some(gen));
    }

    /// The service ends: `last_exit` is launchd's (`{"signal": 11}`, `{"code": 0}`), `record` the exit
    /// record it wrote (None: none, e.g. a crash by a signal), `child` the status of the bridge's child.
    pub fn end(&self, last_exit: Value, record: Option<Value>, child: Option<ExitInfo>) {
        self.with(|w| {
            if let Some(l) = w.live.take() {
                if l.spec.launchd && w.launchd.is_object() {
                    w.launchd["pid"] = Value::Null;
                    w.launchd["last_exit"] = last_exit;
                }
                w.lock["alive"] = json!(false);
                if let Some(r) = record {
                    w.exit_record = stamp(r, l.spec.pid);
                }
                if let (Some(c), true) = (child, w.children.contains_key(&l.spec.pid)) {
                    w.children.insert(l.spec.pid, Some(c));
                }
            }
        });
        self.alive.send_replace(None);
    }

    /// A crash by a signal (no exit record).
    pub fn crash(&self, signal: u32) {
        let child = Some(ExitInfo::Signal(signal as i32));
        self.end(json!({"signal": signal}), None, child);
    }

    /// A normal stop (`service.stop`, SIGTERM): exit 0, record `stopped`.
    pub fn stop_normally(&self) {
        let rec = fixture("exit_record_stopped.json");
        self.end(json!({"code": 0}), Some(rec), Some(ExitInfo::Code(0)));
    }

    pub fn set_answering(&self, on: bool) {
        self.with(|w| {
            if let Some(l) = w.live.as_mut() {
                l.answering = on;
            }
        });
    }

    pub fn live_pid(&self) -> Option<u32> {
        self.with(|w| w.live.as_ref().map(|l| l.spec.pid))
    }

    pub fn calls(&self) -> Vec<Vec<String>> {
        self.with(|w| w.calls.clone())
    }

    /// The calls whose first argument is `first`.
    pub fn calls_of(&self, first: &str) -> Vec<Vec<String>> {
        self.calls()
            .into_iter()
            .filter(|c| c.first().map(String::as_str) == Some(first))
            .collect()
    }

    /// A launchd retry that failed again (macOS): a new exit record with `pid`, ended now.
    pub fn failed_again(&self, record: Value, pid: u32, last_exit: Value) {
        self.with(|w| {
            let mut r = record;
            r["pid"] = json!(pid);
            r["ended_ms"] = json!(wall_ms());
            r["started_ms"] = json!(wall_ms() - 10);
            w.exit_record = r;
            w.launchd["pid"] = Value::Null;
            w.launchd["last_exit"] = last_exit;
        });
    }

    fn live_gen_at(&self, endpoint: &str) -> Option<u64> {
        self.with(|w| {
            (w.endpoint == endpoint)
                .then(|| w.live.as_ref().map(|l| l.gen))
                .flatten()
        })
    }

    fn answer_status(&self, gen: u64) -> Option<Value> {
        self.with(|w| {
            let l = w.live.as_ref().filter(|l| l.gen == gen && l.answering)?;
            Some(l.spec.status())
        })
    }

    fn after(self: &Arc<Self>, d: Duration, f: impl FnOnce(&World) + Send + 'static) {
        if d.is_zero() {
            f(self);
            return;
        }
        let me = self.clone();
        let rt = self.rt.lock().unwrap().clone().expect("runtime handle");
        rt.spawn(async move {
            tokio::time::sleep(d).await;
            f(&me);
        });
    }

    /// Serves the world's service on a real Unix socket at `path` (real-time tests).
    #[cfg(unix)]
    pub fn listen_unix(self: &Arc<Self>, path: &Path) -> tokio::task::JoinHandle<()> {
        let listener = tokio::net::UnixListener::bind(path).unwrap();
        let ep = path.display().to_string();
        self.with(|w| w.endpoint = ep.clone());
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                // Nothing runs: the connection closes at once (the handshake fails).
                if let Some(gen) = me.live_gen_at(&ep) {
                    tokio::spawn(serve(me.clone(), stream, gen));
                }
            }
        })
    }
}

/// Fills an exit record's `pid` and times.
fn stamp(mut r: Value, pid: u32) -> Value {
    r["pid"] = json!(pid);
    r["ended_ms"] = json!(wall_ms());
    r
}

/// One fake service connection: `status`, `subscribe`, `service.stop`, anything else echoed.
async fn serve<S: AsyncRead + AsyncWrite + Send + 'static>(world: Arc<World>, stream: S, gen: u64) {
    let (rd, mut wr) = tokio::io::split(stream);
    let mut lines = BufReader::new(rd).lines();
    let mut alive = world.alive.subscribe();
    loop {
        tokio::select! {
            l = lines.next_line() => {
                let Ok(Some(line)) = l else { return };
                let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
                let id = req["id"].clone();
                let method = req["method"].as_str().unwrap_or_default().to_owned();
                let params = req["params"].clone();
                let result = match method.as_str() {
                    "status" => match world.answer_status(gen) {
                        Some(st) => st,
                        None => continue,
                    },
                    "subscribe" => json!({"topics": params["topics"]}),
                    "service.stop" => json!({}),
                    _ => json!({"method": method, "params": params}),
                };
                let mut out = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
                out.push('\n');
                if wr.write_all(out.as_bytes()).await.is_err() {
                    return;
                }
                if method == "service.stop" {
                    world.stop_normally();
                }
            }
            _ = async { alive.wait_for(|g| *g != Some(gen)).await.is_ok() } => return,
        }
    }
}

/// The world's service, in memory.
pub struct FakeNet(pub Arc<World>);

impl Dialer for FakeNet {
    fn dial<'a>(
        &'a self,
        endpoint: &'a str,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxStream>> + Send + 'a>> {
        Box::pin(async move {
            if self.0.with(|w| w.hold_dial) {
                std::future::pending::<()>().await;
            }
            let Some(gen) = self.0.live_gen_at(endpoint) else {
                return Err(io::ErrorKind::ConnectionRefused.into());
            };
            let (a, b) = tokio::io::duplex(1 << 16);
            tokio::spawn(serve(self.0.clone(), b, gen));
            Ok(Box::new(a) as BoxStream)
        })
    }
}

/// The app's m80d, answering from the world.
pub struct FakeRunner(pub Arc<World>);

fn out(v: Value, code: i32) -> io::Result<RunOutput> {
    Ok(RunOutput {
        code: Some(code),
        stdout: format!("{v}\n"),
        stderr: String::new(),
    })
}

impl ProcessRunner for FakeRunner {
    fn run(&self, program: &Path, args: &[String], _timeout: Duration) -> io::Result<RunOutput> {
        let world = &self.0;
        world.with(|w| {
            w.calls.push(args.to_vec());
            w.programs.push(program.to_path_buf());
        });
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let program_s = program.display().to_string();
        match a.as_slice() {
            ["--version"] => Ok(RunOutput {
                code: Some(0),
                stdout: world.with(|w| w.version_out.clone()),
                stderr: String::new(),
            }),
            ["login-item", op, "--json"] => world.with(|w| match *op {
                "status" => out(w.login_item.clone(), 0),
                "on" => {
                    let existed = w.state_file.as_ref().is_some_and(|p| p.is_file());
                    w.state_file_at_on.push(existed);
                    if let Some(e) = w.login_on_error.clone() {
                        return out(e, 1);
                    }
                    let mut li = cli("cli_login_item_on.json");
                    li["program"] = json!(program_s);
                    w.login_item = li.clone();
                    out(li, 0)
                }
                "off" => {
                    let li = cli("cli_login_item_off.json");
                    w.login_item = li.clone();
                    out(li, 0)
                }
                "repair" => {
                    let mut li = cli("cli_login_item_repair.json");
                    li["program"] = json!(program_s);
                    w.login_item = li.clone();
                    out(li, 0)
                }
                _ => out(json!({"error": {"kind": "usage", "message": "?"}}), 1),
            }),
            ["start", "--json"] => {
                if let Some(pid) = world.live_pid() {
                    return out(
                        json!({"how": "already_running", "pid": pid, "repaired": false}),
                        0,
                    );
                }
                let what = world.with(|w| {
                    // `m80d start`'s `launchctl bootout` + `bootstrap`: a fresh job has no last exit yet.
                    if w.launchd.is_object() && !matches!(w.on_start, OnStart::Error { .. }) {
                        w.launchd["last_exit"] = Value::Null;
                        w.launchd["pid"] = Value::Null;
                    }
                    w.on_start.clone()
                });
                match what {
                    OnStart::Up { how, after, spec } => {
                        world.after(after, move |w| w.up(spec));
                        out(json!({"how": how, "pid": null, "repaired": false}), 0)
                    }
                    OnStart::Fail {
                        how,
                        record,
                        last_exit,
                    } => {
                        world.with(|w| {
                            let mut r = record;
                            r["ended_ms"] = json!(wall_ms());
                            r["started_ms"] = json!(wall_ms() - 10);
                            w.exit_record = r;
                            w.launchd["pid"] = Value::Null;
                            w.launchd["last_exit"] = last_exit;
                        });
                        out(json!({"how": how, "pid": null, "repaired": false}), 0)
                    }
                    OnStart::Silent { how } => {
                        out(json!({"how": how, "pid": null, "repaired": false}), 0)
                    }
                    OnStart::Error { kind, message } => {
                        out(json!({"error": {"kind": kind, "message": message}}), 1)
                    }
                }
            }
            ["stop", "--json", ..] => match world.live_pid() {
                Some(pid) => {
                    world.stop_normally();
                    out(json!({"how": "ipc", "pid": pid}), 0)
                }
                None => out(json!({"how": "not_running", "pid": null}), 0),
            },
            ["diagnose", "--json", "--log-lines", n] => {
                let n: usize = n.parse().unwrap();
                let v = world.with(|w| {
                    let live = w.live.as_ref();
                    let mut log = w.log.clone();
                    if let Some(lines) = log["lines"].as_array_mut() {
                        let skip = lines.len().saturating_sub(n);
                        lines.drain(..skip);
                    }
                    json!({
                        "v": 1, "version": APP_VERSION_FIX, "exe": program_s, "endpoint": w.endpoint,
                        "answering": live.is_some_and(|l| l.answering),
                        "pid": live.map(|l| l.spec.pid),
                        "lock": w.lock, "launchd": w.launchd, "exit_record": w.exit_record,
                        "config": w.config, "log": log, "login_item": w.login_item,
                    })
                });
                out(v, 0)
            }
            _ => out(
                json!({"error": {"kind": "usage", "message": format!("unexpected {args:?}")}}),
                1,
            ),
        }
    }

    fn spawn_detached(
        &self,
        program: &Path,
        args: &[String],
        stderr_to: &Path,
    ) -> io::Result<Box<dyn Spawned>> {
        let world = &self.0;
        let what = world.with(|w| {
            w.spawns.push((
                program.to_path_buf(),
                args.to_vec(),
                stderr_to.to_path_buf(),
            ));
            w.on_spawn.clone()
        });
        if let OnSpawn::Refuse(m) = &what {
            return Err(io::Error::other(m.clone()));
        }
        let pid = world.with(|w| {
            let pid = w.next_pid;
            w.next_pid += 1;
            w.children.insert(pid, None);
            pid
        });
        match what {
            OnSpawn::Up { after, mut spec } => {
                spec.pid = pid;
                world.after(after, move |w| w.up(spec));
            }
            OnSpawn::Exit { status, record } => world.with(|w| {
                w.children.insert(pid, Some(status));
                if let Some(r) = record {
                    w.exit_record = stamp(r, pid);
                }
            }),
            OnSpawn::Refuse(_) | OnSpawn::Silent => {}
        }
        Ok(Box::new(FakeChild {
            pid,
            world: world.clone(),
        }))
    }

    fn reveal(&self, path: &Path) -> io::Result<()> {
        self.0.with(|w| w.reveals.push(path.to_path_buf()));
        Ok(())
    }
}

struct FakeChild {
    pid: u32,
    world: Arc<World>,
}

impl Spawned for FakeChild {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>> {
        Ok(self
            .world
            .with(|w| w.children.get(&self.pid).copied().flatten()))
    }
}

/// A Supervisor with a fake world in a temporary directory.
pub struct Rig {
    pub world: Arc<World>,
    pub sup: Arc<Supervisor>,
    pub bridge: Arc<Bridge>,
    pub rec: Arc<Recorder>,
    pub dir: tempfile::TempDir,
    pub env: AppEnv,
    pub m80d: PathBuf,
    run: Option<tokio::task::JoinHandle<()>>,
}

pub struct RigOpts {
    pub platform: Platform,
    pub m80d: bool,
    /// `$M80D_SOCKET` (else the app follows its m80d's endpoint, then the bridge's default).
    pub socket_override: Option<String>,
    pub timing: Timing,
    pub dialer: Option<Arc<dyn Dialer>>,
    /// The app's config directory cannot be created (a file is in the way).
    pub state_dir_blocked: bool,
}

impl RigOpts {
    pub fn new(platform: Platform) -> RigOpts {
        RigOpts {
            platform,
            m80d: true,
            socket_override: Some(SOCKET_FIX.into()),
            timing: Timing::default(),
            dialer: None,
            state_dir_blocked: false,
        }
    }
}

impl Rig {
    /// Builds the rig (inside a runtime); `run()` starts the Supervisor.
    pub fn new(opts: RigOpts) -> Rig {
        let world = World::new(opts.platform);
        *world.rt.lock().unwrap() = Some(tokio::runtime::Handle::current());
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        let name = if opts.platform == Platform::Windows {
            "m80d.exe"
        } else {
            "m80d"
        };
        let m80d = app.join(name);
        if opts.m80d {
            std::fs::write(&m80d, b"fake").unwrap();
        }
        let empty = dir.path().join("empty-path");
        std::fs::create_dir_all(&empty).unwrap();
        let env = AppEnv {
            platform: opts.platform,
            exe_dir: app,
            m80d_bin: None,
            path_var: Some(empty.into_os_string()),
            socket_override: opts.socket_override,
            state_dir: if opts.state_dir_blocked {
                std::fs::write(dir.path().join("blocker"), b"").unwrap();
                dir.path().join("blocker").join("state")
            } else {
                dir.path().join("state")
            },
            spawn_stderr: dir.path().join("logs").join("m80d.log"),
        };
        world.with(|w| w.state_file = Some(env.state_file()));
        let rec = Arc::new(Recorder::default());
        let bridge = Arc::new(Bridge::new(DEFAULT_ENDPOINT.into(), rec.clone()));
        let dialer = opts
            .dialer
            .unwrap_or_else(|| Arc::new(FakeNet(world.clone())));
        let sup = Supervisor::new(
            env.clone(),
            Arc::new(FakeRunner(world.clone())),
            dialer,
            bridge.clone(),
            rec.clone(),
            opts.timing,
        );
        Rig {
            world,
            sup,
            bridge,
            rec,
            dir,
            env,
            m80d,
            run: None,
        }
    }

    /// The next app start: a new Supervisor and bridge on the same world and the same directories.
    pub fn next_app_start(mut self) -> Rig {
        if let Some(h) = self.run.take() {
            h.abort();
        }
        let rec = Arc::new(Recorder::default());
        let bridge = Arc::new(Bridge::new(DEFAULT_ENDPOINT.into(), rec.clone()));
        let sup = Supervisor::new(
            self.env.clone(),
            Arc::new(FakeRunner(self.world.clone())),
            Arc::new(FakeNet(self.world.clone())),
            bridge.clone(),
            rec.clone(),
            Timing::default(),
        );
        let dir = std::mem::replace(&mut self.dir, tempfile::tempdir().unwrap());
        Rig {
            world: self.world.clone(),
            sup,
            bridge,
            rec,
            dir,
            env: self.env.clone(),
            m80d: self.m80d.clone(),
            run: None,
        }
    }

    pub fn macos() -> Rig {
        Rig::new(RigOpts::new(Platform::Macos))
    }

    pub fn run(&mut self) {
        let s = self.sup.clone();
        self.run = Some(tokio::spawn(async move { s.run().await }));
    }

    /// Waits (virtual time on a paused clock) until `pred` holds, at most `max_s` seconds.
    pub async fn until(&self, what: &str, max_s: f64, mut pred: impl FnMut(&Rig) -> bool) {
        let limit = tokio::time::Instant::now() + Duration::from_secs_f64(max_s);
        while !pred(self) {
            if tokio::time::Instant::now() >= limit {
                panic!(
                    "timed out waiting for {what}; state {:?}; history {:#?}",
                    self.sup.state().state,
                    self.sup.history()
                );
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub async fn until_state(&self, state: &str, max_s: f64) {
        self.until(state, max_s, |r| r.state_name() == state).await;
    }

    pub fn state_name(&self) -> String {
        self.sup.state().state.as_str().to_owned()
    }

    pub fn history(&self) -> Vec<Transition> {
        self.sup.history()
    }

    /// The state as JSON with this rig's paths replaced by the fixtures' and the times zeroed.
    pub fn snapshot(&self) -> Value {
        self.normalise(serde_json::to_value(self.sup.state()).unwrap())
    }

    pub fn normalise(&self, v: Value) -> Value {
        let m = self.m80d.display().to_string();
        norm(v, &m)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(h) = self.run.take() {
            h.abort();
        }
    }
}

/// Replaces `m80d` (the rig's app m80d) by the fixtures' path, the app's version by the fixtures', and
/// every `*_ms` number by 0, so a result compares with a fixture "loosely" in time.
pub fn norm(v: Value, m80d: &str) -> Value {
    fn walk(v: &mut Value, m80d: &str, key: Option<&str>) {
        match v {
            Value::String(s) if s == m80d => *s = M80D_FIX.into(),
            Value::Number(_) if key.is_some_and(|k| k.ends_with("_ms")) => *v = json!(0),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, m80d, None)),
            Value::Object(o) => {
                for (k, x) in o.iter_mut() {
                    walk(x, m80d, Some(k));
                }
                if let Some(app) = o.get_mut("app") {
                    if app.get("version").is_some() {
                        app["version"] = json!(APP_VERSION_FIX);
                    }
                }
            }
            _ => {}
        }
    }
    let mut v = v;
    walk(&mut v, m80d, None);
    v
}

/// The fixture `app_service_state_<name>.json` result, normalised.
pub fn state_fixture(name: &str) -> Value {
    norm(
        fixture(&format!("app_service_state_{name}.json"))["result"].clone(),
        M80D_FIX,
    )
}

/// Sleeps until `t_s` seconds after `base` (virtual time).
pub async fn at(base: tokio::time::Instant, t_s: f64) {
    tokio::time::sleep_until(base + Duration::from_secs_f64(t_s)).await;
}
