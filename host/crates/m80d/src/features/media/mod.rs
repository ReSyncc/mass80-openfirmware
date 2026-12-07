//! media — now playing on the keyboard's Home (`docs/contracts/media/`, IPC `host/docs/ipc/media.md`).
//!
//! * [`source`]: the [`MediaSource`] seam; the sources are [`macos`] (the perl-hosted read helper of
//!   crate `m80-np-helper`, presence and commands through MediaRemote, the automatic fallback),
//!   [`windows`] (GSMTC), [`fake`] (`[media] source = "fake"`), [`source::NoSource`] and tests' own
//!   (injected as `Box<dyn MediaSource>`, e.g. [`testing::ScriptedSource`]);
//! * the controller: the form ([`form`]), when STATE is sent on channel 8, the artwork
//!   ([`artwork`]: processed with `m80-image`, uploaded to `/cache/media/` through channel 2),
//!   `media.get` and the `media` notification;
//! * commands from the keyboard (channel 8 COMMAND) and `media.command`, one at a time in arrival
//!   order, answered within 2 s of reaching the source;
//! * the on/off is the Home layout's `media` ([`crate::features::home::layout`]; tests inject a
//!   [`HomeLayoutWatch`]), the lock the power feature's user state.
//!
//! Privacy (README "Privacy"): nothing is read while media is off (the source is stopped); titles,
//! artists and albums never appear in logs at `info` or above (`debug` gives their lengths); the
//! artwork's raw bytes never leave the computer. Files of its own: `<data dir>/media/np_helper.dylib`
//! (macOS, the read helper; tests inject [`MediaDataDir`]).

pub mod artwork;
mod b64;
pub mod config;
mod controller;
pub mod fake;
pub mod form;
pub mod helper;
pub mod labels;
pub mod macos;
#[cfg(target_os = "macos")]
mod macos_sys;
pub mod source;
pub mod testing;
pub mod windows;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use m80_ipc::api::media::{self as api, method, notify, reason as ipc_reason};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::{IncomingRequest, LinkInfo};
use m80_proto::chan::media::{self as chan, reason as wire_reason, CommandReq, CommandRsp};
use m80_proto::msg::ErrorCode;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::feature::{
    method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    NotifySink, RpcResult,
};
use crate::features::home::HomeLayout;
use crate::service::ServiceHandle;
use artwork::Processed;
use config::{MediaSection, SourceKind};
use controller::{Controller, CtlMsg};
use source::{Can, Command, Level, MediaSource, NoSource, SourceError};

pub use controller::significant;
pub use source::{NowPlaying, SourceEvent};

/// The `[media]` config section ([`config`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "media",
    validate: config::validate_section,
});

/// A command reaches the source for at most this long (then `no reply`).
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);
/// A keyboard's COMMAND is answered at most this long after it arrived (channel.md "Service rules"),
/// also when it waited behind another: the source then gets what is left of it.
pub const ANSWER_WITHIN: Duration = Duration::from_millis(2_900);

/// The feature's data directory (default `<data dir>/media`, where the macOS read helper is
/// written); tests inject it through `ServiceOptions::extensions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaDataDir(pub PathBuf);

/// The Home layout to follow instead of the home feature's (tests).
#[derive(Debug)]
pub struct HomeLayoutWatch(pub watch::Receiver<HomeLayout>);

/// The source kind `media.get` reports for an injected source (default `fake`; tests comparing
/// with the macOS- or Windows-shaped fixtures say `macos` or `windows`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InjectedSourceKind(pub &'static str);

/// What IPC and commands read of the controller's state.
#[derive(Debug, Clone)]
pub(crate) struct View {
    media: api::Media,
    enabled: bool,
    level: Option<Level>,
    cap_reason: Option<&'static str>,
    /// The source's session now (not the held one; an excluded app's left out): its `can`.
    session: Option<Option<Can>>,
    /// The current track's processed artwork.
    art: Option<Arc<Processed>>,
}

/// One command to run, in arrival order.
enum Job {
    Device(IncomingRequest, Command, tokio::time::Instant),
    Ipc(Command, oneshot::Sender<Outcome>),
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Ok,
    Off,
    Unavailable(Option<&'static str>),
    NothingPlaying,
    NotSupported,
    NoReply,
    Refused(String),
}

/// What the feature, its controller and its command worker share.
pub(crate) struct Inner {
    cfg: MediaSection,
    source: Arc<dyn MediaSource>,
    kind: &'static str,
    data_dir: PathBuf,
    view: Mutex<View>,
    notes: broadcast::Sender<api::Media>,
    ctl_tx: mpsc::UnboundedSender<CtlMsg>,
    cmd_tx: mpsc::UnboundedSender<Job>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    fn view(&self) -> View {
        lock(&self.view).clone()
    }

    pub(crate) fn set_view(&self, v: View) {
        *lock(&self.view) = v;
    }

    /// README "Commands": media off, capability unavailable, nothing playing (or an excluded app),
    /// not in `can` (the source is not called), else the source within 2 s.
    async fn command(&self, cmd: Command, budget: Duration) -> Outcome {
        let v = self.view();
        let outcome = if !v.enabled {
            Outcome::Off
        } else if v.level == Some(Level::Unavailable) {
            Outcome::Unavailable(v.cap_reason)
        } else {
            match v.session {
                None => Outcome::NothingPlaying,
                Some(Some(can)) if !can.allows(cmd) => Outcome::NotSupported,
                Some(_) if budget.is_zero() => Outcome::NoReply,
                Some(_) => {
                    let src = self.source.clone();
                    match tokio::time::timeout(
                        budget.min(COMMAND_TIMEOUT),
                        tokio::task::spawn_blocking(move || src.send(cmd)),
                    )
                    .await
                    {
                        Err(_) => Outcome::NoReply,
                        Ok(Err(e)) => Outcome::Refused(e.to_string()),
                        Ok(Ok(Ok(()))) => Outcome::Ok,
                        Ok(Ok(Err(SourceError::NoSession))) => Outcome::NothingPlaying,
                        Ok(Ok(Err(SourceError::Unsupported))) => Outcome::NotSupported,
                        Ok(Ok(Err(SourceError::Timeout))) => Outcome::NoReply,
                        Ok(Ok(Err(SourceError::Refused(m)))) => Outcome::Refused(m),
                    }
                }
            }
        };
        tracing::info!(cmd = cmd.as_str(), outcome = ?outcome, "media: command");
        outcome
    }
}

/// The device's answer.
fn device_answer(o: &Outcome) -> CommandRsp {
    match o {
        Outcome::Ok => CommandRsp::ok(),
        Outcome::Off => CommandRsp::failed(wire_reason::MEDIA_OFF),
        Outcome::Unavailable(_) | Outcome::NotSupported => {
            CommandRsp::failed(wire_reason::NOT_SUPPORTED)
        }
        Outcome::NothingPlaying => CommandRsp::failed(wire_reason::NOTHING_PLAYING),
        Outcome::NoReply => CommandRsp::failed(wire_reason::NO_REPLY),
        Outcome::Refused(_) => CommandRsp::failed(wire_reason::REFUSED),
    }
}

fn invalid(key: &str, reason: Option<&str>, message: &str) -> ErrorObject {
    let data = match reason {
        Some(r) => json!({"key": key, "reason": r}),
        None => json!({ "key": key }),
    };
    ErrorObject::new(code::INVALID_PARAMS, message).with_data(data)
}

/// The IPC answer (`ipc.md` "Errors").
fn ipc_answer(o: Outcome) -> RpcResult {
    match o {
        Outcome::Ok => Ok(json!({})),
        Outcome::Off => Err(invalid(
            "cmd",
            Some(ipc_reason::OFF),
            "media is off on this computer",
        )),
        Outcome::Unavailable(r) => Err(ErrorObject::new(
            code::UNSUPPORTED,
            "now playing is not available on this computer",
        )
        .with_data(json!({ "reason": r }))),
        Outcome::NothingPlaying => Err(invalid(
            "cmd",
            Some(ipc_reason::NOTHING_PLAYING),
            "nothing is playing",
        )),
        Outcome::NotSupported => Err(invalid(
            "cmd",
            Some(ipc_reason::NOT_SUPPORTED),
            "the player does not offer that command now",
        )),
        Outcome::NoReply => Err(ErrorObject::new(
            code::TIMEOUT,
            "the system did not answer within 2 s",
        )),
        Outcome::Refused(m) => Err(invalid(
            "cmd",
            Some(ipc_reason::REFUSED),
            &format!("the player refused the command ({m})"),
        )),
    }
}

/// Writes the read helper's bytes to `<dir>/np_helper.dylib` (atomically, only when its SHA-256
/// differs) and returns that path.
pub fn install_helper(dir: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use sha2::{Digest, Sha256};
    let path = dir.join("np_helper.dylib");
    if std::fs::read(&path).is_ok_and(|b| Sha256::digest(&b) == Sha256::digest(bytes)) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".np_helper.dylib.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(path)
}

/// The configured source and its IPC kind.
fn configured_source(cfg: &MediaSection, data_dir: &Path) -> (Arc<dyn MediaSource>, &'static str) {
    match cfg.source {
        SourceKind::None => (
            Arc::new(NoSource {
                reason: source::reason::SOURCE_NONE,
            }),
            "none",
        ),
        SourceKind::Fake => (
            Arc::new(fake::FakeFileSource::new(cfg.fake_file.trim())),
            "fake",
        ),
        SourceKind::System => platform(cfg, data_dir),
    }
}

#[cfg(target_os = "macos")]
fn platform(cfg: &MediaSection, data_dir: &Path) -> (Arc<dyn MediaSource>, &'static str) {
    (
        Arc::new(macos::MacSource::new(
            data_dir.to_path_buf(),
            cfg.helper == config::HelperMode::Auto,
            cfg.exclude_apps.clone(),
        )),
        "macos",
    )
}

#[cfg(windows)]
fn platform(_cfg: &MediaSection, _data_dir: &Path) -> (Arc<dyn MediaSource>, &'static str) {
    (Arc::new(windows::WinSource::new()), "windows")
}

#[cfg(not(any(target_os = "macos", windows)))]
fn platform(_cfg: &MediaSection, _data_dir: &Path) -> (Arc<dyn MediaSource>, &'static str) {
    (
        Arc::new(NoSource {
            reason: source::reason::NOT_SUPPORTED,
        }),
        "none",
    )
}

/// Builds the feature: an injected `Box<dyn MediaSource>` wins, else `[media] source`.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let cfg: MediaSection = init.config.section("media").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[media]: using defaults");
        MediaSection::default()
    });
    let data_dir = init
        .extensions
        .take::<MediaDataDir>()
        .map_or_else(|| m80_ipc::paths::data_dir().join("media"), |d| d.0);
    let layout = init.extensions.take::<HomeLayoutWatch>().map(|w| w.0);
    let kind_override = init.extensions.take::<InjectedSourceKind>();
    let (source, kind): (Arc<dyn MediaSource>, &'static str) =
        match init.extensions.take::<Box<dyn MediaSource>>() {
            Some(s) => (Arc::from(s), kind_override.map_or("fake", |k| k.0)),
            None => configured_source(&cfg, &data_dir),
        };
    let (ctl_tx, ctl_rx) = mpsc::unbounded_channel();
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (notes, _) = broadcast::channel(64);
    let media = api::Media {
        enabled: true,
        capability: api::Capability {
            level: "unknown".into(),
            reason: None,
            message: None,
            source: kind.into(),
        },
        form: "absent".into(),
        why: Some("nothing_playing".into()),
        now: None,
        device: None,
    };
    let inner = Arc::new(Inner {
        cfg,
        source,
        kind,
        data_dir,
        view: Mutex::new(View {
            media,
            enabled: true,
            level: None,
            cap_reason: None,
            session: None,
            art: None,
        }),
        notes,
        ctl_tx,
        cmd_tx,
    });
    Arc::new(MediaFeature {
        inner,
        init: Mutex::new(Some((ctl_rx, cmd_rx, layout))),
    })
}

type TaskInit = (
    mpsc::UnboundedReceiver<CtlMsg>,
    mpsc::UnboundedReceiver<Job>,
    Option<watch::Receiver<HomeLayout>>,
);

/// The media feature.
pub struct MediaFeature {
    inner: Arc<Inner>,
    init: Mutex<Option<TaskInit>>,
}

impl std::fmt::Debug for MediaFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaFeature")
            .field("source", &self.inner.kind)
            .finish()
    }
}

impl MediaFeature {
    /// `media.get`.
    pub fn get(&self) -> api::Media {
        self.inner.view().media
    }

    /// The `media` notifications as they are sent.
    pub fn subscribe_notes(&self) -> broadcast::Receiver<api::Media> {
        self.inner.notes.subscribe()
    }

    /// The feature's data directory (`<data dir>/media`, or the injected [`MediaDataDir`]).
    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    /// The source kind (`macos`, `windows`, `fake`, `none`).
    pub fn source_kind(&self) -> &'static str {
        self.inner.kind
    }

    async fn ipc_command(&self, params: Option<Value>) -> RpcResult {
        let obj = match params {
            None | Some(Value::Null) => serde_json::Map::new(),
            Some(Value::Object(m)) => m,
            Some(_) => {
                return Err(ErrorObject::new(
                    code::INVALID_PARAMS,
                    "params must be an object",
                ))
            }
        };
        let cmd = obj
            .get("cmd")
            .and_then(Value::as_str)
            .and_then(chan::Cmd::parse)
            .ok_or_else(|| {
                invalid(
                    "cmd",
                    None,
                    "cmd must be \"previous\", \"play_pause\" or \"next\"",
                )
            })?;
        let (tx, rx) = oneshot::channel();
        let stopped = || ErrorObject::new(code::INTERNAL_ERROR, "the media feature stopped");
        self.inner
            .cmd_tx
            .send(Job::Ipc(cmd.into(), tx))
            .map_err(|_| stopped())?;
        ipc_answer(rx.await.map_err(|_| stopped())?)
    }

    async fn ipc_artwork(&self, params: Option<Value>) -> RpcResult {
        let obj = match params {
            None | Some(Value::Null) => serde_json::Map::new(),
            Some(Value::Object(m)) => m,
            Some(_) => {
                return Err(ErrorObject::new(
                    code::INVALID_PARAMS,
                    "params must be an object",
                ))
            }
        };
        let cover = match obj.get("kind").and_then(Value::as_str) {
            Some("cover") => true,
            Some("background") => false,
            _ => {
                return Err(invalid(
                    "kind",
                    None,
                    "kind must be \"cover\" or \"background\"",
                ))
            }
        };
        let size = match obj.get("size") {
            None | Some(Value::Null) => {
                if cover {
                    m80_image::COVER_SIZE
                } else {
                    m80_image::WALLPAPER_SIZE
                }
            }
            Some(s) => match s.as_u64().filter(|n| (16..=480).contains(n)) {
                Some(n) => n as u32,
                None => return Err(invalid("size", None, "size must be 16 to 480")),
            },
        };
        let Some(art) = self.inner.view().art else {
            return Err(invalid(
                "kind",
                Some(ipc_reason::NO_ARTWORK),
                "the current track has no artwork",
            ));
        };
        let png = tokio::task::spawn_blocking(move || {
            let file = if cover { &art.cover.bytes } else { &art.bg.bytes };
            m80_image::preview_png(file, size)
        })
        .await
        .map_err(|e| ErrorObject::new(code::INTERNAL_ERROR, e.to_string()))?
        .map_err(|e| ErrorObject::new(code::INTERNAL_ERROR, e.to_string()))?;
        to_json(api::ArtworkResult {
            w: size,
            h: size,
            png_base64: b64::encode(&png),
        })
    }
}

/// Runs commands one at a time, in arrival order.
async fn command_worker(inner: Arc<Inner>, mut rx: mpsc::UnboundedReceiver<Job>) {
    while let Some(job) = rx.recv().await {
        match job {
            Job::Device(req, cmd, arrived) => {
                let o = inner
                    .command(cmd, ANSWER_WITHIN.saturating_sub(arrived.elapsed()))
                    .await;
                req.respond(&device_answer(&o)).await;
            }
            Job::Ipc(cmd, reply) => {
                let o = inner.command(cmd, COMMAND_TIMEOUT).await;
                let _ = reply.send(o);
            }
        }
    }
}

impl Feature for MediaFeature {
    fn name(&self) -> &'static str {
        "media"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let (ctl_rx, cmd_rx, layout) = lock(&self.init).take()?;
        let layout = layout.or_else(|| crate::features::home::layout(&h));
        let shutdown = h.shutdown_token();
        let inner = self.inner.clone();
        let ctl = Controller::new(h, inner.clone(), ctl_rx, layout);
        Some(tokio::spawn(async move {
            let worker = tokio::spawn(command_worker(inner, cmd_rx));
            ctl.run(shutdown).await;
            worker.abort();
        }))
    }

    fn on_linked(&self, _h: &ServiceHandle, info: &Arc<LinkInfo>) {
        let _ = self.inner.ctl_tx.send(CtlMsg::Linked(info.clone()));
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        let _ = self.inner.ctl_tx.send(CtlMsg::Unlinked);
    }

    fn device_channels(&self) -> &'static [u8] {
        &[chan::ID]
    }

    fn serves(&self, c: u8, m: u16) -> bool {
        c == chan::ID && m == chan::method::COMMAND
    }

    fn on_request<'a>(&'a self, _h: &'a ServiceHandle, req: IncomingRequest) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            match req.decode::<CommandReq>() {
                Ok(c) => {
                    let job = Job::Device(req, c.cmd.into(), tokio::time::Instant::now());
                    if let Err(mpsc::error::SendError(Job::Device(req, ..))) =
                        self.inner.cmd_tx.send(job)
                    {
                        req.error(ErrorCode::Internal, "media stopped").await;
                    }
                }
                // channel.md "Errors": `cmd` absent, not text or not one of the three
                Err(_) => req.error(ErrorCode::BadPayload, "cmd").await,
            }
        })
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::MEDIA_GET,
            method::MEDIA_COMMAND,
            method::MEDIA_ARTWORK,
        ]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        params: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            match m {
                method::MEDIA_GET => to_json(self.get()),
                method::MEDIA_COMMAND => self.ipc_command(params).await,
                method::MEDIA_ARTWORK => self.ipc_artwork(params).await,
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(
        &self,
        _h: &ServiceHandle,
        _topic: &str,
        out: NotifySink,
    ) -> Option<JoinHandle<()>> {
        // subscribe first so nothing between the snapshot and the stream is lost
        let rx = self.inner.notes.subscribe();
        let _ = out.try_send(notification_line(notify::MEDIA, self.get()));
        Some(crate::feature::forward(rx, notify::MEDIA, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_is_written_only_when_it_differs() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("media");
        let p = install_helper(&d, b"one").unwrap();
        assert_eq!(p, d.join("np_helper.dylib"));
        let m1 = std::fs::metadata(&p).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        install_helper(&d, b"one").unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), m1);
        install_helper(&d, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        let names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "no temporary file left: {names:?}");
    }

    #[test]
    fn answers_map_to_the_contract() {
        assert_eq!(device_answer(&Outcome::Ok), CommandRsp::ok());
        assert_eq!(
            device_answer(&Outcome::NothingPlaying).reason.as_deref(),
            Some("nothing playing")
        );
        assert_eq!(
            device_answer(&Outcome::Unavailable(None)).reason.as_deref(),
            Some("not supported")
        );
        assert_eq!(
            device_answer(&Outcome::Off).reason.as_deref(),
            Some("media is off")
        );
        assert_eq!(
            device_answer(&Outcome::NoReply).reason.as_deref(),
            Some("no reply")
        );
        assert_eq!(
            device_answer(&Outcome::Refused("x".into())).reason.as_deref(),
            Some("refused")
        );
        assert_eq!(ipc_answer(Outcome::NoReply).unwrap_err().code, code::TIMEOUT);
        let e = ipc_answer(Outcome::Unavailable(Some("source_none"))).unwrap_err();
        assert_eq!(
            (e.code, e.data.unwrap()),
            (code::UNSUPPORTED, json!({"reason": "source_none"}))
        );
    }
}
