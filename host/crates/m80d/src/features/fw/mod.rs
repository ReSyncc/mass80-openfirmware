//! fw — firmware update from the desktop app, the service side (`docs/contracts/fw-update/`, IPC
//! `host/docs/ipc/fw.md`): `fw.*` and the topic `fw`, the job (`job.rs`), the journal, the keyboard records and the
//! image store (`store.rs`), the problems `fw.recovery` / `fw.unconfirmed`. The rules that need no device are pure
//! functions (`rules.rs`, the port of the contract's reference model); every string is in `texts.rs`. The guard crate
//! `m80-flash` is the only code that talks to the ROM downloader, through the environment [`FwEnv`] (`env.rs`).
//!
//! * **Who may start an update**: only `fw.start` with a confirmation equal to what the job finds (the image's full
//!   SHA-256 and the keyboard's id); never by itself — not at link, not at start-up, not for a recovery (a pending
//!   recovery is offered: `FwStatus.recovery`, the `recovery` source). Refused `locked` while the computer is locked,
//!   `busy` while a job runs, `unavailable` without a real environment.
//! * **The status** (`fw.status`, the topic `fw`): computed from what the feature knows (the job, the journal's
//!   pending recovery, the bundled image, the link, the keyboard records, the last USB listing). A notification goes
//!   out at once for each change of the job (a stage, `waiting_for`, a result, `recovery`, `previous`), and within
//!   100 ms, coalesced, for the rest (the keyboard, the offer, progress: at most one per 100 ms). The fixtures'
//!   sequences show every job change as its own notification, which is why job changes are not coalesced with each
//!   other (`host/docs/ipc/fw.md`, the topic `fw`).
//! * **Start-up** (README "When the app or the service dies"): the journal decides what is shown and which problem
//!   is set; nothing is written to the keyboard.
//! * The USB bus is listed only when there is a reason: a job runs, `fw.check` / `fw.start`, or (every 2 s) the link
//!   is down while this computer knows a keyboard (a record) or a journal is pending. A service that never saw a
//!   keyboard lists nothing.

pub mod env;
mod job;
mod rules;
mod store;
mod texts;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use m80_flash::image::{self, CheckedImage, Manifest};
use m80_flash::ports::PortEntry;
use m80_ipc::api::fw::{
    self as api, method, notify, FwCheck, FwJob, FwStatus, ImageInfo, JobResult, Outcome, Reason,
    Recovery, Source, SourceKind, Stage, Verdict,
};
use m80_ipc::api::service::{ActionKind, ProblemAction, Severity};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::LinkInfo;
use m80_proto::chan::control::InfoReq;
use serde_json::{json, Value};
use tokio::sync::{broadcast, watch, Notify};
use tokio::task::JoinHandle;

use crate::feature::{
    method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    NotifySink, RpcResult,
};
use crate::features::lifecycle::{problems, NewProblem, ProblemSink};
use crate::service::ServiceHandle;

pub use env::{FwEnv, SleepGuard};
use rules::{CheckInput, ImageCheck, ImageFacts, LinkFacts, RecordFacts, Refusal};
use store::{JResult, JStage, Journal, JournalRead, KeyboardRecord, Store};

/// No `[fw]` config section.
pub const CONFIG: Option<ConfigSection> = None;

/// The problem ids (lifecycle "Problem ids", area `fw`).
const RECOVERY: &str = "fw.recovery";
const UNCONFIRMED: &str = "fw.unconfirmed";
/// The protocol major this service speaks (README I8).
const PROTO: u32 = m80_proto::VERSION as u32;
/// The bundled image's file name in the bundled directory (its manifest: `m80fw.bin.json`).
const BUNDLED_NAME: &str = "m80fw.bin";
/// Coalescing of the changes that are not the job's (ipc.md topic `fw`).
const COALESCE: Duration = Duration::from_millis(100);
/// How often the bus is listed while there is a reason and no job runs.
const BUS_POLL: Duration = Duration::from_secs(2);
/// How often a pending journal asks a linked keyboard whether its start is confirmed (INFO `boot_count`).
const CONFIRM_POLL: Duration = Duration::from_secs(5);

/// Builds the feature with the [`FwEnv`] of the extensions, else an inert one.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let env = init
        .extensions
        .take::<FwEnv>()
        .unwrap_or_else(|| FwEnv::inert(m80_ipc::paths::data_dir().join("fw")));
    Arc::new(FwFeature::new(env))
}

/// Wall-clock Unix milliseconds.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The link as the feature keeps it (set in `on_linked`, cleared in `on_unlinked`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkNow {
    pub facts: LinkFacts,
    pub boot_id: Option<u64>,
    pub boot_count: Option<u64>,
    /// HELLO's protocol major.
    pub proto: u32,
    pub generation: u64,
}

/// The current or last job.
#[derive(Debug)]
pub(crate) struct Job {
    pub view: FwJob,
    /// Not dismissed: `FwStatus.job` shows it.
    pub shown: bool,
    /// The job's task runs.
    pub running: bool,
    /// A cancel was accepted (README "Cancel").
    pub cancel: bool,
    /// `fw.retry` asked for another catch.
    pub retry: bool,
    /// This job's journal (in memory; the file's only while `owns_file`).
    pub journal: Journal,
    /// The journal file is this job's (at once when the last one was resolved, else from `writing` on).
    pub owns_file: bool,
}

/// Everything the feature knows.
#[derive(Debug, Default)]
pub(crate) struct St {
    pub bundled: Option<ImageInfo>,
    pub records: BTreeMap<String, KeyboardRecord>,
    /// The image store's manifests, by SHA-256.
    pub manifests: BTreeMap<String, Manifest>,
    /// The journal file's content.
    pub journal: Option<Journal>,
    /// `FwStatus.recovery` (set while `fw.recovery` is).
    pub recovery: Option<Recovery>,
    /// The keyboard `fw.unconfirmed` is set for.
    pub unconfirmed: Option<String>,
    pub job: Option<Job>,
    pub last_job_id: u64,
    pub link: Option<LinkNow>,
    /// The last USB listing.
    pub bus: Vec<PortEntry>,
    /// The last time a pending journal asked the keyboard for INFO.
    pub confirm_asked: Option<tokio::time::Instant>,
}

impl St {
    pub fn record_facts(&self) -> BTreeMap<String, RecordFacts> {
        self.records
            .iter()
            .map(|(k, r)| {
                (
                    k.clone(),
                    RecordFacts {
                        fw_ver: r.fw_ver.clone(),
                        build: r.build.clone(),
                        revision: r.chip.as_ref().map(|c| c.revision),
                    },
                )
            })
            .collect()
    }

    /// The journal file, when something is pending (README "When a journal is resolved").
    pub fn pending_journal(&self) -> Option<&Journal> {
        self.journal.as_ref().filter(|j| j.pending())
    }

    fn console(&self) -> bool {
        !rules::consoles(&self.bus).is_empty()
    }

    fn link_of(&self, dev: &str) -> Option<&LinkNow> {
        self.link.as_ref().filter(|l| l.facts.device_id == dev)
    }

    /// The keyboard `dev` now: linked, else as its record says.
    pub fn keyboard_of(&self, dev: &str) -> api::Keyboard {
        let facts = self.record_facts();
        match self.link_of(dev) {
            Some(l) => rules::from_link(&l.facts, &facts, self.console()),
            None => rules::from_record(dev, &facts, self.console()),
        }
    }

    /// `FwStatus.keyboard`: during a job always the job's keyboard; else the linked one, or the console's as
    /// README "Who the keyboard is" says.
    pub fn keyboard(&self) -> Option<api::Keyboard> {
        if let Some(j) = self.job.as_ref().filter(|j| j.shown || j.running) {
            return Some(self.keyboard_of(&j.view.device_id));
        }
        let facts = self.record_facts();
        let pending = self.pending_journal().map(|j| j.device_id.as_str());
        rules::identify(
            false,
            self.link.as_ref().map(|l| &l.facts),
            &self.bus,
            &facts,
            pending,
        )
    }

    /// The stored image of `sha256` as an `ImageInfo` of `source`.
    pub fn stored_info(&self, sha256: &str, source: SourceKind) -> Option<ImageInfo> {
        self.manifests
            .get(sha256)
            .and_then(|m| info_from_manifest(source, m, None))
    }

    /// The previous image cached for `dev` (README A4).
    pub fn previous_of(&self, dev: &str) -> Option<ImageInfo> {
        let sha = self.records.get(dev)?.previous_sha256.as_deref()?;
        self.stored_info(sha, SourceKind::Previous)
    }

    pub fn status(&self) -> FwStatus {
        let keyboard = self.keyboard();
        let previous = keyboard.as_ref().and_then(|k| self.previous_of(&k.device_id));
        let offer = rules::offer(
            self.bundled
                .as_ref()
                .map(|b| (b.version.as_str(), b.build.as_str())),
            keyboard.as_ref(),
        );
        FwStatus {
            v: 1,
            job: self
                .job
                .as_ref()
                .filter(|j| j.shown)
                .map(|j| j.view.clone()),
            recovery: self.recovery.clone(),
            bundled: self.bundled.clone(),
            previous,
            keyboard,
            offer,
        }
    }

    /// The SHA-256s the image store keeps: each record's previous and target, the pending journal's target.
    pub fn kept_images(&self) -> BTreeSet<String> {
        let mut keep: BTreeSet<String> = self
            .records
            .values()
            .flat_map(|r| [r.previous_sha256.clone(), r.target_sha256.clone()])
            .flatten()
            .collect();
        if let Some(j) = self.pending_journal() {
            keep.insert(j.target.sha256.clone());
        }
        if let Some(j) = self.job.as_ref().filter(|j| j.running) {
            keep.insert(j.view.target.sha256.clone());
        }
        keep
    }
}

/// An `ImageInfo` from an image's manifest (None when it lacks a required string).
pub(crate) fn info_from_manifest(
    source: SourceKind,
    m: &Manifest,
    path: Option<String>,
) -> Option<ImageInfo> {
    Some(ImageInfo {
        source,
        project: "m80fw".into(),
        version: m.version()?.to_string(),
        build: m.build()?.to_string(),
        sha256: m.sha256()?.to_string(),
        size: m.size()?,
        idf: m.idf().map(Into::into),
        built: m.built().map(Into::into),
        path,
    })
}

/// The facts I9 and I11 need from a checked image.
pub(crate) fn facts_of(img: &CheckedImage) -> ImageFacts {
    ImageFacts {
        version: img.manifest().version().map(Into::into),
        build: img.manifest().build().map(Into::into),
        rev_min: img.image().min_rev,
        rev_max: img.image().max_rev,
    }
}

/// The first `vN.M` in `s` (`last`: the last one).
fn rev_in(s: &str, last: bool) -> Option<String> {
    let mut words = s
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
        .filter(|w| {
            w.strip_prefix('v')
                .and_then(|r| r.split_once('.'))
                .is_some_and(|(a, b)| {
                    !a.is_empty()
                        && !b.is_empty()
                        && a.bytes().all(|x| x.is_ascii_digit())
                        && b.bytes().all(|x| x.is_ascii_digit())
                })
        });
    if last {
        words.next_back().map(Into::into)
    } else {
        words.next().map(Into::into)
    }
}

/// A refusal of the guard crate as a `Reason` to be: its kind and detail, and the placeholders its text needs.
pub(crate) fn guard_refusal(r: &m80_flash::Refusal, file_name: &str, manifest: Option<&Manifest>) -> Refusal {
    let out = Refusal::new(r.kind).detail(r.detail.clone());
    match r.kind {
        "image_too_large" => {
            let mb = r
                .detail
                .split("holds ")
                .nth(1)
                .and_then(|n| n.trim().parse::<u64>().ok())
                .map_or(u64::from(m80_flash::APP_MAX) >> 20, |n| n >> 20);
            out.val("max_mb", mb.to_string())
        }
        "manifest_missing" => Refusal::new("manifest_missing")
            .detail(format!("{file_name}.json not found"))
            .val("name", file_name),
        "manifest_mismatch" => {
            let fields = r
                .detail
                .strip_prefix("differs: ")
                .unwrap_or(&r.detail)
                .to_string();
            out.val("fields", fields)
        }
        "image_proto" => out
            .val(
                "image_proto",
                manifest
                    .and_then(|m| m.0.get("proto"))
                    .map_or_else(|| "?".into(), |p| p.to_string()),
            )
            .val("proto", PROTO.to_string()),
        "image_revision" => out.val("revision", rev_in(&r.detail, true).unwrap_or_else(|| "?".into())),
        "device_revision" => out.val("revision", rev_in(&r.detail, false).unwrap_or_else(|| "unknown".into())),
        _ => out,
    }
}

/// `-32010` with `data.kind`.
fn refused(kind: &str) -> ErrorObject {
    ErrorObject::new(api::FW_REFUSED, texts::error_message(kind)).with_data(json!({"kind": kind}))
}

/// `-32010` `refused` with every refusal; the message is the first one's text.
fn refused_with(reasons: Vec<Reason>) -> ErrorObject {
    let msg = reasons
        .first()
        .map_or_else(|| texts::error_message("refused").to_string(), |r| r.text.clone());
    ErrorObject::new(api::FW_REFUSED, msg).with_data(json!({"kind": "refused", "refusals": reasons}))
}

/// `-32602` naming the param.
fn bad_param(b: rules::BadParam) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, format!("invalid params: {}", b.0)).with_data(json!({"key": b.0}))
}

/// What a source's image turned out to be.
#[derive(Debug)]
pub(crate) struct SourceImage {
    pub check: ImageCheck,
    pub image: Option<CheckedImage>,
    pub info: Option<ImageInfo>,
}

/// `fw.check`'s answer before it is a `FwCheck`, and what `fw.start` creates the job from.
#[derive(Debug)]
pub(crate) struct Evaluation {
    pub out: rules::CheckOutput,
    pub image: Option<CheckedImage>,
    pub info: Option<ImageInfo>,
}

/// Shared by the feature, its tasks and the job.
pub(crate) struct Inner {
    pub env: FwEnv,
    pub store: Store,
    pub available: bool,
    st: Mutex<St>,
    /// The last status sent, with its number (the subscribers skip what they have).
    sent: Mutex<(u64, Option<FwStatus>)>,
    tx: broadcast::Sender<(u64, FwStatus)>,
    dirty: Notify,
    /// Bumped on every change a job may wait for (the link, a cancel, a retry, a finished job).
    kick: watch::Sender<u64>,
    loaded: watch::Sender<bool>,
    sink: OnceLock<Arc<dyn ProblemSink>>,
    start_lock: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("env", &self.env)
            .field("available", &self.available)
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    pub fn st(&self) -> MutexGuard<'_, St> {
        lock(&self.st)
    }

    /// Sends the status now when it differs from the last one sent. Never called while `st` is locked.
    pub fn publish_now(&self) -> (u64, FwStatus) {
        let mut sent = lock(&self.sent);
        let s = self.st().status();
        if sent.1.as_ref() != Some(&s) {
            sent.0 += 1;
            sent.1 = Some(s.clone());
            let _ = self.tx.send((sent.0, s.clone()));
            // whoever waits for a change of the job (fw.cancel, fw.retry) looks again
            self.kick();
        }
        (sent.0, s)
    }

    /// Sends the status within [`COALESCE`] (changes meanwhile are sent as one).
    pub fn publish_soon(&self) {
        self.dirty.notify_one();
    }

    /// Wakes whatever waits on the feature's state (the job).
    pub fn kick(&self) {
        self.kick.send_modify(|n| *n = n.wrapping_add(1));
    }

    pub fn subscribe_kick(&self) -> watch::Receiver<u64> {
        self.kick.subscribe()
    }

    pub fn sink(&self) -> Option<&Arc<dyn ProblemSink>> {
        self.sink.get()
    }

    async fn wait_loaded(&self) {
        let mut rx = self.loaded.subscribe();
        let _ = rx.wait_for(|l| *l).await;
    }

    /// Runs `f` on the blocking pool.
    pub async fn blocking<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> T {
        tokio::task::spawn_blocking(f)
            .await
            .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
    }

    /// Lists the bus (on the blocking pool) and keeps the listing; None when listing failed (logged).
    pub async fn list_bus(&self) -> Option<Vec<PortEntry>> {
        let ports = self.env.ports.clone();
        match self.blocking(move || ports.list()).await {
            Ok(l) => {
                self.set_bus(l.clone());
                Some(l)
            }
            Err(e) => {
                tracing::warn!(error = %e, "fw: the USB ports cannot be listed");
                None
            }
        }
    }

    /// Keeps a listing the job or a poll made.
    pub fn set_bus(&self, l: Vec<PortEntry>) {
        let changed = {
            let mut st = self.st();
            let changed = st.bus != l;
            st.bus = l;
            changed
        };
        if changed {
            self.publish_soon();
        }
    }

    /// Writes the journal file (blocking pool); a failure is logged (the job goes on: the journal is its
    /// memory of the state, not a condition of the write).
    pub async fn write_journal(&self, j: Journal) {
        let store = self.store.clone();
        if let Err(e) = self.blocking(move || store.write_journal(&j)).await {
            tracing::error!(error = %e, "fw: the journal could not be written");
        }
    }

    /// Writes `dev`'s record as it is now (blocking pool).
    pub async fn write_record(&self, dev: &str) {
        let Some(r) = self.st().records.get(dev).cloned() else {
            return;
        };
        let store = self.store.clone();
        if let Err(e) = self.blocking(move || store.write_record(&r)).await {
            tracing::warn!(error = %e, "fw: a keyboard record could not be written");
        }
    }

    /// Removes the stored images nothing keeps.
    pub async fn retain(&self) {
        let keep = self.st().kept_images();
        let store = self.store.clone();
        let k = keep.clone();
        self.blocking(move || store.retain(&k)).await;
        let mut st = self.st();
        st.manifests.retain(|k, _| keep.contains(k));
    }

    pub fn set_problem(&self, id: &'static str, severity: Severity, title: &str, detail: String) {
        if let Some(s) = self.sink() {
            s.set(NewProblem {
                id,
                severity,
                title: title.into(),
                detail,
                action: Some(ProblemAction {
                    kind: ActionKind::Open,
                    target: "device".into(),
                    params: None,
                    label: texts::OPEN_DEVICE.into(),
                }),
            });
        }
    }

    pub fn clear_problem(&self, id: &'static str) {
        if let Some(s) = self.sink() {
            s.clear(id);
        }
    }

    /// Sets `fw.recovery` for a write that did not verify.
    pub fn set_recovery_problem(&self) {
        self.set_problem(RECOVERY, Severity::Error, texts::RECOVERY_TITLE, texts::RECOVERY_DETAIL.into());
    }

    /// Sets `fw.unconfirmed` after a `stopped` result of `kind` (`unconfirmed`, `unconfirmed_no_previous`,
    /// `not_started`).
    pub fn set_unconfirmed_problem(&self, kind: &str, version: &str, previous: Option<&str>) {
        self.set_problem(
            UNCONFIRMED,
            Severity::Warning,
            texts::UNCONFIRMED_TITLE,
            texts::unconfirmed_detail(kind, version, previous),
        );
    }

    // ---- the source's image -------------------------------------------------------------------------------------

    /// Reads and checks (I1–I8) the image of `source` and its manifest; the keyboard `previous` belongs to is
    /// `previous_of` (the current keyboard).
    async fn source_image(&self, source: &Source, previous_of: Option<String>) -> SourceImage {
        let missing = SourceImage {
            check: ImageCheck::Missing,
            image: None,
            info: None,
        };
        let (path, man_path, kind, file_path) = match source {
            Source::Bundled => {
                let Some(d) = self.env.bundled_dir.clone() else {
                    return missing;
                };
                let p = d.join(BUNDLED_NAME);
                if !p.exists() {
                    return missing;
                }
                (p.clone(), image::manifest_path(&p), SourceKind::Bundled, None)
            }
            Source::File { path } => {
                let p = PathBuf::from(path);
                (p.clone(), image::manifest_path(&p), SourceKind::File, Some(path.clone()))
            }
            Source::Recovery => {
                let sha = self.st().pending_journal().map(|j| j.target.sha256.clone());
                let Some(sha) = sha else {
                    return missing;
                };
                let (bin, man) = self.store.image_paths(&sha);
                (bin, man, SourceKind::Recovery, None)
            }
            Source::Previous => {
                let sha = previous_of.and_then(|d| self.st().records.get(&d)?.previous_sha256.clone());
                let Some(sha) = sha else {
                    return missing;
                };
                let (bin, man) = self.store.image_paths(&sha);
                (bin, man, SourceKind::Previous, None)
            }
        };
        if matches!(kind, SourceKind::Recovery | SourceKind::Previous) && !path.exists() {
            tracing::warn!(path = %path.display(), "fw: a stored image is missing");
            return missing;
        }
        let name = path
            .file_name()
            .map_or_else(|| BUNDLED_NAME.to_string(), |n| n.to_string_lossy().into_owned());
        let checked = self
            .blocking(move || {
                let bytes = match image::read_image_file(&path) {
                    Ok(b) => b,
                    Err(r) => return Err(Box::new((vec![r], None, None))),
                };
                let manifest = image::read_manifest_file(&man_path);
                match image::check_image(bytes.clone(), manifest.as_ref(), PROTO) {
                    Ok(img) => Ok(img),
                    Err(rs) => {
                        let parsed = image::parse_app_image(&bytes).ok();
                        Err(Box::new((rs, parsed, manifest)))
                    }
                }
            })
            .await;
        match checked {
            Ok(img) => {
                let info = info_from_manifest(kind, img.manifest(), file_path);
                SourceImage {
                    check: ImageCheck::Accepted(facts_of(&img)),
                    image: Some(img),
                    info,
                }
            }
            Err(refused) => {
                let (rs, parsed, manifest) = *refused;
                let refusals = rs
                    .iter()
                    .map(|r| guard_refusal(r, &name, manifest.as_ref()))
                    .collect();
                let facts = parsed.map(|img| ImageFacts {
                    version: img.desc.as_ref().map(|d| d.version.clone()),
                    build: manifest.as_ref().and_then(|m| m.build()).map(Into::into),
                    rev_min: img.min_rev,
                    rev_max: img.max_rev,
                });
                SourceImage {
                    check: ImageCheck::Refused { facts, refusals },
                    image: None,
                    info: None,
                }
            }
        }
    }

    /// `fw.check` for `source` now: the image, the bus, the link, the records, a pending recovery.
    async fn evaluate(&self, source: &Source) -> Evaluation {
        let ports = self.list_bus().await.unwrap_or_default();
        let previous_of = {
            let st = self.st();
            let facts = st.record_facts();
            let pending = st.pending_journal().map(|j| j.device_id.clone());
            rules::identify(
                false,
                st.link.as_ref().map(|l| &l.facts),
                &ports,
                &facts,
                pending.as_deref(),
            )
            .map(|k| k.device_id)
        };
        let img = self.source_image(source, previous_of).await;
        let st = self.st();
        let facts = st.record_facts();
        let link = st.link.as_ref().map(|l| l.facts.clone());
        let pending = st.pending_journal().map(|j| j.device_id.clone());
        let out = rules::check(&CheckInput {
            source,
            image: img.check,
            link: link.as_ref(),
            ports: &ports,
            records: &facts,
            recovery: pending.as_deref(),
        });
        Evaluation {
            out,
            image: img.image,
            info: img.info,
        }
    }

    /// `image` is null when the source has none or I1–I8 refused it (ipc.md `FwCheck`).
    fn fw_check(source: Source, ev: &Evaluation) -> FwCheck {
        FwCheck {
            source,
            image: ev.info.clone(),
            keyboard: ev.out.keyboard.clone(),
            verdict: ev.out.verdict,
            route: ev.out.route,
            refusals: ev.out.refusals.iter().map(Refusal::reason).collect(),
            notes: ev.out.notes.iter().map(|n| n.to_string()).collect(),
        }
    }

    // ---- the methods --------------------------------------------------------------------------------------------

    async fn check_rpc(&self, params: Option<Value>) -> RpcResult {
        let source = rules::source_param(params.as_ref().and_then(|p| p.get("source"))).map_err(bad_param)?;
        let ev = self.evaluate(&source).await;
        to_json(Inner::fw_check(source, &ev))
    }

    async fn start_rpc(self: &Arc<Self>, h: &ServiceHandle, params: Option<Value>) -> RpcResult {
        let p = rules::start_params(params.as_ref()).map_err(bad_param)?;
        let _one = self.start_lock.lock().await;
        if !self.available {
            return Err(refused("unavailable"));
        }
        if self.st().job.as_ref().is_some_and(|j| j.running) {
            return Err(refused("busy"));
        }
        if (self.env.locked)() {
            tracing::info!("fw: fw.start refused: the computer is locked");
            return Err(refused("locked"));
        }
        let ev = self.evaluate(&p.source).await;
        let mut refusals = ev.out.refusals.clone();
        if refusals.is_empty() {
            let kb = ev.out.keyboard.as_ref().map(|k| k.device_id.clone()).unwrap_or_default();
            let sha = ev.info.as_ref().map(|i| i.sha256.clone()).unwrap_or_default();
            if p.confirm.sha256 != sha || p.confirm.device_id != kb {
                refusals.push(Refusal::new("confirm_mismatch").detail(format!(
                    "confirmed {} on {}; the job finds {sha} on {kb}",
                    p.confirm.sha256, p.confirm.device_id
                )));
            }
            if ev.out.verdict == Verdict::Older && !p.confirm.allow_older {
                let version = ev.info.as_ref().map(|i| i.version.clone()).unwrap_or_default();
                let installed = ev
                    .out
                    .keyboard
                    .as_ref()
                    .and_then(|k| k.fw_ver.clone())
                    .unwrap_or_default();
                refusals.push(
                    Refusal::new("older")
                        .val("version", version)
                        .val("installed", installed),
                );
            }
        }
        if !refusals.is_empty() {
            let reasons: Vec<Reason> = refusals.iter().map(Refusal::reason).collect();
            tracing::info!(refusals = ?reasons.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
                "fw: fw.start refused");
            return Err(refused_with(reasons));
        }
        let job_id = job::create(self, h, p, ev);
        to_json(api::StartResult { job_id })
    }

    /// The job `job_id` names (the current or last one), or `no_job`.
    fn job_named(st: &St, job_id: u64) -> Result<&Job, ErrorObject> {
        st.job
            .as_ref()
            .filter(|j| j.view.job_id == job_id)
            .ok_or_else(|| refused("no_job"))
    }

    /// Waits until `done` holds for the current job (or the service ends).
    async fn wait_job(&self, done: impl Fn(&Job) -> bool) {
        let mut kick = self.subscribe_kick();
        loop {
            if self.st().job.as_ref().is_none_or(&done) {
                return;
            }
            if kick.changed().await.is_err() {
                return;
            }
        }
    }

    async fn cancel_rpc(&self, params: Option<Value>) -> RpcResult {
        let id = rules::job_param(params.as_ref()).map_err(bad_param)?;
        {
            let mut st = self.st();
            let job = Inner::job_named(&st, id)?;
            if !job.running {
                return Err(refused("bad_state"));
            }
            rules::cancel_answer(job.view.stage).map_err(refused)?;
            if let Some(j) = st.job.as_mut() {
                j.cancel = true;
            }
        }
        tracing::info!(job_id = id, "fw: cancel accepted");
        self.kick();
        self.wait_job(|j| !j.running || j.view.job_id != id).await;
        to_json(self.publish_now().1)
    }

    async fn retry_rpc(&self, params: Option<Value>) -> RpcResult {
        let id = rules::job_param(params.as_ref()).map_err(bad_param)?;
        {
            let mut st = self.st();
            let job = Inner::job_named(&st, id)?;
            if !job.running || job.view.waiting_for != Some(api::WaitingFor::Retry) {
                return Err(refused("bad_state"));
            }
            if let Some(j) = st.job.as_mut() {
                j.retry = true;
            }
        }
        self.kick();
        self.wait_job(|j| {
            !j.running || j.view.job_id != id || j.view.waiting_for != Some(api::WaitingFor::Retry)
        })
        .await;
        to_json(self.publish_now().1)
    }

    async fn dismiss_rpc(&self, params: Option<Value>) -> RpcResult {
        let id = rules::job_param(params.as_ref()).map_err(bad_param)?;
        {
            let mut st = self.st();
            let job = Inner::job_named(&st, id)?;
            if job.running {
                return Err(refused("bad_state"));
            }
            if let Some(j) = st.job.as_mut() {
                j.shown = false;
            }
        }
        to_json(self.publish_now().1)
    }

    // ---- the link -----------------------------------------------------------------------------------------------

    fn link_now(info: &LinkInfo) -> LinkNow {
        let build = info.info.as_ref().and_then(|i| {
            i.extra
                .iter()
                .find(|(k, _)| k == "build")
                .and_then(|(_, v)| v.as_text())
                .map(Into::into)
        });
        LinkNow {
            facts: LinkFacts {
                device_id: m80_proto::to_hex(&info.device.device_id.0),
                fw: info.device.fw.clone(),
                fw_ver: info.device.fw_ver.clone(),
                build,
            },
            boot_id: info.boot_id,
            boot_count: info.info.as_ref().and_then(|i| i.boot_count),
            proto: info.device.proto,
            generation: info.generation,
        }
    }

    fn on_linked(self: &Arc<Self>, info: &Arc<LinkInfo>) {
        let link = Inner::link_now(info);
        tracing::info!(device = %link.facts.device_id, fw = %link.facts.fw, fw_ver = %link.facts.fw_ver,
            build = ?link.facts.build, boot_count = ?link.boot_count, "fw: linked");
        {
            let mut st = self.st();
            st.link = Some(link);
            if st.job.as_ref().is_none_or(|j| !j.running) {
                // a listing from before the link may show the console of the keyboard's previous state
                st.bus.clear();
            }
        }
        self.kick();
        if *self.loaded.borrow() {
            let me = self.clone();
            tokio::spawn(async move { me.after_link().await });
        }
        self.publish_soon();
    }

    fn on_unlinked(&self) {
        self.st().link = None;
        self.kick();
        self.publish_soon();
    }

    /// What a link with an m80fw keyboard changes (README "When the app or the service dies"): its record, and a
    /// pending journal of that keyboard (an interrupted write is repaired; a start is confirmed by `boot_count` 0).
    async fn after_link(self: &Arc<Self>) {
        let Some(link) = self.st().link.clone() else {
            return;
        };
        if link.facts.fw != "m80fw" {
            return;
        }
        let dev = link.facts.device_id.clone();
        {
            let mut st = self.st();
            let now = now_ms();
            let r = st
                .records
                .entry(dev.clone())
                .or_insert_with(|| KeyboardRecord::new(&dev, now));
            r.last_linked_ms = now;
            r.fw_ver = Some(link.facts.fw_ver.clone());
            r.build = link.facts.build.clone();
        }
        self.write_record(&dev).await;
        self.publish_soon();
        self.resolve_on_link(&link).await;
    }

    /// A pending journal of the linked keyboard that no running job owns.
    fn journal_for_link(&self, dev: &str) -> Option<Journal> {
        let st = self.st();
        if st.job.as_ref().is_some_and(|j| j.running && j.owns_file) {
            return None;
        }
        st.pending_journal().filter(|j| j.device_id == dev).cloned()
    }

    async fn resolve_on_link(self: &Arc<Self>, link: &LinkNow) {
        let dev = &link.facts.device_id;
        // fw.recovery: cleared when that keyboard links running m80fw (repaired elsewhere)
        let had_recovery = {
            let mut st = self.st();
            let hit = st.recovery.as_ref().is_some_and(|r| &r.device_id == dev);
            if hit {
                st.recovery = None;
            }
            hit
        };
        if had_recovery {
            tracing::info!(device = %dev, "fw: the keyboard links running m80fw: the recovery is no longer needed");
            self.clear_problem(RECOVERY);
        }
        let Some(mut j) = self.journal_for_link(dev) else {
            if had_recovery {
                self.publish_now();
            }
            return;
        };
        let outcome = j.result.as_ref().map(|r| r.outcome);
        match outcome {
            Some(Outcome::WriteInterrupted) => {
                j.resolved = true;
                self.resolved(j, None).await;
            }
            Some(Outcome::Stopped) if link.boot_count == Some(0) => {
                self.confirmed(j, link).await;
            }
            _ => {}
        }
    }

    /// The keyboard of a pending `stopped` journal confirmed a start (INFO `boot_count` 0 while linked running
    /// m80fw): resolved; a `not_confirmed_after_restart` of the target's build becomes `updated`.
    async fn confirmed(self: &Arc<Self>, mut j: Journal, link: &LinkNow) {
        j.resolved = true;
        let mut became = None;
        if j.result.as_ref().is_some_and(|r| r.kind == "not_confirmed_after_restart")
            && link.facts.build.as_deref() == Some(j.target.build.as_str())
        {
            let at = now_ms();
            j.result = Some(JResult {
                outcome: Outcome::Updated,
                code: 0,
                kind: "updated".into(),
                at_ms: at,
            });
            became = Some(JobResult {
                outcome: Outcome::Updated,
                code: 0,
                written: api::Written::Yes,
                reason: texts::reason("updated", None, &[("version", j.target.version.clone())]),
                refusals: vec![],
                ended_ms: at,
            });
        }
        tracing::info!(job_id = j.job_id, "fw: the keyboard confirmed a start; the journal is resolved");
        let clear = {
            let st = self.st();
            st.unconfirmed.as_deref() == Some(j.device_id.as_str())
        };
        if clear {
            self.st().unconfirmed = None;
            self.clear_problem(UNCONFIRMED);
        }
        self.resolved(j, became).await;
    }

    /// Writes a resolved journal, updates the restored job's result (when not dismissed), retains the store and
    /// publishes.
    async fn resolved(self: &Arc<Self>, j: Journal, became: Option<JobResult>) {
        {
            let mut st = self.st();
            if let (Some(job), Some(res)) = (st.job.as_mut(), became) {
                if !job.running && job.view.job_id == j.job_id {
                    job.view.result = Some(res);
                }
            }
            st.journal = Some(j.clone());
        }
        self.write_journal(j).await;
        self.retain().await;
        self.publish_now();
    }

    // ---- start-up -----------------------------------------------------------------------------------------------

    /// Reads the files and applies README's start-up table (`fixtures/startup_cases.json`).
    async fn load(self: &Arc<Self>) {
        let store = self.store.clone();
        let bundled_dir = self.env.bundled_dir.clone();
        let started = now_ms();
        let (records, manifests, journal, bundled) = self
            .blocking(move || {
                let records = store.read_records();
                let manifests = store.manifests();
                let journal = store.read_journal(started);
                let bundled = bundled_dir.map(|d| d.join(BUNDLED_NAME)).filter(|p| p.exists()).and_then(|p| {
                    match image::check_image_file(&p, PROTO) {
                        Ok(img) => info_from_manifest(SourceKind::Bundled, img.manifest(), None),
                        Err(rs) => {
                            tracing::warn!(path = %p.display(), refusals = ?rs, "fw: the bundled image is not accepted");
                            None
                        }
                    }
                });
                (records, manifests, journal, bundled)
            })
            .await;
        match &bundled {
            Some(b) => tracing::info!(version = %b.version, build = %b.build, "fw: the bundled image"),
            None => tracing::info!("fw: no bundled image"),
        }
        let journal = match journal {
            JournalRead::Ok(j) => Some(*j),
            JournalRead::Bad(p) => {
                tracing::warn!(kept = %p.display(), "fw: the journal was unreadable; nothing is recovered");
                None
            }
            JournalRead::None => None,
        };
        {
            let mut st = self.st();
            st.records = records;
            st.manifests = manifests;
            st.bundled = bundled;
            st.last_job_id = journal.as_ref().map_or(0, |j| j.job_id);
            st.journal = journal.clone();
        }
        if let Some(j) = journal {
            self.startup_journal(j, started).await;
        }
        self.loaded.send_replace(true);
        self.kick();
        self.publish_now();
        if self.st().link.is_some() {
            self.after_link().await;
        }
    }

    /// The restored job of a journal (shown with its result; README "When the app or the service dies").
    fn restored(&self, j: &Journal, res: &JResult, detail: Option<&str>) -> Job {
        let st = self.st();
        let target = st.stored_info(&j.target.sha256, j.source).unwrap_or(ImageInfo {
            source: j.source,
            project: "m80fw".into(),
            version: j.target.version.clone(),
            build: j.target.build.clone(),
            sha256: j.target.sha256.clone(),
            size: j.target.size,
            idf: None,
            built: None,
            path: None,
        });
        let previous = j.previous.as_ref().map(|p| p.version.clone());
        let vals: Vec<(&str, String)> = match res.kind.as_str() {
            "updated" => vec![("version", j.target.version.clone())],
            "unconfirmed" => vec![("previous", previous.unwrap_or_else(|| "?".into()))],
            "other_build" => vec![("build", "unknown".into()), ("expected", j.target.build.clone())],
            _ => vec![],
        };
        let (code, written) = texts::outcome_code(res.outcome);
        let reason = texts::reason(&res.kind, detail, &vals);
        Job {
            view: FwJob {
                job_id: j.job_id,
                dry_run: j.dry_run,
                source: j.source,
                target,
                device_id: j.device_id.clone(),
                from: j.from.clone(),
                route: j.route,
                stage: Stage::Finished,
                since_ms: res.at_ms,
                started_ms: j.started_ms(),
                progress: None,
                waiting_for: None,
                attempt: 0,
                cancellable: false,
                retry_reason: None,
                result: Some(JobResult {
                    outcome: res.outcome,
                    code,
                    written,
                    reason,
                    refusals: vec![],
                    ended_ms: res.at_ms,
                }),
            },
            shown: true,
            running: false,
            cancel: false,
            retry: false,
            journal: j.clone(),
            owns_file: true,
        }
    }

    async fn startup_journal(self: &Arc<Self>, mut j: Journal, started: u64) {
        if j.resolved {
            return;
        }
        let mut detail = None;
        let mut write = false;
        if j.result.is_none() {
            let (outcome, kind, resolved) = match j.stage {
                JStage::Writing | JStage::Verifying => (Outcome::WriteInterrupted, "ended_while_writing", false),
                JStage::Written => (Outcome::Stopped, "not_confirmed_after_restart", false),
                _ => (Outcome::NotFlashed, "ended_before_write", true),
            };
            detail = Some(format!(
                "the journal said {:?} at start",
                serde_json::to_value(j.stage).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
            ));
            j.result = Some(JResult {
                outcome,
                code: texts::outcome_code(outcome).0,
                kind: kind.into(),
                at_ms: started,
            });
            j.resolved = resolved;
            write = true;
        }
        let Some(res) = j.result.clone() else {
            return;
        };
        tracing::warn!(job_id = j.job_id, stage = ?j.stage, outcome = ?res.outcome, kind = %res.kind,
            "fw: the last job did not finish while this service ran");
        let job = self.restored(&j, &res, detail.as_deref());
        let recovery = (res.outcome == Outcome::WriteInterrupted).then(|| {
            let st = self.st();
            Recovery {
                device_id: j.device_id.clone(),
                job_id: j.job_id,
                since_ms: res.at_ms,
                stage: if j.stage == JStage::Verifying {
                    Stage::Verifying
                } else {
                    Stage::Writing
                },
                image: st
                    .stored_info(&j.target.sha256, SourceKind::Recovery)
                    .unwrap_or_else(|| ImageInfo {
                        source: SourceKind::Recovery,
                        ..job.view.target.clone()
                    }),
            }
        });
        let unconfirmed = res.outcome == Outcome::Stopped
            && matches!(res.kind.as_str(), "unconfirmed" | "unconfirmed_no_previous" | "not_started");
        {
            let mut st = self.st();
            st.journal = Some(j.clone());
            st.job = Some(job);
            if let Some(r) = recovery.clone() {
                st.recovery = Some(r);
            }
            if unconfirmed {
                st.unconfirmed = Some(j.device_id.clone());
            }
        }
        if recovery.is_some() {
            self.set_recovery_problem();
        }
        if unconfirmed {
            let prev = j.previous.as_ref().map(|p| p.version.clone());
            self.set_unconfirmed_problem(&res.kind, &j.target.version, prev.as_deref());
        }
        if write {
            self.write_journal(j).await;
        }
    }

    /// The feature's own task: start-up, the coalesced notifications, the bus while it matters, pending
    /// confirmations.
    async fn run(self: Arc<Self>, h: ServiceHandle) {
        let shutdown = h.shutdown_token();
        match problems(&h).register("fw", &[RECOVERY, UNCONFIRMED]) {
            Ok(s) => {
                let _ = self.sink.set(s);
            }
            Err(e) => tracing::warn!(error = %e, "fw: the problems fw.recovery and fw.unconfirmed are not reported"),
        }
        // the files (and the bundled image's hash) are read on the blocking pool; a stop meanwhile is not held up
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = self.load() => {}
        }
        let flusher = {
            let me = self.clone();
            let shutdown = shutdown.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = shutdown.cancelled() => return,
                        _ = me.dirty.notified() => {}
                    }
                    tokio::select! {
                        _ = shutdown.cancelled() => return,
                        _ = tokio::time::sleep(COALESCE) => {}
                    }
                    me.publish_now();
                }
            })
        };
        let mut kick = self.subscribe_kick();
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = kick.changed() => {}
                _ = tokio::time::sleep(BUS_POLL) => {}
            }
            if self.poll_bus_now() {
                self.list_bus().await;
            }
            self.confirm_pending(&h).await;
        }
        flusher.abort();
    }

    /// The bus is listed while no job runs, the link is down, and this computer knows a keyboard or a journal is
    /// pending (its console on the bus matters: safe mode, flash mode, a slot that does not start).
    fn poll_bus_now(&self) -> bool {
        if !self.available {
            return false;
        }
        let st = self.st();
        st.job.as_ref().is_none_or(|j| !j.running)
            && st.link.is_none()
            && (!st.records.is_empty() || st.pending_journal().is_some())
    }

    /// A pending `stopped` journal of the linked keyboard asks it (at most every 5 s) whether its start is
    /// confirmed.
    async fn confirm_pending(self: &Arc<Self>, h: &ServiceHandle) {
        let (link, due) = {
            let st = self.st();
            let Some(link) = st.link.clone() else {
                return;
            };
            let due = st.confirm_asked.is_none_or(|t| t.elapsed() >= CONFIRM_POLL);
            (link, due)
        };
        let Some(j) = self.journal_for_link(&link.facts.device_id) else {
            return;
        };
        if link.facts.fw != "m80fw" || j.result.as_ref().map(|r| r.outcome) != Some(Outcome::Stopped) || !due {
            return;
        }
        self.st().confirm_asked = Some(tokio::time::Instant::now());
        match tokio::time::timeout(Duration::from_secs(5), h.link().call(&InfoReq)).await {
            Ok(Ok(info)) if info.boot_count == Some(0) => {
                let now = self.st().link.clone();
                if let Some(now) = now.filter(|n| n.facts.device_id == link.facts.device_id) {
                    self.confirmed(j, &now).await;
                }
            }
            Ok(Ok(info)) => tracing::debug!(boot_count = ?info.boot_count, "fw: the start is not confirmed yet"),
            Ok(Err(e)) => tracing::debug!(error = %e, "fw: INFO failed"),
            Err(_) => tracing::debug!("fw: INFO timed out"),
        }
    }
}

/// The fw feature.
#[derive(Debug)]
pub struct FwFeature {
    inner: Arc<Inner>,
}

impl FwFeature {
    fn new(env: FwEnv) -> FwFeature {
        let available = !env.is_inert();
        let store = Store::new(env.data_dir.clone());
        FwFeature {
            inner: Arc::new(Inner {
                env,
                store,
                available,
                st: Mutex::new(St::default()),
                sent: Mutex::new((0, None)),
                tx: broadcast::channel(256).0,
                dirty: Notify::new(),
                kick: watch::channel(0).0,
                loaded: watch::channel(false).0,
                sink: OnceLock::new(),
                start_lock: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// `<data dir>/fw/`: the journal, the keyboard records and the image store (the isolation guard of the tests
    /// reads it).
    pub fn data_dir(&self) -> &Path {
        &self.inner.env.data_dir
    }

    /// The status now (what `fw.status` answers), once the start-up has read the files.
    pub async fn status(&self) -> FwStatus {
        self.inner.wait_loaded().await;
        self.inner.st().status()
    }
}

impl Feature for FwFeature {
    fn name(&self) -> &'static str {
        "fw"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        Some(tokio::spawn(self.inner.clone().run(h)))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        self.inner.on_linked(info);
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        self.inner.on_unlinked();
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::FW_STATUS,
            method::FW_CHECK,
            method::FW_START,
            method::FW_CANCEL,
            method::FW_RETRY,
            method::FW_DISMISS,
        ]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        m: &'a str,
        params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            let inner = &self.inner;
            inner.wait_loaded().await;
            match m {
                method::FW_STATUS => to_json(inner.st().status()),
                method::FW_CHECK => inner.check_rpc(params).await,
                method::FW_START => inner.start_rpc(h, params).await,
                method::FW_CANCEL => inner.cancel_rpc(params).await,
                method::FW_RETRY => inner.retry_rpc(params).await,
                method::FW_DISMISS => inner.dismiss_rpc(params).await,
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        let inner = self.inner.clone();
        let mut rx = inner.tx.subscribe();
        Some(tokio::spawn(async move {
            inner.wait_loaded().await;
            // at once on subscribe: the status now (sent to everyone if it is news)
            let (mut seq, mut last) = inner.publish_now();
            if out.send(notification_line(notify::FW, &last)).await.is_err() {
                return;
            }
            loop {
                let next = match rx.recv().await {
                    Ok((n, s)) => {
                        if n <= seq {
                            continue;
                        }
                        seq = n;
                        s
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let (n, s) = inner.publish_now();
                        seq = n;
                        s
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                if next == last {
                    continue;
                }
                last = next;
                if out.send(notification_line(notify::FW, &last)).await.is_err() {
                    return;
                }
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_in_the_guards_details() {
        assert_eq!(rev_in("the image runs on v2.0..v2.99, the chip is v1.3", true).as_deref(), Some("v1.3"));
        assert_eq!(rev_in("revision v1.0, the keyboard record says v1.3", false).as_deref(), Some("v1.0"));
        assert_eq!(rev_in("the chip revision could not be read", false), None);
    }

    #[test]
    fn guard_refusals_get_their_placeholders() {
        let r = guard_refusal(&m80_flash::Refusal::new("manifest_mismatch", "differs: v, size"), "x.bin", None);
        assert_eq!(r.reason().text, "The manifest does not belong to this image (v, size).");
        let r = guard_refusal(&m80_flash::Refusal::new("manifest_missing", "no manifest"), "m80fw.bin", None);
        assert_eq!(r.reason().text, "The firmware\u{2019}s manifest (m80fw.bin.json) is missing.");
        assert_eq!(r.reason().detail.as_deref(), Some("m80fw.bin.json not found"));
        let r = guard_refusal(&m80_flash::Refusal::new("image_too_large", "5242881 bytes; at most 5242880"), "x", None);
        assert_eq!(r.reason().text, "This firmware is larger than the keyboard\u{2019}s space for it (5 MB).");
        let m = Manifest(json!({"proto": 2}));
        let r = guard_refusal(&m80_flash::Refusal::new("image_proto", "manifest proto 2"), "x", Some(&m));
        assert_eq!(r.reason().text, "This firmware speaks app protocol 2; this app speaks 1.");
        let r = guard_refusal(
            &m80_flash::Refusal::new("device_revision", "the chip revision could not be read"),
            "x",
            None,
        );
        assert_eq!(r.reason().text, "The keyboard\u{2019}s chip revision cannot be used (unknown).");
    }

    /// The empty status is the contract's idle status without a keyboard.
    #[test]
    fn the_empty_status() {
        let v = serde_json::to_value(St::default().status()).unwrap();
        assert_eq!(
            v,
            json!({"v": 1, "job": null, "recovery": null, "bundled": null, "previous": null,
                   "keyboard": null, "offer": "none"})
        );
    }

    #[test]
    fn unavailable_is_the_contracts_error() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/fw-update/fixtures/ipc_fw_error_unavailable.json");
        let f: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(refused("unavailable")).unwrap(), f["error"]);
    }
}
