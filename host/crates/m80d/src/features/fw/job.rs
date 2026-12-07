//! The job (`docs/contracts/fw-update/README.md` "The job", "The route", "Port ownership", "Cancel", "Timeouts"):
//! one per service, an async task that waits on the service's timers (the console's 6 s, the catch's polls, the link)
//! and runs every operation on the keyboard's ROM downloader on the blocking pool through the guard crate's one
//! sequence (`m80_flash::Session`: watchdogs off first, the checks, the previous image, the write of the app slot,
//! the verify, the hard reset). The journal is written and synced at every journal stage before the job goes on —
//! `writing` before the first byte.
//!
//! The link is held (FU-S2) from before the REBOOT (or the "Unplug") until the console is closed after the last
//! command; the service is then the only process that touched the keyboard's ports (P1–P6). The catch drives the guard
//! crate's state machine (`m80_flash::catch::Catch`) on the service's timers, listing the bus and opening the console
//! in one blocking call, so the reset follows the first sight of the console without a hop.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use m80_flash::catch::{Catch, CatchEvent, Ended, Step};
use m80_flash::image::{self, build_id, split_build, CheckedImage};
use m80_flash::ports::{self as fports, PortEntry};
use m80_flash::{
    ChipInfo, DeviceReport, Expect, FlashError, Flasher, Progress, SecurityInfo, Session, Stop,
};
use m80_ipc::api::fw::{
    self as api, FwJob, ImageInfo, JobResult, Outcome, Recovery, Route, RouteChoice, SourceKind,
    Stage, StartParams, WaitingFor,
};
use m80_link::supervisor::LinkHold;
use m80_proto::chan::control::{InfoReq, Reboot, RebootMode};
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::rules::{self, Refusal};
use super::store::{ChipRecord, JPrevious, JResult, JStage, JTarget, Journal};
use super::texts;
use super::{guard_refusal, now_ms, Evaluation, Inner, Job, LinkNow, PROTO, RECOVERY, UNCONFIRMED};
use crate::service::ServiceHandle;

/// README "Timeouts" (`fixtures/constants.json` `timeouts_ms`).
mod limits {
    use std::time::Duration;
    pub const REBOOT_ACK: Duration = Duration::from_secs(5);
    pub const SESSION_END: Duration = Duration::from_secs(5);
    pub const CONSOLE_SETTLE: Duration = Duration::from_secs(6);
    pub const CONSOLE_WAIT: Duration = Duration::from_secs(30);
    pub const RETRY_ANSWER: Duration = Duration::from_secs(600);
    pub const LINK_AFTER_RESET: Duration = Duration::from_secs(30);
    pub const LINK_AFTER_REPLUG: Duration = Duration::from_secs(60);
    pub const BOOT_CONFIRMED: Duration = Duration::from_secs(45);
    /// How often the console's presence is looked at while it settles.
    pub const SETTLE_POLL: Duration = Duration::from_millis(100);
    /// How often INFO is asked while the start is confirmed.
    pub const CONFIRM_POLL: Duration = Duration::from_secs(2);
    pub use m80_flash::timeouts::{CHECKING, CONNECTING, VERIFYING, WRITING};
}

/// Why the job holds the link.
const HOLD_WHY: &str = "a firmware update";

/// What the job was created with (`fw.start` checked it all).
#[derive(Debug)]
pub(super) struct Plan {
    pub id: u64,
    pub image: CheckedImage,
    pub device: String,
    pub source: SourceKind,
    pub dry_run: bool,
    pub hold_s: u32,
    pub route: Route,
    /// The installed build the keyboard reported (INFO `build` while linked, else its record's), for A4.
    pub reported_build: Option<String>,
    /// The chip revision of the keyboard record (K8).
    pub record_revision: Option<u16>,
    /// The protocol its HELLO spoke (the previous image's manifest).
    pub proto: u32,
}

/// Creates the job of a confirmed `fw.start` (`preparing`) and starts its task; returns its id.
pub(super) fn create(inner: &Arc<Inner>, h: &ServiceHandle, p: StartParams, ev: Evaluation) -> u64 {
    let (Some(image), Some(info), Some(kb)) = (ev.image, ev.info, ev.out.keyboard) else {
        unreachable!("fw.start creates a job only for an accepted image and keyboard");
    };
    let route = if p.dry_run && p.route == RouteChoice::Catch {
        Route::Catch
    } else {
        ev.out.route.unwrap_or(Route::Catch)
    };
    let now = now_ms();
    let (id, plan) = {
        let mut st = inner.st();
        let id = st.last_job_id + 1;
        st.last_job_id = id;
        let link = st.link.as_ref().filter(|l| l.facts.device_id == kb.device_id).cloned();
        let record = st.records.get(&kb.device_id);
        let from = link.as_ref().map(|l| api::Installed {
            fw_ver: Some(l.facts.fw_ver.clone()),
            build: l.facts.build.clone(),
        });
        let reported_build = match &link {
            Some(l) => l.facts.build.clone(),
            None => record.and_then(|r| r.build.clone()),
        };
        let plan = Plan {
            id,
            image,
            device: kb.device_id.clone(),
            source: info.source,
            dry_run: p.dry_run,
            hold_s: p.hold_s,
            route,
            reported_build,
            record_revision: record.and_then(|r| r.chip.as_ref().map(|c| c.revision)),
            proto: link.as_ref().map_or(PROTO, |l| l.proto),
        };
        let journal = Journal {
            v: 1,
            job_id: id,
            dry_run: p.dry_run,
            device_id: kb.device_id.clone(),
            from: from.clone(),
            source: info.source,
            target: JTarget {
                sha256: info.sha256.clone(),
                version: info.version.clone(),
                build: info.build.clone(),
                size: info.size,
            },
            previous: None,
            route: None,
            stage: JStage::Preparing,
            stages: vec![super::store::JStageAt {
                stage: JStage::Preparing,
                at_ms: now,
            }],
            result: None,
            resolved: false,
        };
        // A new job replaces a resolved journal at once; an unresolved one only once it reaches `writing`.
        let owns_file = st.journal.as_ref().is_none_or(|j| !j.pending());
        st.job = Some(Job {
            view: FwJob {
                job_id: id,
                dry_run: p.dry_run,
                source: info.source,
                target: info,
                device_id: kb.device_id.clone(),
                from,
                route: None,
                stage: Stage::Preparing,
                since_ms: now,
                started_ms: now,
                progress: None,
                waiting_for: None,
                attempt: 0,
                cancellable: true,
                retry_reason: None,
                result: None,
            },
            shown: true,
            running: true,
            cancel: false,
            retry: false,
            journal,
            owns_file,
        });
        (id, plan)
    };
    tracing::info!(job_id = id, device = %plan.device, route = ?plan.route, dry_run = plan.dry_run,
        source = ?plan.source, sha256 = %super::store::hex(&plan.image.sha256()),
        "fw: job created (confirmed by fw.start)");
    inner.publish_now();
    let run = Run {
        inner: inner.clone(),
        h: h.clone(),
        kick: inner.subscribe_kick(),
        shutdown: h.shutdown_token(),
        plan,
        hold: None,
        awake: std::sync::Mutex::new(None),
        over: Arc::new(AtomicBool::new(false)),
        journal_catch: false,
    };
    tokio::spawn(run.run());
    id
}

/// How a job ends.
#[derive(Debug, Clone)]
struct End {
    kind: &'static str,
    detail: Option<String>,
    vals: Vec<(&'static str, String)>,
    /// Every refusal when the outcome is `refused`.
    refusals: Vec<Refusal>,
}

impl End {
    fn of(kind: &'static str) -> End {
        End {
            kind,
            detail: None,
            vals: vec![],
            refusals: vec![],
        }
    }
    fn detail(mut self, d: impl Into<String>) -> End {
        self.detail = Some(d.into());
        self
    }
    fn val(mut self, k: &'static str, v: impl Into<String>) -> End {
        self.vals.push((k, v.into()));
        self
    }
    fn refused(rs: Vec<Refusal>) -> End {
        let first = rs.first().cloned().unwrap_or_else(|| Refusal::new("two_consoles"));
        End {
            kind: first.kind,
            detail: first.detail.clone(),
            vals: first.vals.clone(),
            refusals: rs,
        }
    }
    fn outcome(&self) -> Outcome {
        texts::kind(self.kind)
            .and_then(|k| k.outcome)
            .unwrap_or(Outcome::NotFlashed)
    }
}

/// Why the flow stopped early.
enum Halt {
    /// The service ends: the job ends with it (the journal says where it was).
    Shutdown,
    End(End),
}

impl From<End> for Halt {
    fn from(e: End) -> Halt {
        Halt::End(e)
    }
}

type Flow<T> = Result<T, Halt>;

/// The entering stage's result.
enum Entered {
    /// One console settled on the bus (the path the listing gave).
    Console(PortEntry),
    /// No console: the catch.
    Catch,
}

/// One try of the catch.
enum Try {
    Poll(std::time::Instant),
    Caught {
        flasher: Box<dyn Flasher>,
        reset_at: std::time::Instant,
        after_ms: u128,
    },
    Retry(&'static str, String),
    Ended(Ended),
}

/// The stage budget's switch: once over, every operation but the hard reset fails (README "Timeouts").
#[derive(Debug)]
struct Budgeted {
    inner: Box<dyn Flasher>,
    over: Arc<AtomicBool>,
}

impl Budgeted {
    fn check(&self) -> Result<(), FlashError> {
        if self.over.load(Ordering::SeqCst) {
            Err(FlashError::Lost("the stage ran out of time".into()))
        } else {
            Ok(())
        }
    }
}

impl Flasher for Budgeted {
    fn watchdogs_off(&mut self) -> Result<(), FlashError> {
        self.check()?;
        self.inner.watchdogs_off()
    }
    fn chip(&mut self) -> Result<ChipInfo, FlashError> {
        self.check()?;
        self.inner.chip()
    }
    fn security(&mut self) -> Result<SecurityInfo, FlashError> {
        self.check()?;
        self.inner.security()
    }
    fn read(&mut self, addr: u32, len: u32, progress: Progress<'_>) -> Result<Vec<u8>, FlashError> {
        self.check()?;
        self.inner.read(addr, len, progress)
    }
    fn md5(&mut self, addr: u32, len: u32) -> Result<[u8; 16], FlashError> {
        self.check()?;
        self.inner.md5(addr, len)
    }
    fn write_region(&mut self, addr: u32, data: &[u8], progress: Progress<'_>) -> Result<(), FlashError> {
        self.check()?;
        self.inner.write_region(addr, data, progress)
    }
    fn hard_reset(&mut self) -> Result<(), FlashError> {
        self.inner.hard_reset()
    }
}

struct Run {
    inner: Arc<Inner>,
    h: ServiceHandle,
    kick: watch::Receiver<u64>,
    shutdown: CancellationToken,
    plan: Plan,
    hold: Option<LinkHold>,
    /// The sleep assertion (a `Mutex` only so that the job's future is `Send`).
    awake: std::sync::Mutex<Option<Box<dyn Send>>>,
    over: Arc<AtomicBool>,
    /// The journal lists `catch` once.
    journal_catch: bool,
}

/// A failure of the device before the write: its kind (`port_busy`, `sync_failed`, `watchdog`, `lost`; a second
/// console is a refusal).
fn failed(e: &FlashError) -> End {
    let kind = e.reason_kind(false);
    if kind == "two_consoles" {
        return End::refused(vec![Refusal::new("two_consoles").detail(e.to_string())]);
    }
    End::of(kind).detail(e.to_string())
}

impl Run {
    fn job<R>(&self, f: impl FnOnce(&mut Job) -> R) -> R {
        let mut st = self.inner.st();
        let j = st.job.as_mut().expect("the running job");
        f(j)
    }

    fn cancel_requested(&self) -> bool {
        self.inner.st().job.as_ref().is_some_and(|j| j.cancel)
    }

    fn take_retry(&self) -> bool {
        self.job(|j| std::mem::take(&mut j.retry))
    }

    /// Ends with the cancel's result when one was accepted.
    fn check_cancel(&self, kind: &'static str) -> Flow<()> {
        if self.cancel_requested() {
            tracing::info!(job_id = self.plan.id, "fw: cancelled");
            return Err(End::of(kind).into());
        }
        Ok(())
    }

    /// Waits until `at`, a kick (cancel, retry, the link) or the service's end.
    async fn nap_until(&mut self, at: Instant) -> Flow<()> {
        tokio::select! {
            _ = self.shutdown.cancelled() => Err(Halt::Shutdown),
            _ = self.kick.changed() => Ok(()),
            _ = tokio::time::sleep_until(at) => Ok(()),
        }
    }

    /// Enters `stage` (and the journal's `jstage`, written before the job goes on).
    async fn enter(&mut self, stage: Stage, jstage: Option<JStage>, f: impl FnOnce(&mut FwJob)) {
        let now = now_ms();
        let journal = self.job(|j| {
            j.view.stage = stage;
            j.view.since_ms = now;
            j.view.cancellable = rules::cancellable(stage);
            j.view.progress = None;
            if stage != Stage::Catch {
                j.view.waiting_for = None;
                j.view.retry_reason = None;
            }
            f(&mut j.view);
            if let Some(js) = jstage {
                j.journal.enter(js, now);
                j.journal.route = j.view.route;
            }
            (jstage.is_some() && j.owns_file).then(|| j.journal.clone())
        });
        if let Some(jr) = journal {
            self.inner.st().journal = Some(jr.clone());
            self.inner.write_journal(jr).await;
        }
        tracing::info!(job_id = self.plan.id, stage = ?stage, "fw: stage");
    }

    fn set_route(&self, route: Route) {
        self.job(|j| {
            j.view.route = Some(route);
            j.journal.route = Some(route);
        });
    }

    fn progress_fn(&self) -> impl FnMut(u64, u64) + Send + 'static {
        let inner = self.inner.clone();
        let id = self.plan.id;
        move |done, total| {
            {
                let mut st = inner.st();
                let Some(j) = st.job.as_mut().filter(|j| j.view.job_id == id) else {
                    return;
                };
                let back = j.view.progress.as_ref().is_some_and(|p| p.total == total && done < p.done);
                if !back {
                    j.view.progress = Some(api::Progress { done, total });
                }
            }
            inner.publish_soon();
        }
    }

    /// Runs a device operation on the blocking pool within its stage's budget; past the budget the operation's
    /// next command fails and the stage ends with `timed_out == true`. When the service ended meanwhile the job ends
    /// with it (nothing more is written: the journal tells the next start where it was).
    async fn device<T: Send + 'static>(
        &self,
        budget: Duration,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Flow<(T, bool)> {
        let mut task = tokio::task::spawn_blocking(f);
        let out = match tokio::time::timeout(budget, &mut task).await {
            Ok(r) => (r.unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic())), false),
            Err(_) => {
                tracing::warn!(job_id = self.plan.id, budget_s = budget.as_secs(),
                    "fw: the stage ran out of time; stopping it");
                self.over.store(true, Ordering::SeqCst);
                let r = task.await.unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()));
                (r, true)
            }
        };
        if self.shutdown.is_cancelled() {
            return Err(Halt::Shutdown);
        }
        Ok(out)
    }

    fn budgeted(&self, f: Box<dyn Flasher>) -> Box<dyn Flasher> {
        Box::new(Budgeted {
            inner: f,
            over: self.over.clone(),
        })
    }

    /// The hard reset (the installed firmware starts again), the console closed, then `end`.
    async fn reset_then(&mut self, session: Session, end: End) -> Halt {
        let r = self.inner.blocking(move || session.hard_reset()).await;
        if let Err(e) = r {
            tracing::warn!(error = %e, "fw: the hard reset failed (the chip may restart by itself)");
        }
        self.inner.list_bus().await;
        Halt::End(end)
    }

    // ---- the flow ----------------------------------------------------------------------------------------------

    async fn run(mut self) {
        let end = match self.flow().await {
            Ok(e) | Err(Halt::End(e)) => e,
            Err(Halt::Shutdown) => {
                tracing::warn!(job_id = self.plan.id,
                    "fw: the service ends during the job; the journal tells the next start where it was");
                return;
            }
        };
        self.finish(end).await;
    }

    async fn flow(&mut self) -> Flow<End> {
        // preparing: the image into the store, the sleep assertion, the journal
        let store = self.inner.store.clone();
        let img = self.plan.image.clone();
        match self.inner.blocking(move || store.put(&img)).await {
            Ok(sha) => {
                let m = self.plan.image.manifest().clone();
                self.inner.st().manifests.insert(sha, m);
            }
            Err(e) => return Ok(End::of("lost").detail(format!("the image could not be stored: {e}"))),
        }
        *self.awake.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.inner.env.sleep.hold("a firmware update"));
        let journal = self.job(|j| j.owns_file.then(|| j.journal.clone()));
        if let Some(j) = journal {
            self.inner.st().journal = Some(j.clone());
            self.inner.write_journal(j).await;
        }
        self.check_cancel("cancelled")?;
        // the route into the ROM downloader
        let entered = match self.plan.route {
            Route::Command => self.entering_command().await?,
            Route::Console => self.entering_console().await?,
            Route::Catch => Entered::Catch,
        };
        let session = match entered {
            Entered::Console(entry) => self.connect_console(entry).await?,
            Entered::Catch => {
                let (flasher, reset_at) = self.catch().await?;
                self.connect_caught(flasher, reset_at).await?
            }
        };
        let session = self.checking(session).await?;
        if self.plan.dry_run {
            return self.rehearsal_end(session).await;
        }
        let session = self.writing(session).await?;
        self.restarting(session).await
    }

    async fn hold_link(&mut self) {
        if self.hold.is_none() {
            self.hold = Some(self.h.link().hold(HOLD_WHY));
        }
    }

    /// `entering`, route `command`: the link held, REBOOT bootloader through it, the session's end (P2), then one
    /// settled console; no console within 30 s: the catch.
    async fn entering_command(&mut self) -> Flow<Entered> {
        self.set_route(Route::Command);
        self.enter(Stage::Entering, Some(JStage::Entering), |_| {}).await;
        self.inner.publish_now();
        self.hold_link().await;
        let link = self.h.link().clone();
        let reboot = async move {
            tokio::time::timeout(limits::REBOOT_ACK, link.call(&Reboot { mode: RebootMode::Bootloader })).await
        };
        let acked = tokio::select! {
            _ = self.shutdown.cancelled() => return Err(Halt::Shutdown),
            r = reboot => r,
        };
        self.check_cancel("cancelled_in_flash_mode")?;
        match acked {
            Ok(Ok(_)) => tracing::info!(job_id = self.plan.id, "fw: REBOOT bootloader acknowledged"),
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "fw: REBOOT bootloader failed; the catch");
                return Ok(Entered::Catch);
            }
            Err(_) => {
                tracing::warn!("fw: REBOOT bootloader not acknowledged within 5 s; the catch");
                return Ok(Entered::Catch);
            }
        }
        // P2: the session ends (the keyboard drops USB), then its port is closed
        let until = Instant::now() + limits::SESSION_END;
        while self.inner.st().link_of(&self.plan.device).is_some() && Instant::now() < until {
            self.nap_until(until).await?;
            self.check_cancel("cancelled_in_flash_mode")?;
        }
        if let Some(h) = &self.hold {
            h.close_session().await;
        }
        tracing::info!(job_id = self.plan.id, "fw: the link session ended; its port is closed");
        self.settle().await
    }

    /// `entering`, route `console`: the link held, the console that is there settles.
    async fn entering_console(&mut self) -> Flow<Entered> {
        self.set_route(Route::Console);
        self.enter(Stage::Entering, Some(JStage::Entering), |_| {}).await;
        self.inner.publish_now();
        self.hold_link().await;
        self.settle().await
    }

    /// One console on the bus for 6 s (it may leave and come back once), within 30 s; two consoles are refused; none:
    /// the catch.
    async fn settle(&mut self) -> Flow<Entered> {
        let deadline = Instant::now() + limits::CONSOLE_WAIT;
        let mut since: Option<(Instant, PortEntry)> = None;
        loop {
            self.check_cancel("cancelled_in_flash_mode")?;
            let listing = self.inner.list_bus().await.unwrap_or_default();
            let cons = rules::consoles(&listing);
            let now = Instant::now();
            match cons.as_slice() {
                [] => since = None,
                [one] => match &since {
                    Some((_, e)) if e.path == one.path && e.serial == one.serial => {}
                    _ => {
                        tracing::info!(path = %one.path, serial = ?one.serial, "fw: a console is on the bus");
                        since = Some((now, (*one).clone()));
                    }
                },
                many => {
                    let d = many.iter().map(|e| e.path.as_str()).collect::<Vec<_>>().join(", ");
                    return Err(End::refused(vec![Refusal::new("two_consoles").detail(d)]).into());
                }
            }
            if let Some((t, e)) = &since {
                if now.duration_since(*t) >= limits::CONSOLE_SETTLE {
                    tracing::info!(path = %e.path, serial = ?e.serial, "fw: the console settled");
                    return Ok(Entered::Console(e.clone()));
                }
            }
            if now >= deadline {
                tracing::warn!(job_id = self.plan.id, "fw: no console settled within 30 s; the catch");
                return Ok(Entered::Catch);
            }
            let next = match &since {
                Some((t, _)) => (*t + limits::CONSOLE_SETTLE).min(now + limits::SETTLE_POLL),
                None => now + limits::SETTLE_POLL,
            };
            self.nap_until(next.min(deadline)).await?;
        }
    }

    /// The catch (README "The route"): unplug, plug in, the reset at first sight; a try that did not catch waits for
    /// "Try again" (10 min).
    async fn catch(&mut self) -> Flow<(Box<dyn Flasher>, std::time::Instant)> {
        self.set_route(Route::Catch);
        self.hold_link().await;
        loop {
            let first = !self.journal_catch;
            self.journal_catch = true;
            self.enter(Stage::Catch, first.then_some(JStage::Catch), |v| {
                v.attempt += 1;
                v.waiting_for = Some(WaitingFor::Unplug);
                v.retry_reason = None;
            })
            .await;
            self.inner.publish_now();
            match self.catch_try().await? {
                Try::Caught {
                    flasher,
                    reset_at,
                    after_ms,
                } => {
                    tracing::info!(job_id = self.plan.id, after_ms, "fw: caught; the reset reached the console");
                    return Ok((flasher, reset_at));
                }
                Try::Retry(kind, detail) => {
                    tracing::info!(job_id = self.plan.id, kind, detail = %detail, "fw: the catch did not catch");
                    self.inner.list_bus().await;
                    let reason = texts::reason(kind, Some(&detail), &[]);
                    self.job(|j| {
                        j.view.waiting_for = Some(WaitingFor::Retry);
                        j.view.retry_reason = Some(reason);
                        j.retry = false;
                    });
                    self.inner.publish_now();
                    let deadline = Instant::now() + limits::RETRY_ANSWER;
                    loop {
                        self.check_cancel("cancelled")?;
                        if self.take_retry() {
                            break;
                        }
                        if Instant::now() >= deadline {
                            return Err(End::of("timed_out").detail("no answer to Try again for 10 minutes").into());
                        }
                        self.nap_until(deadline).await?;
                    }
                }
                Try::Ended(Ended::Cancelled) => return Err(End::of("cancelled").into()),
                Try::Ended(Ended::TwoConsoles) => {
                    return Err(End::refused(vec![Refusal::new("two_consoles").detail("two consoles at the catch")]).into())
                }
                Try::Ended(Ended::ConsoleOther(r)) => {
                    return Err(End::refused(vec![guard_refusal(&r, "", None)]).into())
                }
                Try::Ended(Ended::StillPlugged | Ended::NeverAppeared) | Try::Poll(_) => {
                    unreachable!("catch_try maps these to Retry")
                }
            }
        }
    }

    /// One unplug / plug-in over the guard crate's state machine.
    async fn catch_try(&mut self) -> Flow<Try> {
        let mut machine = Catch::new(Instant::now().into_std(), Some(&self.plan.device));
        loop {
            let cancelled = self.cancel_requested();
            let now = Instant::now().into_std();
            let ports = self.inner.env.ports.clone();
            let conn = self.inner.env.connector.clone();
            let clock = self.inner.env.clock.clone();
            let m = machine.clone();
            let (m, events, listing, out) = self
                .inner
                .blocking(move || {
                    let mut m = m;
                    let mut events = vec![];
                    let listing = ports.list();
                    let seen = clock.now();
                    let step = m.step(now, listing.as_deref(), cancelled, &mut |e| events.push(e));
                    let out = match step {
                        Step::PollAt(at) => Try::Poll(at),
                        Step::Ended(Ended::StillPlugged) => {
                            Try::Retry("catch_still_plugged", "still on the bus after 120 s".into())
                        }
                        Step::Ended(Ended::NeverAppeared) => {
                            Try::Retry("catch_never_appeared", "no console within 60 s".into())
                        }
                        Step::Ended(e) => Try::Ended(e),
                        Step::Open(entry) => match ports.open_console(&entry) {
                            Err(e) => Try::Retry(
                                "catch_lost_race",
                                format!("the console {} was gone before it opened: {e}", entry.path),
                            ),
                            Ok(port) => match conn.connect_at(port) {
                                Ok((flasher, at)) => {
                                    let reset_at = at.unwrap_or_else(|| clock.now());
                                    Try::Caught {
                                        flasher,
                                        reset_at,
                                        after_ms: reset_at.saturating_duration_since(seen).as_millis(),
                                    }
                                }
                                Err(FlashError::Lost(d)) => Try::Retry(
                                    "catch_lost_race",
                                    format!("the reset did not reach the console before it left: {d}"),
                                ),
                                Err(e) => Try::Retry("catch_sync_failed", format!("no answer to SYNC: {e}")),
                            },
                        },
                    };
                    (m, events, listing.ok(), out)
                })
                .await;
            machine = m;
            if let Some(l) = listing {
                self.inner.set_bus(l);
            }
            let plug_in = events
                .iter()
                .any(|e| matches!(e, CatchEvent::Gone | CatchEvent::WaitingPlug));
            if plug_in {
                tracing::info!(job_id = self.plan.id, "fw: unplugged; waiting for the plug-in");
                self.job(|j| j.view.waiting_for = Some(WaitingFor::PlugIn));
                self.inner.publish_now();
            }
            match out {
                Try::Poll(at) => self.nap_until(Instant::from_std(at)).await?,
                other => return Ok(other),
            }
        }
    }

    /// `connecting` after the catch: the watchdogs off within 5 s of the reset (A5).
    async fn connect_caught(&mut self, flasher: Box<dyn Flasher>, reset_at: std::time::Instant) -> Flow<Session> {
        self.enter(Stage::Connecting, Some(JStage::Connecting), |_| {}).await;
        self.inner.publish_now();
        let flasher = self.budgeted(flasher);
        let clock = self.inner.env.clock.clone();
        let (r, over) = self
            .device(limits::CONNECTING, move || Session::start(flasher, &*clock, reset_at))
            .await?;
        self.started(r, over).await
    }

    /// `connecting` on the routes `command` and `console`: K5, the one console opened by the path the listing gave
    /// (P3), the reset into the downloader, the sync, the watchdogs off.
    async fn connect_console(&mut self, entry: PortEntry) -> Flow<Session> {
        self.enter(Stage::Connecting, Some(JStage::Connecting), |_| {}).await;
        self.inner.publish_now();
        let ports = self.inner.env.ports.clone();
        let conn = self.inner.env.connector.clone();
        let clock = self.inner.env.clock.clone();
        let mac = self.plan.device.clone();
        let over = self.over.clone();
        let (r, timed_out) = self
            .device(limits::CONNECTING, move || {
                let before = clock.now();
                let (flasher, at) = fports::connect_console(&*ports, &*conn, &entry, Some(&mac))?;
                tracing::info!(path = %entry.path, serial = ?entry.serial, "fw: the console is open; reset into the downloader, synced");
                let flasher: Box<dyn Flasher> = Box::new(Budgeted { inner: flasher, over });
                Session::start(flasher, &*clock, at.unwrap_or(before))
            })
            .await?;
        self.started(r, timed_out).await
    }

    async fn started(&mut self, r: Result<Session, Stop>, timed_out: bool) -> Flow<Session> {
        let session = match r {
            Ok(s) => s,
            Err(Stop::Refused(rs)) => {
                let rs = rs.iter().map(|r| guard_refusal(r, "", None)).collect();
                return Err(End::refused(rs).into());
            }
            Err(Stop::Failed(e)) => {
                self.inner.list_bus().await;
                return Err(failed(&e).into());
            }
        };
        if timed_out {
            return Err(self
                .reset_then(session, End::of("lost").detail("connecting ran out of time (15 s)"))
                .await);
        }
        if self.cancel_requested() {
            return Err(self.reset_then(session, End::of("cancelled")).await);
        }
        Ok(session)
    }

    /// `checking`: K6–K13, I9, I10; the previous image (A4); the journal `checked`.
    async fn checking(&mut self, mut session: Session) -> Flow<Session> {
        self.enter(Stage::Checking, None, |_| {}).await;
        self.inner.publish_now();
        let deadline = Instant::now() + limits::CHECKING;
        let expect = Expect {
            mac: self.plan.device.clone(),
            revision: self.plan.record_revision,
            boot_region_sha256: self.inner.env.boot_region_sha256,
            allow_unknown_app: matches!(self.plan.source, SourceKind::Recovery | SourceKind::Previous),
        };
        let img = self.plan.image.clone();
        let ((s, r), over) = self
            .device(limits::CHECKING, move || {
                let r = session.check(&expect, &img);
                (session, r)
            })
            .await?;
        session = s;
        let report = match r {
            _ if over => {
                return Err(self
                    .reset_then(session, End::of("lost").detail("checking ran out of time (60 s)"))
                    .await)
            }
            Ok(rep) => rep,
            Err(Stop::Refused(rs)) => {
                let rs = rs.iter().map(|r| guard_refusal(r, "", None)).collect();
                return Err(self.reset_then(session, End::refused(rs)).await);
            }
            Err(Stop::Failed(e)) => return Err(self.reset_then(session, failed(&e)).await),
        };
        self.record_chip(&report).await;
        if self.cancel_requested() {
            return Err(self.reset_then(session, End::of("cancelled")).await);
        }
        // A4: the installed app read back as the previous image
        if self.read_previous_wanted(&report) {
            let mut progress = self.progress_fn();
            let left = deadline.saturating_duration_since(Instant::now());
            let ((s, r), over) = self
                .device(left, move || {
                    let r = session.read_installed(&mut progress);
                    (session, r)
                })
                .await?;
            session = s;
            match r {
                _ if over => {
                    return Err(self
                        .reset_then(session, End::of("lost").detail("checking ran out of time (60 s)"))
                        .await)
                }
                Ok(Some(bytes)) => self.keep_previous(bytes).await,
                Ok(None) => tracing::info!("fw: the installed app is not kept as the previous image"),
                Err(Stop::Failed(e)) => return Err(self.reset_then(session, failed(&e)).await),
                Err(Stop::Refused(rs)) => {
                    let rs = rs.iter().map(|r| guard_refusal(r, "", None)).collect();
                    return Err(self.reset_then(session, End::refused(rs)).await);
                }
            }
        } else {
            tracing::info!(installed = ?report.installed.as_ref().map(|d| (&d.project, &d.version)),
                "fw: no previous image read (not a confirmed m80fw build, or it is the target)");
        }
        let journal = self.job(|j| {
            j.journal.enter(JStage::Checked, now_ms());
            j.owns_file.then(|| j.journal.clone())
        });
        if let Some(jr) = journal {
            self.inner.st().journal = Some(jr.clone());
            self.inner.write_journal(jr).await;
        }
        if self.cancel_requested() {
            return Err(self.reset_then(session, End::of("cancelled")).await);
        }
        Ok(session)
    }

    /// The chip's facts into the keyboard record (trust on first use, README "The keyboard record").
    async fn record_chip(&mut self, rep: &DeviceReport) {
        tracing::info!(chip = %rep.chip.chip, revision = %rules::rev_text(rep.chip.revision), mac = %rep.chip.mac,
            flash_size = rep.chip.flash_size, security_flags = rep.security.flags,
            flash_crypt_cnt = rep.security.flash_crypt_cnt,
            boot_region_sha256 = %super::store::hex(&rep.boot_region_sha256),
            factory = ?rep.factory,
            installed = ?rep.installed.as_ref().map(|d| (&d.project, &d.version)),
            "fw: the keyboard passed the device checks");
        let dev = self.plan.device.clone();
        {
            let mut st = self.inner.st();
            let now = now_ms();
            let r = st
                .records
                .entry(dev.clone())
                .or_insert_with(|| super::store::KeyboardRecord::new(&dev, now));
            r.chip = Some(ChipRecord {
                revision: rep.chip.revision,
                flash_size: rep.chip.flash_size,
                security_flags: rep.security.flags,
                boot_region_sha256: super::store::hex(&rep.boot_region_sha256),
                recorded_ms: now,
            });
        }
        self.inner.write_record(&dev).await;
    }

    /// A4's conditions: the installed app is m80fw, its build is the one the keyboard reported, it is not the target.
    fn read_previous_wanted(&self, rep: &DeviceReport) -> bool {
        let installed = rep
            .installed
            .as_ref()
            .filter(|d| d.project == image::PROJECT)
            .and_then(build_id);
        let reported = self
            .plan
            .reported_build
            .as_deref()
            .and_then(split_build)
            .map(|(id, _)| id.to_string());
        let target = self
            .plan
            .image
            .manifest()
            .build()
            .and_then(split_build)
            .map(|(id, _)| id.to_string());
        installed.is_some() && installed == reported && installed != target
    }

    /// The image read back, with the manifest the service makes for it, into the store and the record (A4).
    async fn keep_previous(&mut self, bytes: Vec<u8>) {
        let Some(reported) = self.plan.reported_build.clone() else {
            return;
        };
        let Some(manifest) = image::read_back_manifest(&bytes, &reported, self.plan.proto) else {
            tracing::info!("fw: the read-back image is not kept (its build is not the one the keyboard reported)");
            return;
        };
        let checked = match image::check_image(bytes, Some(&manifest), PROTO) {
            Ok(c) => c,
            Err(rs) => {
                tracing::warn!(refusals = ?rs, "fw: the read-back image does not pass I1-I8; not kept");
                return;
            }
        };
        let store = self.inner.store.clone();
        let c = checked.clone();
        let sha = match self.inner.blocking(move || store.put(&c)).await {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "fw: the previous image could not be stored");
                return;
            }
        };
        let version = manifest.version().unwrap_or_default().to_string();
        tracing::info!(version = %version, build = %reported, sha256 = %sha, size = checked.bytes().len(),
            "fw: the previous image is kept");
        let dev = self.plan.device.clone();
        {
            let mut st = self.inner.st();
            st.manifests.insert(sha.clone(), manifest);
            if let Some(r) = st.records.get_mut(&dev) {
                r.previous_sha256 = Some(sha.clone());
            }
            if let Some(j) = st.job.as_mut() {
                j.journal.previous = Some(JPrevious {
                    sha256: sha,
                    version,
                    build: reported,
                });
            }
        }
        self.inner.write_record(&dev).await;
        self.inner.publish_now();
    }

    /// A rehearsal's end after the checks: the `hold_s` in the downloader and the boot region again (FU-H3), the
    /// hard reset, the console closed, the hold dropped.
    async fn rehearsal_end(&mut self, mut session: Session) -> Flow<End> {
        if self.plan.hold_s > 0 {
            tracing::info!(hold_s = self.plan.hold_s, "fw: rehearsal: waiting in the downloader");
            let until = Instant::now() + Duration::from_secs(u64::from(self.plan.hold_s));
            while Instant::now() < until {
                if self.cancel_requested() {
                    return Err(self.reset_then(session, End::of("cancelled")).await);
                }
                self.nap_until(until).await?;
            }
            let (s, r) = self
                .inner
                .blocking(move || {
                    let r = session.recheck_boot_region();
                    (session, r)
                })
                .await;
            session = s;
            match r {
                Ok(()) => tracing::info!("fw: rehearsal: the boot region read again after the hold (the watchdogs are off)"),
                Err(Stop::Failed(e)) => return Err(self.reset_then(session, failed(&e)).await),
                Err(Stop::Refused(rs)) => {
                    let rs = rs.iter().map(|r| guard_refusal(r, "", None)).collect();
                    return Err(self.reset_then(session, End::refused(rs)).await);
                }
            }
        }
        match self.reset_then(session, End::of("rehearsed")).await {
            Halt::End(e) => Ok(e),
            Halt::Shutdown => Err(Halt::Shutdown),
        }
    }

    /// `writing` (journal first) and `verifying`; a verified write clears the keyboard's recovery.
    async fn writing(&mut self, session: Session) -> Flow<Session> {
        // a cancel accepted in `checking` wins; from here on there is none
        let size = self.plan.image.bytes().len() as u64;
        let target_sha = super::store::hex(&self.plan.image.sha256());
        let (journal, cancel) = {
            let mut st = self.inner.st();
            let now = now_ms();
            let dev = self.plan.device.clone();
            let j = st.job.as_mut().expect("the running job");
            if j.cancel {
                (None, true)
            } else {
                j.view.stage = Stage::Writing;
                j.view.since_ms = now;
                j.view.cancellable = false;
                j.view.progress = Some(api::Progress { done: 0, total: size });
                j.journal.enter(JStage::Writing, now);
                // a new job replaces an unresolved journal only once it reaches `writing`
                j.owns_file = true;
                let jr = j.journal.clone();
                st.journal = Some(jr.clone());
                if let Some(r) = st.records.get_mut(&dev) {
                    r.target_sha256 = Some(target_sha);
                }
                (Some(jr), false)
            }
        };
        if cancel {
            return Err(self.reset_then(session, End::of("cancelled")).await);
        }
        if let Some(jr) = journal {
            // the journal says `writing` before the first byte
            self.inner.write_journal(jr).await;
        }
        self.inner.write_record(&self.plan.device).await;
        let clear = {
            let mut st = self.inner.st();
            let hit = st.unconfirmed.as_deref() == Some(self.plan.device.as_str());
            if hit {
                st.unconfirmed = None;
            }
            hit
        };
        if clear {
            self.inner.clear_problem(UNCONFIRMED);
        }
        tracing::info!(job_id = self.plan.id, size, "fw: stage Writing (the app slot at 0x10000)");
        self.inner.publish_now();
        let img = self.plan.image.clone();
        let mut progress = self.progress_fn();
        let ((mut session, r), over) = self
            .device(limits::WRITING, move || {
                let mut session = session;
                let r = session.write(&img, &mut progress);
                (session, r)
            })
            .await?;
        if over || r.is_err() {
            let detail = match r {
                Err(e) => e.to_string(),
                Ok(()) => "writing ran out of time (180 s)".into(),
            };
            session.leave_in_downloader();
            self.inner.list_bus().await;
            return Err(End::of("write_lost").detail(detail).into());
        }
        // verifying
        let now = now_ms();
        let journal = self.job(|j| {
            j.view.stage = Stage::Verifying;
            j.view.since_ms = now;
            j.view.progress = Some(api::Progress { done: 0, total: size });
            j.journal.enter(JStage::Verifying, now);
            j.journal.clone()
        });
        self.inner.st().journal = Some(journal.clone());
        self.inner.write_journal(journal).await;
        tracing::info!(job_id = self.plan.id, "fw: stage Verifying (MD5, read-back, boot region)");
        self.inner.publish_now();
        let img = self.plan.image.clone();
        let mut progress = self.progress_fn();
        let ((s, r), over) = self
            .device(limits::VERIFYING, move || {
                let r = session.verify(&img, &mut progress);
                (session, r)
            })
            .await?;
        session = s;
        let failed_end = match r {
            _ if over => Some(End::of("write_lost").detail("verifying ran out of time (180 s)")),
            Ok(()) => None,
            Err(Stop::Refused(rs)) => {
                let d = rs.iter().map(|r| format!("{}: {}", r.kind, r.detail)).collect::<Vec<_>>().join("; ");
                Some(End::of("verify_failed").detail(d))
            }
            Err(Stop::Failed(e)) => Some(End::of("write_lost").detail(e.to_string())),
        };
        if let Some(end) = failed_end {
            // A6: one rewrite was made; the chip stays in the downloader for the recovery
            session.leave_in_downloader();
            self.inner.list_bus().await;
            return Err(end.into());
        }
        tracing::info!(job_id = self.plan.id, "fw: written and verified");
        let cleared = {
            let mut st = self.inner.st();
            let hit = st.recovery.as_ref().is_some_and(|r| r.device_id == self.plan.device);
            if hit {
                st.recovery = None;
            }
            hit
        };
        if cleared {
            self.inner.clear_problem(RECOVERY);
            self.inner.publish_now();
        }
        Ok(session)
    }

    /// `restarting`: journal `written`, the hard reset, the console closed, the hold dropped, the link (30 s, then
    /// one replug: 60 s more); `confirming`.
    async fn restarting(&mut self, session: Session) -> Flow<End> {
        let now = now_ms();
        let journal = self.job(|j| {
            j.view.stage = Stage::Restarting;
            j.view.since_ms = now;
            j.view.progress = None;
            j.view.cancellable = false;
            j.journal.enter(JStage::Written, now);
            j.journal.clone()
        });
        self.inner.st().journal = Some(journal.clone());
        self.inner.write_journal(journal).await;
        let r = self.inner.blocking(move || session.hard_reset()).await;
        match r {
            Ok(()) => tracing::info!(job_id = self.plan.id, "fw: hard reset; the console is closed"),
            Err(e) => tracing::warn!(error = %e, "fw: the hard reset failed (the new firmware may still start)"),
        }
        self.inner.list_bus().await;
        self.inner.publish_now();
        self.hold = None; // P5: the console closed, then the hold dropped
        tracing::info!(job_id = self.plan.id, "fw: the link hold is dropped; waiting for the keyboard");
        let link = match self.wait_link(limits::LINK_AFTER_RESET).await? {
            Some(l) => l,
            None => {
                self.job(|j| j.view.waiting_for = Some(WaitingFor::Replug));
                tracing::info!(job_id = self.plan.id, "fw: no link within 30 s; asking for one replug");
                self.inner.publish_now();
                match self.wait_link(limits::LINK_AFTER_REPLUG).await? {
                    Some(l) => l,
                    None => {
                        return Ok(End::of("not_started")
                            .detail("no link within 30 s, nor 60 s after the replug request"))
                    }
                }
            }
        };
        self.confirming(link).await
    }

    async fn wait_link(&mut self, d: Duration) -> Flow<Option<LinkNow>> {
        let until = Instant::now() + d;
        loop {
            if let Some(l) = self.inner.st().link_of(&self.plan.device).cloned() {
                return Ok(Some(l));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            self.nap_until(until).await?;
        }
    }

    /// `confirming`: the image's version and build, then INFO `boot_count` 0 within 45 s without a new `boot_id`.
    async fn confirming(&mut self, link: LinkNow) -> Flow<End> {
        self.enter(Stage::Confirming, None, |_| {}).await;
        self.inner.publish_now();
        let target = self.job(|j| j.view.target.clone());
        let ok = link.facts.fw == "m80fw"
            && link.facts.fw_ver == target.version
            && link.facts.build.as_deref() == Some(target.build.as_str());
        if !ok {
            let build = link.facts.build.clone().unwrap_or_else(|| "unknown".into());
            return Ok(End::of("other_build")
                .val("build", build.clone())
                .val("expected", target.build.clone())
                .detail(format!(
                    "HELLO {} {}, INFO build {build}; expected m80fw {} {}",
                    link.facts.fw, link.facts.fw_ver, target.version, target.build
                )));
        }
        tracing::info!(job_id = self.plan.id, version = %target.version, build = %target.build,
            "fw: linked with the new firmware; waiting for its start to be confirmed");
        let deadline = Instant::now() + limits::BOOT_CONFIRMED;
        let mut boot_count = link.boot_count;
        loop {
            if boot_count == Some(0) {
                return Ok(End::of("updated").val("version", target.version.clone()));
            }
            if Instant::now() >= deadline {
                return Ok(self.unconfirmed(format!(
                    "boot_count {} after 45 s",
                    boot_count.map_or_else(|| "unknown".into(), |n| n.to_string())
                )));
            }
            self.nap_until((Instant::now() + limits::CONFIRM_POLL).min(deadline)).await?;
            let now = self.inner.st().link_of(&self.plan.device).cloned();
            let Some(now) = now else {
                continue;
            };
            if now.generation != link.generation && now.boot_id != link.boot_id {
                return Ok(self.unconfirmed(format!("a new boot_id {:?} after the link", now.boot_id)));
            }
            match tokio::time::timeout(Duration::from_secs(5), self.h.link().call(&InfoReq)).await {
                Ok(Ok(info)) => {
                    if info.boot_id.is_some() && info.boot_id != link.boot_id {
                        return Ok(self.unconfirmed(format!("a new boot_id {:?} after the link", info.boot_id)));
                    }
                    boot_count = info.boot_count;
                }
                Ok(Err(e)) => tracing::debug!(error = %e, "fw: INFO failed while confirming"),
                Err(_) => tracing::debug!("fw: INFO timed out while confirming"),
            }
        }
    }

    /// `unconfirmed` when a previous image is kept for the keyboard (README "Put back"), else `unconfirmed_no_previous`.
    fn unconfirmed(&self, detail: String) -> End {
        let previous = self.inner.st().previous_of(&self.plan.device).map(|p| p.version);
        match previous {
            Some(p) => End::of("unconfirmed").val("previous", p).detail(detail),
            None => End::of("unconfirmed_no_previous").detail(detail),
        }
    }

    // ---- the end ------------------------------------------------------------------------------------------------

    async fn finish(&mut self, end: End) {
        let outcome = end.outcome();
        let (code, written) = texts::outcome_code(outcome);
        let reason = texts::reason(end.kind, end.detail.as_deref(), &end.vals);
        let refusals = if outcome == Outcome::Refused {
            if end.refusals.is_empty() {
                vec![reason.clone()]
            } else {
                end.refusals.iter().map(Refusal::reason).collect()
            }
        } else {
            vec![]
        };
        let now = now_ms();
        let resolved = matches!(
            outcome,
            Outcome::Updated | Outcome::Rehearsed | Outcome::Refused | Outcome::NotFlashed
        );
        let dev = self.plan.device.clone();
        let (journal, recovery, target) = {
            let mut st = self.inner.st();
            let j = st.job.as_mut().expect("the running job");
            let failed_in = j.view.stage;
            j.view.stage = Stage::Finished;
            j.view.since_ms = now;
            j.view.cancellable = false;
            j.view.progress = None;
            j.view.waiting_for = None;
            j.view.retry_reason = None;
            j.view.result = Some(JobResult {
                outcome,
                code,
                written,
                reason: reason.clone(),
                refusals: refusals.clone(),
                ended_ms: now,
            });
            j.running = false;
            j.cancel = false;
            j.retry = false;
            j.journal.result = Some(JResult {
                outcome,
                code,
                kind: end.kind.into(),
                at_ms: now,
            });
            j.journal.resolved = resolved;
            let journal = j.owns_file.then(|| j.journal.clone());
            let target = j.view.target.clone();
            let recovery = (outcome == Outcome::WriteInterrupted).then(|| Recovery {
                device_id: dev.clone(),
                job_id: self.plan.id,
                since_ms: now,
                stage: if failed_in == Stage::Verifying {
                    Stage::Verifying
                } else {
                    Stage::Writing
                },
                image: ImageInfo {
                    source: SourceKind::Recovery,
                    path: None,
                    ..target.clone()
                },
            });
            if let Some(jr) = &journal {
                st.journal = Some(jr.clone());
            }
            if let Some(r) = &recovery {
                st.recovery = Some(r.clone());
            }
            (journal, recovery, target)
        };
        tracing::info!(job_id = self.plan.id, outcome = ?outcome, code, kind = end.kind, detail = ?end.detail,
            refusals = ?refusals.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(), "fw: job finished");
        if let Some(jr) = journal {
            self.inner.write_journal(jr).await;
        }
        if recovery.is_some() {
            self.inner.set_recovery_problem();
        }
        match (outcome, end.kind) {
            (Outcome::Stopped, "unconfirmed" | "unconfirmed_no_previous" | "not_started") => {
                self.inner.st().unconfirmed = Some(dev.clone());
                let previous = self.inner.st().previous_of(&dev).map(|p| p.version);
                self.inner
                    .set_unconfirmed_problem(end.kind, &target.version, previous.as_deref());
            }
            (Outcome::Updated, _) => {
                let clear = {
                    let mut st = self.inner.st();
                    let hit = st.unconfirmed.as_deref() == Some(dev.as_str());
                    if hit {
                        st.unconfirmed = None;
                    }
                    hit
                };
                if clear {
                    self.inner.clear_problem(UNCONFIRMED);
                }
            }
            _ => {}
        }
        self.hold = None;
        *self.awake.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.inner.retain().await;
        self.inner.kick();
        self.inner.publish_now();
    }
}
