//! The macOS source (`docs/contracts/media/README.md` "macOS"): three tiers, each still useful when
//! the one above fails.
//!
//! 1. **Read helper** (`full`): `/usr/bin/perl` loads `np_helper.dylib` (crate `m80-np-helper`),
//!    which writes one JSON line per visible change ([`super::helper`]).
//! 2. **Presence + transport** (`transport`): m80d asks MediaRemote which app owns now playing, and
//!    sends commands itself (`macos_sys`), never through the helper.
//! 3. **Absent** (`unavailable`, `no_media_remote`): MediaRemote or its command symbol is missing.
//!
//! The fallback logic is [`Machine`], a state machine with no threads and no clock of its own: it is
//! driven by the helper's lines, its exit and timer ticks, with the spawner and the presence query
//! injected, so it is unit-tested on every OS. [`run`] drives it on the source's own thread;
//! `MacSource` (macOS only) wires it to perl and MediaRemote.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::{Command as Proc, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::helper::{Line, Translator};
use super::source::{reason, wall_ms, Capability, NowPlaying, SourceEvent};

/// The perl program that loads the helper: the dylib path is `$ARGV[0]`; it calls the exported
/// `m80np_xs`, which never returns.
pub const LOADER: &str = r#"use DynaLoader; my $l = DynaLoader::dl_load_file($ARGV[0], 0) or die DynaLoader::dl_error(); my $s = DynaLoader::dl_find_symbol($l, "m80np_xs") or die "m80np_xs missing"; &{DynaLoader::dl_install_xsub("main::m80np", $s)}();"#;

/// The helper's host.
pub const PERL: &str = "/usr/bin/perl";

/// The helper's command: exactly `/usr/bin/perl -e <LOADER> <dylib>`, every variable of `env_names`
/// whose name starts with `PERL` removed (the user's Perl configuration must not inject code), stdin
/// a pipe (held open: the helper exits on EOF), stdout a pipe, stderr discarded, working directory
/// `/`.
pub fn helper_command(dylib: &Path, env_names: impl IntoIterator<Item = OsString>) -> Proc {
    let mut c = Proc::new(PERL);
    c.arg("-e").arg(LOADER).arg(dylib);
    for name in env_names {
        if name.to_string_lossy().starts_with("PERL") {
            c.env_remove(name);
        }
    }
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .current_dir("/");
    c
}

/// The fallback timings (study §8, the prototype's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timings {
    /// Presence is polled this often in tier 2.
    pub presence_every: Duration,
    /// A `none` from the helper is checked against presence this long after it...
    pub denial_after: Duration,
    /// ...and then this often while nothing plays.
    pub idle_recheck: Duration,
    /// After a failed start or a denial the helper is tried again this long later.
    pub retry_after: Duration,
    /// The first restart delay after the helper exited...
    pub backoff_first: Duration,
    /// ...doubling up to this.
    pub backoff_max: Duration,
    /// A run this long (or one that delivered a state) resets the delay.
    pub good_run: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Timings {
            presence_every: Duration::from_secs(2),
            denial_after: Duration::from_secs(6),
            idle_recheck: Duration::from_secs(60),
            retry_after: Duration::from_secs(600),
            backoff_first: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            good_run: Duration::from_secs(60),
        }
    }
}

/// A running helper process.
pub trait HelperChild: Send {
    /// Its generation (the [`Spawner`] numbers the processes it starts); lines and exits are
    /// reported with it.
    fn gen(&self) -> u64;
    /// Kills and reaps it (harmless when it has exited).
    fn kill(&mut self);
}

/// Starts the helper.
pub trait Spawner: Send {
    /// Starts one helper process.
    fn spawn(&mut self) -> io::Result<Box<dyn HelperChild>>;
}

/// MediaRemote as m80d itself may use it (tier 2 and 3).
pub trait Presence: Send + Sync {
    /// MediaRemote and its command symbol are there.
    fn available(&self) -> bool;
    /// The bundle id of the app that owns now playing.
    fn app(&self) -> Option<String>;
}

enum Tier {
    /// Not started, or stopped.
    Idle,
    /// The helper runs (or was just spawned).
    Helper {
        child: Box<dyn HelperChild>,
        started: Instant,
        hello: bool,
        delivered: bool,
        /// When to check a `none` against presence.
        check_at: Option<Instant>,
    },
    /// Presence and transport; the helper is tried again at `retry_at` (None: never, `helper_off`).
    Fallback {
        retry_at: Option<Instant>,
        poll_at: Instant,
    },
    /// MediaRemote is missing.
    Absent,
}

/// The macOS source's fallback logic (README "Fallback, automatic and re-evaluated at run time").
pub struct Machine {
    spawner: Box<dyn Spawner>,
    presence: Box<dyn Presence>,
    t: Timings,
    helper_on: bool,
    tier: Tier,
    backoff: Duration,
    translator: Translator,
    last_now: Option<Option<NowPlaying>>,
    last_cap: Option<Capability>,
    out: Vec<SourceEvent>,
}

impl std::fmt::Debug for Machine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Machine")
            .field("helper_on", &self.helper_on)
            .field("backoff", &self.backoff)
            .finish()
    }
}

impl Machine {
    /// A machine; `helper_on` is `[media] helper = "auto"`.
    pub fn new(
        spawner: Box<dyn Spawner>,
        presence: Box<dyn Presence>,
        t: Timings,
        helper_on: bool,
    ) -> Machine {
        Machine {
            spawner,
            presence,
            backoff: t.backoff_first,
            t,
            helper_on,
            tier: Tier::Idle,
            translator: Translator::default(),
            last_now: None,
            last_cap: None,
            out: Vec::new(),
        }
    }

    /// The events produced since the last call.
    pub fn drain(&mut self) -> Vec<SourceEvent> {
        std::mem::take(&mut self.out)
    }

    fn capability(&mut self, c: Capability) {
        if self.last_cap.as_ref() != Some(&c) {
            tracing::info!(level = c.level.as_str(), reason = ?c.reason, "media: macOS source capability");
            self.last_cap = Some(c.clone());
            self.out.push(SourceEvent::Capability(c));
        }
    }

    fn changed(&mut self, np: Option<NowPlaying>) {
        if self.last_now.as_ref() != Some(&np) {
            self.last_now = Some(np.clone());
            self.out.push(SourceEvent::Changed(np));
        }
    }

    fn poll_presence(&mut self) {
        let np = self.presence.app().map(NowPlaying::presence);
        self.changed(np);
    }

    /// Starts: tier 3 without MediaRemote, tier 2 with `helper = "off"`, else the helper.
    pub fn start(&mut self, now: Instant) {
        self.backoff = self.t.backoff_first;
        if !self.presence.available() {
            self.tier = Tier::Absent;
            self.capability(Capability::unavailable(reason::NO_MEDIA_REMOTE));
            self.changed(None);
            return;
        }
        if !self.helper_on {
            self.fall_back(now, reason::HELPER_OFF, None);
            return;
        }
        self.spawn(now);
    }

    fn spawn(&mut self, now: Instant) {
        match self.spawner.spawn() {
            Ok(child) => {
                tracing::debug!(gen = child.gen(), "media: read helper spawned");
                self.tier = Tier::Helper {
                    child,
                    started: now,
                    hello: false,
                    delivered: false,
                    check_at: None,
                };
            }
            Err(e) => {
                tracing::warn!(error = %e, "media: the read helper could not be started");
                self.fall_back(now, reason::HELPER_FAILED, Some(now + self.t.retry_after));
            }
        }
    }

    fn kill(&mut self) {
        if let Tier::Helper { child, .. } = &mut self.tier {
            child.kill();
        }
    }

    fn fall_back(&mut self, now: Instant, why: &'static str, retry_at: Option<Instant>) {
        self.kill();
        self.tier = Tier::Fallback {
            retry_at,
            poll_at: now + self.t.presence_every,
        };
        self.capability(Capability::transport(why));
        self.poll_presence();
    }

    fn current_gen(&self) -> Option<u64> {
        match &self.tier {
            Tier::Helper { child, .. } => Some(child.gen()),
            _ => None,
        }
    }

    /// A line from helper `gen` (lines of an earlier process are ignored); `wall` is the service's
    /// wall clock in Unix ms.
    pub fn line(&mut self, now: Instant, wall: u64, gen: u64, line: &str) {
        if self.current_gen() != Some(gen) {
            return;
        }
        match self.translator.line(line, wall) {
            Line::Hello { pid } => {
                tracing::debug!(?pid, "media: read helper running");
                if let Tier::Helper { hello, .. } = &mut self.tier {
                    *hello = true;
                }
                self.capability(Capability::full());
            }
            Line::State(np) => {
                if let Tier::Helper {
                    hello,
                    delivered,
                    check_at,
                    ..
                } = &mut self.tier
                {
                    *hello = true;
                    *delivered = true;
                    *check_at = None;
                }
                self.capability(Capability::full());
                self.changed(Some(np));
            }
            Line::None => {
                if let Tier::Helper { check_at, .. } = &mut self.tier {
                    check_at.get_or_insert(now + self.t.denial_after);
                }
                self.changed(None);
            }
            Line::Error(e) => tracing::warn!(error = %e, "media: read helper error"),
            Line::Ignored => {}
        }
    }

    /// Helper `gen` exited (its stdout closed).
    pub fn exited(&mut self, now: Instant, gen: u64) {
        if self.current_gen() != Some(gen) {
            return;
        }
        let Tier::Helper {
            started,
            hello,
            delivered,
            ..
        } = &self.tier
        else {
            return;
        };
        let (started, hello, delivered) = (*started, *hello, *delivered);
        if !hello {
            // exited at once (perl refused the library): tried again every 10 minutes
            tracing::warn!("media: the read helper exited at once");
            self.fall_back(now, reason::HELPER_FAILED, Some(now + self.t.retry_after));
            return;
        }
        if delivered || now.saturating_duration_since(started) >= self.t.good_run {
            self.backoff = self.t.backoff_first;
        }
        let wait = self.backoff;
        self.backoff = (self.backoff * 2).min(self.t.backoff_max);
        tracing::info!(restart_in_s = wait.as_secs(), "media: the read helper exited");
        self.fall_back(now, reason::HELPER_FAILED, Some(now + wait));
    }

    /// Timers: the denial check, the retry, the presence poll.
    pub fn tick(&mut self, now: Instant) {
        enum Due {
            Check,
            Retry,
            Poll,
            Nothing,
        }
        let due = match &self.tier {
            Tier::Helper {
                check_at: Some(at), ..
            } if *at <= now => Due::Check,
            Tier::Fallback {
                retry_at: Some(r), ..
            } if *r <= now => Due::Retry,
            Tier::Fallback { poll_at, .. } if *poll_at <= now => Due::Poll,
            _ => Due::Nothing,
        };
        match due {
            Due::Check => {
                if self.presence.app().is_some() {
                    // the helper sees nothing while an app owns now playing: refused
                    tracing::warn!("media: macOS refused the read helper; transport only");
                    self.fall_back(now, reason::HELPER_DENIED, Some(now + self.t.retry_after));
                } else if let Tier::Helper { check_at, .. } = &mut self.tier {
                    *check_at = Some(now + self.t.idle_recheck);
                }
            }
            Due::Retry => self.spawn(now),
            Due::Poll => {
                if let Tier::Fallback { poll_at, .. } = &mut self.tier {
                    *poll_at = now + self.t.presence_every;
                }
                self.poll_presence();
            }
            Due::Nothing => {}
        }
    }

    /// When [`tick`](Self::tick) has something to do next (None: only on a line or an exit).
    pub fn next_wake(&self) -> Option<Instant> {
        match &self.tier {
            Tier::Helper { check_at, .. } => *check_at,
            Tier::Fallback { retry_at, poll_at } => {
                Some(retry_at.map_or(*poll_at, |r| r.min(*poll_at)))
            }
            Tier::Idle | Tier::Absent => None,
        }
    }

    /// Stops: the helper is killed.
    pub fn stop(&mut self) {
        self.kill();
        self.tier = Tier::Idle;
    }
}

/// What the source thread waits for.
#[derive(Debug)]
pub enum Msg {
    /// A line from helper `gen`.
    Line(u64, String),
    /// Helper `gen` closed its stdout.
    Exited(u64),
    /// Stop the thread.
    Stop,
}

/// Drives `m` until [`Msg::Stop`] (or the receiver closes): the source thread's loop.
pub fn run(
    mut m: Machine,
    rx: &mpsc::Receiver<Msg>,
    events: &tokio::sync::mpsc::UnboundedSender<SourceEvent>,
) {
    m.start(Instant::now());
    loop {
        for e in m.drain() {
            let _ = events.send(e);
        }
        let msg = match m.next_wake() {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(msg) => Some(msg),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => Some(Msg::Stop),
            },
            None => Some(rx.recv().unwrap_or(Msg::Stop)),
        };
        let now = Instant::now();
        match msg {
            Some(Msg::Line(gen, line)) => m.line(now, wall_ms(), gen, &line),
            Some(Msg::Exited(gen)) => m.exited(now, gen),
            Some(Msg::Stop) => break,
            None => m.tick(now),
        }
    }
    m.stop();
}

#[cfg(target_os = "macos")]
pub use sys_source::MacSource;

#[cfg(target_os = "macos")]
mod sys_source {
    use std::io::{BufRead, BufReader};
    use std::path::PathBuf;
    use std::process::Child;
    use std::sync::{mpsc, Mutex};
    use std::thread::JoinHandle;

    use super::super::macos_sys as sys;
    use super::super::source::{Command, MediaSource, SourceError, SourceEvent};
    use super::{helper_command, run, HelperChild, Machine, Msg, Presence, Spawner, Timings};

    /// MediaRemote, as m80d itself uses it.
    struct SysPresence;

    impl Presence for SysPresence {
        fn available(&self) -> bool {
            sys::available()
        }
        fn app(&self) -> Option<String> {
            sys::now_playing_bundle_id()
        }
    }

    /// perl with the helper; each process's stdout read by a thread of its own.
    struct PerlSpawner {
        dylib: Option<PathBuf>,
        tx: mpsc::Sender<Msg>,
        gen: u64,
    }

    struct PerlChild {
        gen: u64,
        child: Child,
    }

    impl HelperChild for PerlChild {
        fn gen(&self) -> u64 {
            self.gen
        }
        fn kill(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Spawner for PerlSpawner {
        fn spawn(&mut self) -> std::io::Result<Box<dyn HelperChild>> {
            let dylib = self.dylib.clone().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "no helper library")
            })?;
            let mut child = helper_command(&dylib, std::env::vars_os().map(|(k, _)| k)).spawn()?;
            self.gen += 1;
            let gen = self.gen;
            let stdout = child.stdout.take().ok_or_else(|| {
                std::io::Error::other("the helper's stdout is not a pipe")
            })?;
            let tx = self.tx.clone();
            std::thread::Builder::new()
                .name("media-helper-read".into())
                .spawn(move || {
                    for line in BufReader::new(stdout).lines() {
                        let Ok(line) = line else { break };
                        if tx.send(Msg::Line(gen, line)).is_err() {
                            return;
                        }
                    }
                    let _ = tx.send(Msg::Exited(gen));
                })?;
            Ok(Box::new(PerlChild { gen, child }))
        }
    }

    struct Running {
        tx: mpsc::Sender<Msg>,
        thread: JoinHandle<()>,
    }

    /// The macOS source: the read helper (written to `<data_dir>/np_helper.dylib` at every start,
    /// when it differs) unless `helper_on` is false, presence and commands through MediaRemote.
    pub struct MacSource {
        data_dir: PathBuf,
        helper_on: bool,
        exclude: Vec<String>,
        running: Mutex<Option<Running>>,
    }

    impl std::fmt::Debug for MacSource {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("MacSource")
                .field("data_dir", &self.data_dir)
                .field("helper_on", &self.helper_on)
                .finish()
        }
    }

    impl MacSource {
        /// A source; nothing runs (and nothing is written) before `start`.
        pub fn new(data_dir: PathBuf, helper_on: bool, exclude: Vec<String>) -> MacSource {
            MacSource {
                data_dir,
                helper_on,
                exclude,
                running: Mutex::new(None),
            }
        }
    }

    /// The helper's bytes written to `dir` (None: no helper in this build, or the write failed:
    /// `helper_failed`).
    fn helper_path(dir: &std::path::Path) -> Option<PathBuf> {
        let bytes = m80_np_helper::dylib()?;
        super::super::install_helper(dir, bytes)
            .inspect_err(|e| tracing::warn!(error = %e, "media: the read helper could not be written"))
            .ok()
    }

    impl MediaSource for MacSource {
        fn start(
            &self,
            events: tokio::sync::mpsc::UnboundedSender<SourceEvent>,
        ) -> Result<(), SourceError> {
            self.stop();
            let (tx, rx) = mpsc::channel();
            let (dir, helper_on, tx2) = (self.data_dir.clone(), self.helper_on, tx.clone());
            let thread = std::thread::Builder::new()
                .name("media-macos".into())
                .spawn(move || {
                    let spawner = PerlSpawner {
                        dylib: if helper_on { helper_path(&dir) } else { None },
                        tx: tx2,
                        gen: 0,
                    };
                    let m = Machine::new(
                        Box::new(spawner),
                        Box::new(SysPresence),
                        Timings::default(),
                        helper_on,
                    );
                    run(m, &rx, &events)
                })
                .map_err(|e| SourceError::Refused(e.to_string()))?;
            *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { tx, thread });
            Ok(())
        }

        fn stop(&self) {
            let r = self.running.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(r) = r {
                let _ = r.tx.send(Msg::Stop);
                let _ = r.thread.join();
            }
        }

        /// Checked with presence first: with no now-playing app (or an excluded one's) no command is
        /// sent, since one would launch Music (decision M9).
        fn send(&self, cmd: Command) -> Result<(), SourceError> {
            if !sys::available() {
                return Err(SourceError::Unsupported);
            }
            match sys::now_playing_bundle_id() {
                None => return Err(SourceError::NoSession),
                Some(app) if self.exclude.contains(&app) => return Err(SourceError::NoSession),
                Some(_) => {}
            }
            let code = match cmd {
                Command::PlayPause => sys::MR_TOGGLE,
                Command::Next => sys::MR_NEXT,
                Command::Previous => sys::MR_PREVIOUS,
            };
            match sys::send_command(code) {
                Some(true) => Ok(()),
                Some(false) => Err(SourceError::Refused("refused".into())),
                None => Err(SourceError::Unsupported),
            }
        }
    }

    impl Drop for MacSource {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use crate::features::media::source::Level;

    #[derive(Default)]
    struct World {
        spawns: u32,
        fail_spawn: bool,
        kills: Vec<u64>,
        app: Option<String>,
        available: bool,
        presence_calls: u32,
    }

    type Shared = Arc<Mutex<World>>;

    struct FakeSpawner(Shared);
    struct FakeChild(Shared, u64);
    struct FakePresence(Shared);

    impl HelperChild for FakeChild {
        fn gen(&self) -> u64 {
            self.1
        }
        fn kill(&mut self) {
            self.0.lock().unwrap().kills.push(self.1);
        }
    }

    impl Spawner for FakeSpawner {
        fn spawn(&mut self) -> io::Result<Box<dyn HelperChild>> {
            let mut w = self.0.lock().unwrap();
            if w.fail_spawn {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no perl"));
            }
            w.spawns += 1;
            Ok(Box::new(FakeChild(self.0.clone(), u64::from(w.spawns))))
        }
    }

    impl Presence for FakePresence {
        fn available(&self) -> bool {
            self.0.lock().unwrap().available
        }
        fn app(&self) -> Option<String> {
            let mut w = self.0.lock().unwrap();
            w.presence_calls += 1;
            w.app.clone()
        }
    }

    fn machine(helper_on: bool, f: impl FnOnce(&mut World)) -> (Machine, Shared) {
        let w: Shared = Arc::new(Mutex::new(World {
            available: true,
            ..World::default()
        }));
        f(&mut w.lock().unwrap());
        let m = Machine::new(
            Box::new(FakeSpawner(w.clone())),
            Box::new(FakePresence(w.clone())),
            Timings::default(),
            helper_on,
        );
        (m, w)
    }

    fn caps(ev: &[SourceEvent]) -> Vec<(Level, Option<&'static str>)> {
        ev.iter()
            .filter_map(|e| match e {
                SourceEvent::Capability(c) => Some((c.level, c.reason)),
                SourceEvent::Changed(_) => None,
            })
            .collect()
    }

    const S: fn(u64) -> Duration = Duration::from_secs;
    const HELLO: &str = r#"{"v":1,"type":"hello","pid":7}"#;
    const NONE: &str = r#"{"v":1,"type":"none"}"#;
    const STATE: &str = r#"{"v":1,"type":"state","app":{"bundle_id":"com.apple.Music"},"playing":true,"title":"T"}"#;

    #[test]
    fn spawn_failure_is_transport_helper_failed_and_retried_after_10_minutes() {
        let (mut m, w) = machine(true, |w| {
            w.fail_spawn = true;
            w.app = Some("com.spotify.client".into());
        });
        let t0 = Instant::now();
        m.start(t0);
        let ev = m.drain();
        assert_eq!(caps(&ev), [(Level::Transport, Some(reason::HELPER_FAILED))]);
        assert!(ev.contains(&SourceEvent::Changed(Some(NowPlaying::presence(
            "com.spotify.client"
        )))));
        // tier 2: presence every 2 s
        assert_eq!(m.next_wake(), Some(t0 + S(2)));
        let calls = w.lock().unwrap().presence_calls;
        m.tick(t0 + S(2));
        assert_eq!(w.lock().unwrap().presence_calls, calls + 1);
        // retried after 10 min
        w.lock().unwrap().fail_spawn = false;
        let mut t = t0 + S(2);
        while t < t0 + S(600) {
            t = m.next_wake().unwrap();
            m.tick(t);
        }
        assert_eq!(t, t0 + S(600));
        assert_eq!(w.lock().unwrap().spawns, 1);
        m.line(t, 0, 1, HELLO);
        assert_eq!(caps(&m.drain()), [(Level::Full, None)]);
    }

    #[test]
    fn exiting_at_once_is_helper_failed() {
        let (mut m, w) = machine(true, |_| {});
        let t0 = Instant::now();
        m.start(t0);
        assert_eq!(w.lock().unwrap().spawns, 1);
        m.exited(t0 + Duration::from_millis(50), 1);
        assert_eq!(
            caps(&m.drain()),
            [(Level::Transport, Some(reason::HELPER_FAILED))]
        );
        // tried again after 10 minutes, not before
        let mut t = t0;
        while w.lock().unwrap().spawns == 1 {
            t = m.next_wake().unwrap();
            m.tick(t);
        }
        assert_eq!(t, t0 + Duration::from_millis(50) + S(600));
    }

    #[test]
    fn none_while_presence_names_an_app_for_6_s_is_helper_denied() {
        let (mut m, w) = machine(true, |w| w.app = Some("com.apple.Music".into()));
        let t0 = Instant::now();
        m.start(t0);
        m.line(t0, 0, 1, HELLO);
        m.line(t0, 0, 1, NONE);
        assert_eq!(caps(&m.drain()), [(Level::Full, None)]);
        assert_eq!(m.next_wake(), Some(t0 + S(6)));
        let calls = w.lock().unwrap().presence_calls;
        assert_eq!(calls, 0, "presence is not polled while the helper delivers");
        m.tick(t0 + S(6));
        let ev = m.drain();
        assert_eq!(caps(&ev), [(Level::Transport, Some(reason::HELPER_DENIED))]);
        assert!(ev.contains(&SourceEvent::Changed(Some(NowPlaying::presence(
            "com.apple.Music"
        )))));
        assert_eq!(w.lock().unwrap().kills, [1], "the helper is killed");
        // later lines of the killed helper are ignored
        m.line(t0 + S(7), 0, 1, STATE);
        assert!(caps(&m.drain()).is_empty());
        // tried again after 10 min
        let mut t = t0 + S(6);
        while w.lock().unwrap().spawns == 1 {
            t = m.next_wake().unwrap();
            m.tick(t);
        }
        assert_eq!(t, t0 + S(606));
    }

    #[test]
    fn none_with_nothing_playing_is_rechecked_every_60_s() {
        let (mut m, w) = machine(true, |_| {});
        let t0 = Instant::now();
        m.start(t0);
        m.line(t0, 0, 1, HELLO);
        m.line(t0, 0, 1, NONE);
        m.tick(t0 + S(6));
        assert_eq!(m.next_wake(), Some(t0 + S(66)));
        m.tick(t0 + S(66));
        assert_eq!(m.next_wake(), Some(t0 + S(126)));
        assert_eq!(w.lock().unwrap().presence_calls, 2);
        // a state ends the checks
        m.line(t0 + S(70), 0, 1, STATE);
        assert_eq!(m.next_wake(), None);
        assert!(caps(&m.drain()).iter().all(|c| c.0 == Level::Full));
    }

    #[test]
    fn restarts_back_off_1_2_4_up_to_60_s_and_reset_after_a_good_run() {
        let (mut m, w) = machine(true, |_| {});
        let mut t = Instant::now();
        m.start(t);
        let mut waits = vec![];
        for gen in 1..=8u64 {
            m.line(t, 0, gen, HELLO);
            t += S(1);
            m.exited(t, gen);
            let exited = t;
            while w.lock().unwrap().spawns == gen as u32 {
                t = m.next_wake().unwrap();
                m.tick(t);
            }
            waits.push((t - exited).as_secs());
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
        // a run that delivered a state resets the delay
        m.line(t, 0, 9, STATE);
        t += S(1);
        m.exited(t, 9);
        assert_eq!(m.next_wake(), Some(t + S(1)));
        // as does one that lasted 60 s
        m.tick(t + S(1));
        m.line(t + S(1), 0, 10, HELLO);
        m.exited(t + S(2), 10);
        m.tick(t + S(4));
        m.line(t + S(4), 0, 11, HELLO);
        m.exited(t + S(70), 11);
        assert_eq!(m.next_wake(), Some(t + S(71)));
    }

    #[test]
    fn helper_off_never_spawns() {
        let (mut m, w) = machine(false, |w| w.app = Some("com.spotify.client".into()));
        let t0 = Instant::now();
        m.start(t0);
        assert_eq!(caps(&m.drain()), [(Level::Transport, Some(reason::HELPER_OFF))]);
        let mut t = t0;
        for _ in 0..1000 {
            t = m.next_wake().unwrap();
            m.tick(t);
        }
        assert!(t >= t0 + S(1999));
        assert_eq!(w.lock().unwrap().spawns, 0);
    }

    #[test]
    fn no_media_remote_is_unavailable() {
        let (mut m, w) = machine(true, |w| w.available = false);
        m.start(Instant::now());
        assert_eq!(
            caps(&m.drain()),
            [(Level::Unavailable, Some(reason::NO_MEDIA_REMOTE))]
        );
        assert_eq!(m.next_wake(), None);
        assert_eq!(w.lock().unwrap().spawns, 0);
    }

    #[test]
    fn the_command_is_exactly_perl_e_loader_path_without_perl_variables() {
        let c = helper_command(
            Path::new("/data/media/np_helper.dylib"),
            ["PATH", "PERL5OPT", "PERL5LIB", "PERLLIB", "PERL_MB_OPT", "HOME", "XPERL"]
                .map(OsString::from),
        );
        assert_eq!(c.get_program(), "/usr/bin/perl");
        let args: Vec<_> = c.get_args().collect();
        assert_eq!(
            args,
            ["-e", LOADER, "/data/media/np_helper.dylib"].map(std::ffi::OsStr::new)
        );
        let mut removed: Vec<_> = c
            .get_envs()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        removed.sort();
        assert_eq!(removed, ["PERL5LIB", "PERL5OPT", "PERLLIB", "PERL_MB_OPT"]);
        assert!(c.get_envs().all(|(_, v)| v.is_none()), "nothing is added");
        assert_eq!(c.get_current_dir(), Some(Path::new("/")));
        assert!(LOADER.contains("m80np_xs") && LOADER.contains("$ARGV[0]"));
    }
}
