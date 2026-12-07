//! [`FakeExecutor`]: the executor every service test runs actions with. It records every call and
//! answers from a script; it starts no process and posts no event.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::{CommandSpec, ExecError, Executor, Finished, MediaKey, ProcessEnd};
use crate::feature::BoxFuture;

/// One call the fake received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// `command`.
    Command(CommandSpec),
    /// `open`.
    Open(String),
    /// `hotkey`.
    Hotkey(Vec<String>),
    /// `media`.
    Media(MediaKey),
    /// `type_text`.
    Text(String),
}

impl Call {
    /// A command's argv (program, then its arguments); None for other calls.
    pub fn argv(&self) -> Option<Vec<String>> {
        match self {
            Call::Command(c) => Some(
                std::iter::once(c.program.display().to_string())
                    .chain(c.args.iter().cloned())
                    .collect(),
            ),
            _ => None,
        }
    }
}

/// How a scripted command ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The process end, or a start error's detail.
    pub end: Result<ProcessEnd, String>,
    /// Its output.
    pub output: Vec<u8>,
    /// How long it runs (Tokio clock: virtual in paused-time tests).
    pub delay: Duration,
}

impl Script {
    /// Exits with `code` at once.
    pub fn exit(code: i32) -> Script {
        Script {
            end: Ok(ProcessEnd::Exited(code)),
            output: Vec::new(),
            delay: Duration::ZERO,
        }
    }

    /// Fails to start with `detail`.
    pub fn error(detail: &str) -> Script {
        Script {
            end: Err(detail.into()),
            output: Vec::new(),
            delay: Duration::ZERO,
        }
    }

    /// The same, running for `d` first.
    pub fn after(mut self, d: Duration) -> Script {
        self.delay = d;
        self
    }

    /// The same, printing `out`.
    pub fn printing(mut self, out: &[u8]) -> Script {
        self.output = out.to_vec();
        self
    }
}

#[derive(Debug, Default)]
struct State {
    calls: Vec<Call>,
    locked: bool,
    lock_samples: u64,
    scripts: BTreeMap<PathBuf, Script>,
    open: Option<String>,
    keys: Option<String>,
}

/// Records every call, answers from scripts (by program; default: exit 0 at once), a `locked`
/// switch, and scripted failures for `open` and the key operations. Clones share their state, so a
/// test keeps one and gives another to the service.
#[derive(Debug, Default, Clone)]
pub struct FakeExecutor {
    s: Arc<Mutex<State>>,
}

impl FakeExecutor {
    /// A fake: unlocked, every call succeeds.
    pub fn new() -> FakeExecutor {
        FakeExecutor::default()
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<Call> {
        self.st().calls.clone()
    }

    /// Forgets the calls so far.
    pub fn clear(&self) {
        self.st().calls.clear();
    }

    /// Sets the `locked` switch.
    pub fn set_locked(&self, on: bool) {
        self.st().locked = on;
    }

    /// How often `session_locked()` was sampled.
    pub fn lock_samples(&self) -> u64 {
        self.st().lock_samples
    }

    /// How a command of `program` ends from now on.
    pub fn script(&self, program: &str, s: Script) {
        self.st().scripts.insert(PathBuf::from(program), s);
    }

    /// `open` fails with `detail` (None: succeeds).
    pub fn fail_open(&self, detail: Option<&str>) {
        self.st().open = detail.map(str::to_owned);
    }

    /// `hotkey`, `media` and `type_text` fail with `detail` (None: succeed).
    pub fn fail_keys(&self, detail: Option<&str>) {
        self.st().keys = detail.map(str::to_owned);
    }

    fn keys(&self, call: Call) -> Result<(), ExecError> {
        let mut s = self.st();
        s.calls.push(call);
        match &s.keys {
            Some(d) => Err(ExecError(d.clone())),
            None => Ok(()),
        }
    }
}

impl Executor for FakeExecutor {
    fn command(&self, cmd: CommandSpec) -> BoxFuture<'static, Result<Finished, ExecError>> {
        let script = {
            let mut s = self.st();
            s.calls.push(Call::Command(cmd.clone()));
            s.scripts
                .get(&cmd.program)
                .cloned()
                .unwrap_or_else(|| Script::exit(0))
        };
        Box::pin(async move {
            if !script.delay.is_zero() {
                tokio::time::sleep(script.delay).await;
            }
            match script.end {
                Ok(end) => Ok(Finished {
                    end,
                    output: script.output,
                }),
                Err(d) => Err(ExecError(d)),
            }
        })
    }

    fn open(&self, target: &str) -> Result<(), ExecError> {
        let mut s = self.st();
        s.calls.push(Call::Open(target.into()));
        match &s.open {
            Some(d) => Err(ExecError(d.clone())),
            None => Ok(()),
        }
    }

    fn hotkey(&self, keys: &[String]) -> Result<(), ExecError> {
        self.keys(Call::Hotkey(keys.to_vec()))
    }

    fn media(&self, key: MediaKey) -> Result<(), ExecError> {
        self.keys(Call::Media(key))
    }

    fn type_text(&self, text: &str) -> Result<(), ExecError> {
        self.keys(Call::Text(text.into()))
    }

    fn session_locked(&self) -> bool {
        let mut s = self.st();
        s.lock_samples += 1;
        s.locked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn the_fake_records_and_follows_its_script() {
        let f = FakeExecutor::new();
        let g = f.clone();
        f.script(
            "/bin/slow",
            Script::exit(2)
                .after(Duration::from_secs(3))
                .printing(b"hi"),
        );
        let t0 = tokio::time::Instant::now();
        let r = g
            .command(CommandSpec {
                program: "/bin/slow".into(),
                args: vec!["a".into()],
                cwd: None,
                env: vec![],
            })
            .await
            .unwrap();
        assert_eq!(t0.elapsed(), Duration::from_secs(3));
        assert_eq!((r.end, r.output), (ProcessEnd::Exited(2), b"hi".to_vec()));
        f.fail_open(Some("cannot open x"));
        assert_eq!(g.open("x").unwrap_err().0, "cannot open x");
        g.set_locked(true);
        assert!(f.session_locked());
        assert_eq!(f.lock_samples(), 1);
        assert_eq!(f.calls()[0].argv().unwrap(), ["/bin/slow", "a"]);
        assert_eq!(f.calls()[1], Call::Open("x".into()));
    }
}
