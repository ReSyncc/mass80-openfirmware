//! The executor seam (contract README "Executor"): everything that touches the computer goes
//! through [`Executor`]. A fake is how every service test runs actions ([`FakeExecutor`]), the
//! recorder is how the cross-stack suite does ([`RecordExecutor`], `[deck] executor = "record"`).
//!
//! **No shell, anywhere.** `command` starts the program directly with its argument vector
//! ([`build_command`]: `std::process::Command::new(program).args(args)`); no string is ever handed
//! to `sh -c`, `cmd /c`, PowerShell or similar, nothing is globbed, expanded or interpolated. `open`
//! runs `/usr/bin/open <target>` (macOS) or `xdg-open <target>` (others) directly, with the target
//! as its only argument, or calls `ShellExecuteW` (Windows). The unit test
//! `no_code_path_builds_a_shell_command_line` scans this module's sources for shell invocations.
//!
//! | implementation | where |
//! |---|---|
//! | [`SystemExecutor`] macOS | `macos.rs` (FFI: CoreGraphics key events, the Accessibility check, the lock probe) |
//! | [`SystemExecutor`] Windows (**not compiled or run here: unverified**) | `windows.rs` |
//! | [`SystemExecutor`] other OS | here: `command`, `open` (`xdg-open`); the rest "not supported on this computer"; never locked |
//! | [`FakeExecutor`] | `fake.rs`, tests |
//! | [`RecordExecutor`] | here |

pub mod fake;
pub mod keys;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::feature::BoxFuture;

pub use fake::{Call, FakeExecutor, Script};

/// A program to start: argv, never a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Absolute path of the program (argv\[0\]).
    pub program: PathBuf,
    /// argv\[1…\], exactly.
    pub args: Vec<String>,
    /// Working directory; None: the user's home.
    pub cwd: Option<PathBuf>,
    /// Added to the service's environment.
    pub env: Vec<(String, String)>,
}

/// How a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessEnd {
    /// It exited with this code.
    Exited(i32),
    /// A signal stopped it (Unix).
    Signalled(i32),
}

/// A process that ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    /// How it ended.
    pub end: ProcessEnd,
    /// The last 4096 bytes of stdout + stderr.
    pub output: Vec<u8>,
}

/// The failure detail ("program not found", ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecError(pub String);

/// A media key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// Play / pause.
    PlayPause,
    /// Next track.
    Next,
    /// Previous track.
    Previous,
    /// Stop.
    Stop,
    /// Volume up.
    VolumeUp,
    /// Volume down.
    VolumeDown,
    /// Mute.
    Mute,
}

impl MediaKey {
    /// Every key, in the contract's order.
    pub const ALL: [MediaKey; 7] = [
        MediaKey::PlayPause,
        MediaKey::Next,
        MediaKey::Previous,
        MediaKey::Stop,
        MediaKey::VolumeUp,
        MediaKey::VolumeDown,
        MediaKey::Mute,
    ];

    /// The `media` action's `key`.
    pub const fn name(self) -> &'static str {
        match self {
            MediaKey::PlayPause => "play_pause",
            MediaKey::Next => "next",
            MediaKey::Previous => "previous",
            MediaKey::Stop => "stop",
            MediaKey::VolumeUp => "volume_up",
            MediaKey::VolumeDown => "volume_down",
            MediaKey::Mute => "mute",
        }
    }

    /// By name.
    pub fn parse(s: &str) -> Option<MediaKey> {
        MediaKey::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// Everything that touches the computer.
pub trait Executor: Send + Sync + std::fmt::Debug + 'static {
    /// Starts `cmd` directly (argv, never a shell). Resolves when the process ends; dropping the future never
    /// stops the process (its output keeps being drained and discarded).
    fn command(&self, cmd: CommandSpec) -> BoxFuture<'static, Result<Finished, ExecError>>;
    /// Asks the OS to open `target` (a path or a URL) as a double-click would.
    fn open(&self, target: &str) -> Result<(), ExecError>;
    /// `keys` as validated: modifiers, then the key (Action types, `hotkey`).
    fn hotkey(&self, keys: &[String]) -> Result<(), ExecError>;
    /// One media key press.
    fn media(&self, key: MediaKey) -> Result<(), ExecError>;
    /// Types `text` as Unicode key events, `\n` as Return.
    fn type_text(&self, text: &str) -> Result<(), ExecError>;
    /// The session is locked, or another user has the console, now. Sampled at every run event.
    fn session_locked(&self) -> bool;
}

/// The output kept of a command (for `deck.test` `log`).
pub const OUTPUT_MAX: usize = 4096;
/// The detail of an operation this computer cannot do.
pub const NOT_SUPPORTED: &str = "not supported on this computer";
/// The detail of a key operation without the Accessibility permission (macOS).
pub const NEEDS_ACCESSIBILITY: &str = "needs Accessibility permission";

/// The user's home directory (`command`'s default `cwd`).
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let v = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let v = std::env::var_os("HOME");
    v.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The process for `spec`, not started: `program` with exactly `args`, `cwd` (default the home
/// directory), the service's environment plus `env`, stdin empty. On Unix it gets its own process
/// group, so a signal to the service's group (Ctrl-C in a terminal) does not reach it.
pub fn build_command(spec: &CommandSpec) -> Command {
    let mut c = Command::new(&spec.program);
    c.args(&spec.args);
    if let Some(dir) = spec.cwd.clone().or_else(home_dir) {
        c.current_dir(dir);
    }
    for (k, v) in &spec.env {
        c.env(k, v);
    }
    c.stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// argv of a built command (tests).
pub fn argv(c: &Command) -> Vec<OsString> {
    std::iter::once(c.get_program().to_owned())
        .chain(c.get_args().map(|a| a.to_owned()))
        .collect()
}

/// The detail of a failed start.
pub fn spawn_error(e: &std::io::Error, program: &Path) -> ExecError {
    use std::io::ErrorKind;
    let batch = program
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case("bat") || x.eq_ignore_ascii_case("cmd"));
    ExecError(match e.kind() {
        ErrorKind::NotFound => "program not found".into(),
        ErrorKind::PermissionDenied => "program not executable".into(),
        // Rust std refuses arguments it cannot pass to a .bat / .cmd file safely (Windows)
        ErrorKind::InvalidInput if cfg!(windows) && batch => {
            "argument cannot be passed safely".into()
        }
        _ => e.to_string(),
    })
}

fn process_end(s: ExitStatus) -> ProcessEnd {
    if let Some(code) = s.code() {
        return ProcessEnd::Exited(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = s.signal() {
            return ProcessEnd::Signalled(sig);
        }
    }
    ProcessEnd::Exited(-1)
}

/// The last [`OUTPUT_MAX`] bytes of a stream.
#[derive(Debug, Default)]
struct Tail(Vec<u8>);

impl Tail {
    fn push(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
        if self.0.len() > OUTPUT_MAX {
            let cut = self.0.len() - OUTPUT_MAX;
            self.0.drain(..cut);
        }
    }
}

/// How long, after the process exited, its output is still awaited (a child it left behind may keep
/// the pipe open; the run ends with the process regardless).
const OUTPUT_GRACE: Duration = Duration::from_millis(200);

/// Starts `spec` with stdout and stderr into one pipe. Two threads per run: one drains the pipe
/// (keeping the tail, until every writer closed it), one waits for the process; the future resolves
/// when the process exits. Neither thread is stopped when the future is dropped.
pub fn spawn_command(spec: CommandSpec) -> BoxFuture<'static, Result<Finished, ExecError>> {
    let started = (|| {
        let (mut reader, writer) =
            std::io::pipe().map_err(|e| ExecError(format!("cannot run the program: {e}")))?;
        let mut cmd = build_command(&spec);
        let w2 = writer
            .try_clone()
            .map_err(|e| ExecError(format!("cannot run the program: {e}")))?;
        cmd.stdout(w2).stderr(writer);
        let child = cmd.spawn().map_err(|e| spawn_error(&e, &spec.program));
        // The command holds our copies of the pipe's write end: drop it so the drain sees the end.
        drop(cmd);
        let child = child?;
        let tail = Arc::new(Mutex::new(Tail::default()));
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let t = tail.clone();
        std::thread::Builder::new()
            .name("m80d-deck-output".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => t.lock().unwrap_or_else(|e| e.into_inner()).push(&buf[..n]),
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                let _ = done_tx.send(());
            })
            .map_err(|e| ExecError(format!("cannot run the program: {e}")))?;
        Ok::<_, ExecError>((child, tail, done_rx))
    })();
    let (mut child, tail, done_rx) = match started {
        Ok(v) => v,
        Err(e) => return Box::pin(std::future::ready(Err(e))),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    let waiter = std::thread::Builder::new()
        .name("m80d-deck-run".into())
        .spawn(move || {
            let r = child.wait();
            let _ = done_rx.recv_timeout(OUTPUT_GRACE);
            let output = std::mem::take(&mut tail.lock().unwrap_or_else(|e| e.into_inner()).0);
            let _ = tx.send(match r {
                Ok(s) => Ok(Finished {
                    end: process_end(s),
                    output,
                }),
                Err(e) => Err(ExecError(e.to_string())),
            });
        });
    if let Err(e) = waiter {
        return Box::pin(std::future::ready(Err(ExecError(format!(
            "cannot wait for the program: {e}"
        )))));
    }
    Box::pin(async move {
        rx.await
            .unwrap_or_else(|_| Err(ExecError("the program's end was not seen".into())))
    })
}

/// The process `open` runs on macOS and other Unix systems (not Windows): the system's opener with
/// `target` as its only argument, executed directly.
#[cfg_attr(windows, allow(dead_code))]
pub fn open_command(target: &str) -> Command {
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut c = Command::new(opener);
    c.arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// The detail of a failed `open`.
pub fn cannot_open(target: &str) -> ExecError {
    ExecError(format!("cannot open {target}"))
}

/// Runs [`open_command`] and waits for the opener (it returns once the OS took the request).
#[cfg(not(windows))]
fn open_with_opener(target: &str) -> Result<(), ExecError> {
    match open_command(target).status() {
        Ok(s) if s.success() => Ok(()),
        _ => Err(cannot_open(target)),
    }
}

/// The real executor of this OS.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemExecutor;

impl Executor for SystemExecutor {
    fn command(&self, cmd: CommandSpec) -> BoxFuture<'static, Result<Finished, ExecError>> {
        spawn_command(cmd)
    }

    #[cfg(not(windows))]
    fn open(&self, target: &str) -> Result<(), ExecError> {
        open_with_opener(target)
    }

    #[cfg(windows)]
    fn open(&self, target: &str) -> Result<(), ExecError> {
        windows::open(target)
    }

    fn hotkey(&self, keys: &[String]) -> Result<(), ExecError> {
        let h = keys::parse(keys).ok_or_else(|| ExecError(NOT_SUPPORTED.into()))?;
        #[cfg(target_os = "macos")]
        return macos::hotkey(&h);
        #[cfg(windows)]
        return windows::hotkey(&h);
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = h;
            Err(ExecError(NOT_SUPPORTED.into()))
        }
    }

    fn media(&self, key: MediaKey) -> Result<(), ExecError> {
        #[cfg(target_os = "macos")]
        return macos::media(key);
        #[cfg(windows)]
        return windows::media(key);
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = key;
            Err(ExecError(NOT_SUPPORTED.into()))
        }
    }

    fn type_text(&self, text: &str) -> Result<(), ExecError> {
        #[cfg(target_os = "macos")]
        return macos::type_text(text);
        #[cfg(windows)]
        return windows::type_text(text);
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = text;
            Err(ExecError(NOT_SUPPORTED.into()))
        }
    }

    fn session_locked(&self) -> bool {
        #[cfg(target_os = "macos")]
        return crate::features::power::idle::macos::session_locked();
        #[cfg(windows)]
        return windows::session_locked();
        #[cfg(not(any(target_os = "macos", windows)))]
        false
    }
}

// ------------------------------------------------------------------------------------------
// the recorder

/// `[deck] executor = "record"` (cross-stack suite): runs nothing; appends one JSON line per call
/// to `record_file` (`{"t_ms", "op": "command" | "open" | "hotkey" | "media" | "text", …the call's
/// arguments}`; a command's line also has its `argv`). Every call succeeds at once, except a
/// `command` whose program's file name is `false` (exit code 1). `session_locked()` is true while
/// the file `<record_file>.locked` exists.
#[derive(Debug)]
pub struct RecordExecutor {
    file: PathBuf,
    lock: Mutex<()>,
}

impl RecordExecutor {
    /// A recorder appending to `file`.
    pub fn new(file: impl Into<PathBuf>) -> RecordExecutor {
        RecordExecutor {
            file: file.into(),
            lock: Mutex::new(()),
        }
    }

    /// The marker file of a locked session.
    pub fn locked_marker(&self) -> PathBuf {
        let mut s = self.file.as_os_str().to_owned();
        s.push(".locked");
        PathBuf::from(s)
    }

    fn record(&self, op: &str, args: Value) {
        let mut line = json!({"t_ms": crate::features::profile::engine::wall_ms(), "op": op});
        if let (Some(l), Value::Object(a)) = (line.as_object_mut(), args) {
            l.extend(a);
        }
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let r = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = r {
            tracing::warn!(file = %self.file.display(), error = %e, "deck: the record file could not be written");
        }
    }
}

impl Executor for RecordExecutor {
    fn command(&self, cmd: CommandSpec) -> BoxFuture<'static, Result<Finished, ExecError>> {
        let argv: Vec<String> = std::iter::once(cmd.program.display().to_string())
            .chain(cmd.args.iter().cloned())
            .collect();
        let env: serde_json::Map<String, Value> = cmd
            .env
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        self.record(
            "command",
            json!({
                "program": cmd.program.display().to_string(),
                "args": cmd.args,
                "argv": argv,
                "cwd": cmd.cwd.as_ref().map(|c| c.display().to_string()),
                "env": env,
            }),
        );
        let code = if cmd.program.file_name().is_some_and(|n| n == "false") {
            1
        } else {
            0
        };
        Box::pin(std::future::ready(Ok(Finished {
            end: ProcessEnd::Exited(code),
            output: Vec::new(),
        })))
    }

    fn open(&self, target: &str) -> Result<(), ExecError> {
        self.record("open", json!({ "target": target }));
        Ok(())
    }

    fn hotkey(&self, keys: &[String]) -> Result<(), ExecError> {
        self.record("hotkey", json!({ "keys": keys }));
        Ok(())
    }

    fn media(&self, key: MediaKey) -> Result<(), ExecError> {
        self.record("media", json!({ "key": key.name() }));
        Ok(())
    }

    fn type_text(&self, text: &str) -> Result<(), ExecError> {
        self.record("text", json!({ "text": text }));
        Ok(())
    }

    fn session_locked(&self) -> bool {
        self.locked_marker().exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(program: &str, args: &[&str]) -> CommandSpec {
        CommandSpec {
            program: program.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: None,
            env: vec![],
        }
    }

    /// The command built for `command`: argv exactly, no shell, cwd and env as given. Built, never
    /// started.
    #[test]
    fn command_argv_is_the_program_and_its_arguments_exactly() {
        let s = CommandSpec {
            cwd: Some("/tmp/somewhere".into()),
            env: vec![("DECK_X".into(), "1 2".into())],
            ..spec(
                "/usr/bin/open",
                &["-a", "Terminal", "$HOME", "*.txt", "a b; rm -rf /", "~"],
            )
        };
        let c = build_command(&s);
        assert_eq!(
            argv(&c),
            [
                "/usr/bin/open",
                "-a",
                "Terminal",
                "$HOME",
                "*.txt",
                "a b; rm -rf /",
                "~"
            ]
            .map(OsString::from),
            "nothing expanded, globbed or split"
        );
        assert_eq!(c.get_current_dir(), Some(Path::new("/tmp/somewhere")));
        let envs: Vec<_> = c.get_envs().collect();
        assert_eq!(envs, [(std::ffi::OsStr::new("DECK_X"), Some(std::ffi::OsStr::new("1 2")))]);
        // default working directory: the home directory
        let c = build_command(&spec("/bin/x", &[]));
        assert_eq!(c.get_current_dir().map(Path::to_path_buf), home_dir());
    }

    #[test]
    fn open_runs_the_opener_with_the_target_as_its_only_argument() {
        let c = open_command("https://studio.example/a b?c=$d");
        let want_opener = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        assert_eq!(
            argv(&c),
            [want_opener, "https://studio.example/a b?c=$d"].map(OsString::from)
        );
        assert_eq!(cannot_open("/x").0, "cannot open /x");
    }

    /// No code path builds a shell command line: none of the executor sources (or the runner)
    /// starts a shell or a command interpreter. The patterns are assembled here so that this test
    /// does not find itself.
    #[test]
    fn no_code_path_builds_a_shell_command_line() {
        let sources = [
            ("exec/mod.rs", include_str!("mod.rs")),
            ("exec/fake.rs", include_str!("fake.rs")),
            ("exec/keys.rs", include_str!("keys.rs")),
            ("exec/macos.rs", include_str!("macos.rs")),
            ("exec/windows.rs", include_str!("windows.rs")),
            ("run.rs", include_str!("../run.rs")),
            ("core.rs", include_str!("../core.rs")),
            ("mod.rs", include_str!("../mod.rs")),
            ("validate.rs", include_str!("../validate.rs")),
        ];
        let q = '"';
        let forbidden = [
            format!("{q}{}{q}", ["s", "h"].concat()),
            format!("{q}/bin/{}", ["s", "h"].concat()),
            format!("{q}{}", ["ba", "sh"].concat()),
            format!("{q}{}", ["z", "sh"].concat()),
            format!("new({q}{}", ["cm", "d"].concat()),
            format!("{q}{}.exe", ["cm", "d"].concat()),
            format!("{q}{}", ["power", "shell"].concat()),
            format!("{q}{}", ["pw", "sh"].concat()),
            format!("{q}-{}{q}", "c"),
            format!("{q}/{}{q}", "c"),
            format!("{q}{}", ["osa", "script"].concat()),
        ];
        for (name, src) in sources {
            // only the code before this file's tests
            let code = src.split("#[cfg(test)]").next().unwrap();
            for f in &forbidden {
                assert!(
                    !code.to_lowercase().contains(&f.to_lowercase()),
                    "{name} contains {f}"
                );
            }
        }
    }

    #[test]
    fn start_errors_have_the_contracts_details() {
        let nf = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(spawn_error(&nf, Path::new("/x")).0, "program not found");
        let pd = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(spawn_error(&pd, Path::new("/x")).0, "program not executable");
        let other = std::io::Error::other("Exec format error");
        assert_eq!(spawn_error(&other, Path::new("/x")).0, "Exec format error");
    }

    #[test]
    fn media_key_names() {
        for k in MediaKey::ALL {
            assert_eq!(MediaKey::parse(k.name()), Some(k));
        }
        assert_eq!(MediaKey::parse("louder"), None);
    }

    /// The recorder writes the documented lines and honours `<record_file>.locked`. Runs nothing.
    #[tokio::test]
    async fn the_recorder_writes_one_line_per_call_and_honours_the_lock_file() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("record.jsonl");
        let r = RecordExecutor::new(&file);
        assert!(!r.session_locked());
        let ok = r
            .command(CommandSpec {
                cwd: Some(d.path().into()),
                env: vec![("A".into(), "b".into())],
                ..spec("/usr/bin/open", &["-a", "Terminal"])
            })
            .await
            .unwrap();
        assert_eq!(ok.end, ProcessEnd::Exited(0));
        let f = r.command(spec("/usr/bin/false", &[])).await.unwrap();
        assert_eq!(f.end, ProcessEnd::Exited(1), "a program named false fails");
        r.open("https://studio.example").unwrap();
        r.hotkey(&["meta".into(), "q".into()]).unwrap();
        r.media(MediaKey::PlayPause).unwrap();
        r.type_text("Best,\nSam").unwrap();
        let lines: Vec<Value> = std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 6);
        assert!(lines.iter().all(|l| l["t_ms"].as_u64().unwrap() > 0));
        assert_eq!(lines[0]["op"], "command");
        assert_eq!(lines[0]["argv"], json!(["/usr/bin/open", "-a", "Terminal"]));
        assert_eq!(lines[0]["program"], "/usr/bin/open");
        assert_eq!(lines[0]["args"], json!(["-a", "Terminal"]));
        assert_eq!(lines[0]["env"], json!({"A": "b"}));
        assert_eq!(lines[1]["cwd"], Value::Null);
        assert_eq!(lines[2], json!({"t_ms": lines[2]["t_ms"], "op": "open", "target": "https://studio.example"}));
        assert_eq!(lines[3]["keys"], json!(["meta", "q"]));
        assert_eq!(lines[4]["key"], "play_pause");
        assert_eq!(lines[5]["text"], "Best,\nSam");
        std::fs::write(r.locked_marker(), b"").unwrap();
        assert_eq!(r.locked_marker(), d.path().join("record.jsonl.locked"));
        assert!(r.session_locked());
        std::fs::remove_file(r.locked_marker()).unwrap();
        assert!(!r.session_locked());
    }

    /// The only real processes the deck tests start: `/usr/bin/true`, `/usr/bin/false` and a script
    /// the test writes into its own temporary directory. They change nothing on the computer.
    #[cfg(unix)]
    #[tokio::test]
    async fn real_processes_end_with_their_code_and_output() {
        let t = spawn_command(spec("/usr/bin/true", &[])).await.unwrap();
        assert_eq!(t.end, ProcessEnd::Exited(0));
        let f = spawn_command(spec("/usr/bin/false", &[])).await.unwrap();
        assert_eq!(f.end, ProcessEnd::Exited(1));
        let d = tempfile::tempdir().unwrap();
        let script = d.path().join("say.sh");
        // the script's own interpreter line; the service runs the file, not a shell command line
        std::fs::write(
            &script,
            "#!/bin/sh\necho \"out:$1\"\necho \"err:$DECK_T\" >&2\necho \"path:$PATH\"\npwd\nexit 3\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let r = spawn_command(CommandSpec {
            program: script.clone(),
            args: vec!["a b $HOME".into()],
            cwd: Some(d.path().into()),
            env: vec![("DECK_T".into(), "v".into())],
        })
        .await
        .unwrap();
        assert_eq!(r.end, ProcessEnd::Exited(3));
        let out = String::from_utf8_lossy(&r.output);
        assert!(out.contains("out:a b $HOME"), "{out}");
        assert!(out.contains("err:v"), "{out}");
        assert!(
            out.contains("path:/"),
            "the service's environment is kept: {out}"
        );
        let dir = std::fs::canonicalize(d.path()).unwrap();
        assert!(out.contains(dir.to_str().unwrap()) || out.contains(d.path().to_str().unwrap()), "{out}");
        // a long output keeps its last 4096 bytes
        let big = d.path().join("big.sh");
        std::fs::write(&big, "#!/bin/sh\ni=0\nwhile [ $i -lt 2000 ]; do echo line$i; i=$((i+1)); done\n").unwrap();
        std::fs::set_permissions(&big, std::fs::Permissions::from_mode(0o755)).unwrap();
        let r = spawn_command(spec(big.to_str().unwrap(), &[])).await.unwrap();
        assert_eq!(r.output.len(), OUTPUT_MAX);
        assert!(String::from_utf8_lossy(&r.output).ends_with("line1999\n"));
        // start errors
        let nf = spawn_command(spec(d.path().join("missing").to_str().unwrap(), &[]))
            .await
            .unwrap_err();
        assert_eq!(nf.0, "program not found");
        let plain = d.path().join("plain.txt");
        std::fs::write(&plain, "x").unwrap();
        let ne = spawn_command(spec(plain.to_str().unwrap(), &[])).await.unwrap_err();
        assert_eq!(ne.0, "program not executable");
    }
}
