//! sound — the computer's volume, mute and microphone on the keyboard, the service side
//! (`docs/contracts/sound/`, IPC `host/docs/ipc/sound.md`).
//!
//! * [`source`]: the [`SoundSource`] seam fixed by the contract; the sources are [`macos`]
//!   (CoreAudio; `macos_sys` its FFI), [`windows`] (endpoints and sessions; compile-checked only
//!   where a Windows target exists, never run), [`fake`] (`[sound] source = "fake"`),
//!   [`source::NoneSource`] and tests' own ([`testing::FakeSound`]);
//! * which source runs (`[sound] source`): `"system"` = the [`InjectedSource`] `main.rs` puts into
//!   the service's extensions (the only caller of [`platform_source`]); none injected — every test,
//!   every other embedder — the none source, `no_source`; `"none"` the none source, `source_none`;
//!   `"fake"` the fake source, whatever was injected;
//! * the controller: STATE on channel 9 on change, the keyboard's SET_VOLUME / SET_MUTE /
//!   SET_MIC_MUTE and `sound.set_*` one at a time in arrival order, `sound.get` and the `sound`
//!   notification;
//! * the on/off and the level bar are the Home layout's `sound` and `sound_level`
//!   ([`crate::features::home::layout`]; tests inject a [`HomeLayoutWatch`]).
//!
//! Privacy (README "Privacy"): nothing is observed while sound is off (the source is stopped; a
//! `sound.get` then reads the three capability flags once and keeps nothing); at `info` and above
//! only the capability and the switches are logged, device names, levels and the in-use fact at
//! `debug`; nothing is written to a file and nothing is recorded in the activity history.

pub mod config;
mod controller;
pub mod fake;
pub mod macos;
#[cfg(target_os = "macos")]
mod macos_sys;
pub mod source;
pub mod state;
pub mod testing;
pub mod windows;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use m80_ipc::api::sound::{self as api, method, notify, reason as ipc_reason};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::{IncomingRequest, LinkInfo};
use m80_proto::chan::sound::{self as chan, SetMicMute, SetMute, SetVolume};
use m80_proto::msg::{ErrorCode, Message};
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::feature::{
    method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    NotifySink, RpcResult,
};
use crate::features::home::HomeLayout;
use crate::service::ServiceHandle;
use config::{SoundSection, SourceKind};
use controller::{Controller, CtlMsg, Job, Outcome};
use source::{reason, NoneSource, Request, SoundSource, SourceError};

pub use controller::{ANSWER_WITHIN, APPLY_LIMIT, COALESCE, FIRST_WAIT, RESEND};

/// The real source for this system, put into `ServiceOptions::extensions` by `main.rs` **only**.
pub struct InjectedSource(pub std::sync::Arc<dyn source::SoundSource>);

impl std::fmt::Debug for InjectedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InjectedSource(..)")
    }
}

/// macOS: CoreAudio; Windows: endpoints and sessions; elsewhere: the none source (`not_supported`).
#[cfg(target_os = "macos")]
pub fn platform_source() -> InjectedSource {
    InjectedSource(Arc::new(macos::MacSource::system()))
}

/// macOS: CoreAudio; Windows: endpoints and sessions; elsewhere: the none source (`not_supported`).
#[cfg(windows)]
pub fn platform_source() -> InjectedSource {
    InjectedSource(Arc::new(windows::WinSource::new()))
}

/// macOS: CoreAudio; Windows: endpoints and sessions; elsewhere: the none source (`not_supported`).
#[cfg(not(any(target_os = "macos", windows)))]
pub fn platform_source() -> InjectedSource {
    InjectedSource(Arc::new(NoneSource(reason::NOT_SUPPORTED)))
}

/// The source kind `sound.get` reports for an injected source: this system's.
#[cfg(target_os = "macos")]
pub const PLATFORM_KIND: &str = "macos";
/// The source kind `sound.get` reports for an injected source: this system's.
#[cfg(windows)]
pub const PLATFORM_KIND: &str = "windows";
/// The source kind `sound.get` reports for an injected source: this system's.
#[cfg(not(any(target_os = "macos", windows)))]
pub const PLATFORM_KIND: &str = "none";

/// The source kind `sound.get` reports for an injected source instead of [`PLATFORM_KIND`]
/// (tests: `fake`, or `macos` to compare with the macOS-shaped fixtures).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InjectedSourceKind(pub &'static str);

/// The Home layout to follow instead of the home feature's (tests).
#[derive(Debug)]
pub struct HomeLayoutWatch(pub watch::Receiver<HomeLayout>);

/// The `[sound]` config section ([`config`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "sound",
    validate: config::validate_section,
});

/// A read while sound is off gets this long (then the capability is `unknown`).
const OFF_READ_LIMIT: Duration = Duration::from_millis(800);

/// What the feature, its controller and its request tasks share.
pub(crate) struct Inner {
    source: Arc<dyn SoundSource>,
    kind: &'static str,
    /// The none source's reason when the feature chose it itself (`no_source`, `source_none`).
    none_reason: Option<&'static str>,
    view: Mutex<api::Sound>,
    notes: broadcast::Sender<api::Sound>,
    ctl_tx: mpsc::UnboundedSender<CtlMsg>,
    /// One `apply` at a time (README "Requests").
    serial: Arc<Mutex<()>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    fn view(&self) -> api::Sound {
        lock(&self.view).clone()
    }

    fn set_view(&self, v: api::Sound) {
        *lock(&self.view) = v;
    }

    fn unknown_capability(&self) -> api::Capability {
        api::Capability {
            level: "unknown".into(),
            reason: None,
            message: None,
            source: self.kind.into(),
            volume: None,
            mute: None,
            microphone: None,
        }
    }

    fn full_capability(&self, flags: Option<(bool, bool, bool)>) -> api::Capability {
        api::Capability {
            level: "full".into(),
            volume: flags.map(|f| f.0),
            mute: flags.map(|f| f.1),
            microphone: flags.map(|f| f.2),
            ..self.unknown_capability()
        }
    }

    fn unavailable_capability(&self, r: &'static str) -> api::Capability {
        api::Capability {
            level: "unavailable".into(),
            reason: Some(r.into()),
            message: Some(source::message_for(r).into()),
            ..self.unknown_capability()
        }
    }

    /// The reason of a failed read: `not_supported` for "nothing here", else the system's audio
    /// service could not be read.
    fn failure_reason(&self, e: &SourceError) -> &'static str {
        match (e, self.kind) {
            (SourceError::Unsupported, _) => reason::NOT_SUPPORTED,
            (_, "macos") => reason::COREAUDIO_FAILED,
            (_, "windows") => reason::WASAPI_FAILED,
            _ => reason::NOT_SUPPORTED,
        }
    }

    /// One read of the capability flags (sound off, S20): nothing is kept.
    async fn read_capability(&self) -> api::Capability {
        if let Some(r) = self.none_reason {
            return self.unavailable_capability(r);
        }
        let src = self.source.clone();
        let read = tokio::task::spawn_blocking(move || src.read());
        match tokio::time::timeout(OFF_READ_LIMIT, read).await {
            Ok(Ok(Ok(s))) => self.full_capability(Some(state::flags(&s))),
            Ok(Ok(Err(e))) => self.unavailable_capability(self.failure_reason(&e)),
            Ok(Err(_)) | Err(_) => self.unknown_capability(),
        }
    }

    /// `sound.get`: the controller's view; while off, with the capability read now.
    async fn get(&self) -> api::Sound {
        let mut v = self.view();
        if !v.enabled {
            v.capability = self.read_capability().await;
        }
        v
    }
}

/// Builds the feature: `[sound] source` and the injected source decide which source runs.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let cfg: SoundSection = init.config.section("sound").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[sound]: using defaults");
        SoundSection::default()
    });
    let injected = init.extensions.take::<InjectedSource>();
    let kind_override = init.extensions.take::<InjectedSourceKind>();
    let layout = init.extensions.take::<HomeLayoutWatch>().map(|w| w.0);
    let (source, kind, none_reason): (Arc<dyn SoundSource>, &'static str, _) = match cfg.source {
        SourceKind::None => (
            Arc::new(NoneSource(reason::SOURCE_NONE)),
            "none",
            Some(reason::SOURCE_NONE),
        ),
        SourceKind::Fake => (
            Arc::new(fake::FakeFileSource::new(cfg.fake_file.trim())),
            "fake",
            None,
        ),
        SourceKind::System => match injected {
            Some(InjectedSource(s)) => (s, kind_override.map_or(PLATFORM_KIND, |k| k.0), None),
            None => (
                Arc::new(NoneSource(reason::NO_SOURCE)),
                "none",
                Some(reason::NO_SOURCE),
            ),
        },
    };
    let (ctl_tx, ctl_rx) = mpsc::unbounded_channel();
    let (notes, _) = broadcast::channel(64);
    let inner = Arc::new(Inner {
        source,
        kind,
        none_reason,
        view: Mutex::new(api::Sound {
            enabled: true,
            level_bar: true,
            capability: api::Capability {
                level: "unknown".into(),
                reason: None,
                message: None,
                source: kind.into(),
                volume: None,
                mute: None,
                microphone: None,
            },
            output: None,
            input: None,
            device: None,
        }),
        notes,
        ctl_tx,
        serial: Arc::new(Mutex::new(())),
    });
    Arc::new(SoundFeature {
        inner,
        init: Mutex::new(Some((ctl_rx, layout))),
    })
}

type TaskInit = (
    mpsc::UnboundedReceiver<CtlMsg>,
    Option<watch::Receiver<HomeLayout>>,
);

/// The sound feature.
pub struct SoundFeature {
    inner: Arc<Inner>,
    init: Mutex<Option<TaskInit>>,
}

impl std::fmt::Debug for SoundFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundFeature")
            .field("source", &self.inner.kind)
            .finish()
    }
}

fn invalid(key: &str, reason: Option<&str>, message: &str) -> ErrorObject {
    let data = match reason {
        Some(r) => json!({"key": key, "reason": r}),
        None => json!({ "key": key }),
    };
    ErrorObject::new(code::INVALID_PARAMS, message).with_data(data)
}

fn unavailable_error(r: &str) -> ErrorObject {
    ErrorObject::new(
        code::UNSUPPORTED,
        "sound controls are not available on this system",
    )
    .with_data(json!({ "reason": r }))
}

/// The IPC answer of `sound.set_*` (`ipc.md` "Errors"); `key` is the request's param.
fn ipc_answer(o: Outcome, view: api::Sound, key: &str, ask: Request) -> RpcResult {
    let e = match o {
        Outcome::Ok(_) => return to_json(view),
        Outcome::Off => invalid(
            key,
            Some(ipc_reason::OFF),
            "sound controls are off for this computer",
        ),
        Outcome::Unavailable(r) => unavailable_error(r.unwrap_or(reason::NOT_SUPPORTED)),
        Outcome::Failed(SourceError::Unsupported) => unavailable_error(reason::NOT_SUPPORTED),
        Outcome::Failed(SourceError::NoOutput) => invalid(
            key,
            Some(ipc_reason::NO_OUTPUT),
            "there is no output device",
        ),
        Outcome::Failed(SourceError::NoVolumeControl) => invalid(
            key,
            Some(ipc_reason::NO_VOLUME_CONTROL),
            "the output has no volume control",
        ),
        Outcome::Failed(SourceError::NoMuteControl) => invalid(
            key,
            Some(ipc_reason::NO_MUTE_CONTROL),
            if matches!(ask, Request::MicMute(_)) {
                "the microphone has no mute control"
            } else {
                "the output has no mute control"
            },
        ),
        Outcome::Failed(SourceError::NoMicrophone) => invalid(
            key,
            Some(ipc_reason::NO_MICROPHONE),
            "there is no microphone",
        ),
        Outcome::Failed(SourceError::Refused(m)) => invalid(
            key,
            Some(ipc_reason::REFUSED),
            &format!("the system refused the change ({m})"),
        ),
        Outcome::NoReply => ErrorObject::new(
            code::TIMEOUT,
            "the system did not complete the change within 800 ms",
        ),
    };
    Err(e)
}

/// Decodes a keyboard request: ERR 2 naming the key for a bad payload (channel.md "Errors").
fn device_request(req: &IncomingRequest) -> Result<Request, &'static str> {
    match req.method {
        chan::method::SET_VOLUME => SetVolume::parse(&req.payload)
            .map(|v| Request::Volume(v.vol as u8))
            .map_err(|_| "vol"),
        chan::method::SET_MUTE => SetMute::decode(&req.payload)
            .map(|v| Request::Mute(v.muted))
            .map_err(|_| "muted"),
        _ => SetMicMute::decode(&req.payload)
            .map(|v| Request::MicMute(v.muted))
            .map_err(|_| "muted"),
    }
}

impl SoundFeature {
    /// `sound.get` (while sound is off, the capability flags are read now).
    pub async fn get(&self) -> api::Sound {
        self.inner.get().await
    }

    /// What the controller published last (no read).
    pub fn view(&self) -> api::Sound {
        self.inner.view()
    }

    /// The `sound` notifications as they are sent.
    pub fn subscribe_notes(&self) -> broadcast::Receiver<api::Sound> {
        self.inner.notes.subscribe()
    }

    /// The source kind (`macos`, `windows`, `fake`, `none`).
    pub fn source_kind(&self) -> &'static str {
        self.inner.kind
    }

    async fn ipc_set(&self, m: &str, params: Option<Value>) -> RpcResult {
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
        let (key, ask) = if m == method::SOUND_SET_VOLUME {
            let v = obj
                .get("volume")
                .and_then(Value::as_u64)
                .filter(|v| *v <= 100)
                .ok_or_else(|| invalid("volume", None, "volume must be an integer 0 to 100"))?;
            ("volume", Request::Volume(v as u8))
        } else {
            let muted = obj
                .get("muted")
                .and_then(Value::as_bool)
                .ok_or_else(|| invalid("muted", None, "muted must be true or false"))?;
            if m == method::SOUND_SET_MUTE {
                ("muted", Request::Mute(muted))
            } else {
                ("muted", Request::MicMute(muted))
            }
        };
        let (tx, rx) = oneshot::channel();
        let stopped = || ErrorObject::new(code::INTERNAL_ERROR, "the sound feature stopped");
        self.inner
            .ctl_tx
            .send(CtlMsg::Job(Job::Ipc {
                ask,
                arrived: tokio::time::Instant::now(),
                reply: tx,
            }))
            .map_err(|_| stopped())?;
        let (o, view) = rx.await.map_err(|_| stopped())?;
        ipc_answer(o, view, key, ask)
    }
}

impl Feature for SoundFeature {
    fn name(&self) -> &'static str {
        "sound"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let (ctl_rx, layout) = lock(&self.init).take()?;
        let layout = layout.or_else(|| crate::features::home::layout(&h));
        let shutdown = h.shutdown_token();
        let ctl = Controller::new(h, self.inner.clone(), ctl_rx, layout);
        Some(tokio::spawn(ctl.run(shutdown)))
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
        c == chan::ID
            && matches!(
                m,
                chan::method::SET_VOLUME | chan::method::SET_MUTE | chan::method::SET_MIC_MUTE
            )
    }

    fn on_request<'a>(&'a self, _h: &'a ServiceHandle, req: IncomingRequest) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            match device_request(&req) {
                Ok(ask) => {
                    let job = Job::Device {
                        req,
                        ask,
                        arrived: tokio::time::Instant::now(),
                    };
                    if let Err(mpsc::error::SendError(CtlMsg::Job(Job::Device { req, .. }))) =
                        self.inner.ctl_tx.send(CtlMsg::Job(job))
                    {
                        req.error(ErrorCode::Internal, "sound stopped").await;
                    }
                }
                Err(key) => req.error(ErrorCode::BadPayload, key).await,
            }
        })
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::SOUND_GET,
            method::SOUND_SET_VOLUME,
            method::SOUND_SET_MUTE,
            method::SOUND_SET_MIC_MUTE,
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
                method::SOUND_GET => to_json(self.get().await),
                method::SOUND_SET_VOLUME | method::SOUND_SET_MUTE | method::SOUND_SET_MIC_MUTE => {
                    self.ipc_set(m, params).await
                }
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
        let mut rx = self.inner.notes.subscribe();
        let inner = self.inner.clone();
        Some(tokio::spawn(async move {
            let first = inner.get().await;
            if let Err(mpsc::error::TrySendError::Closed(_)) =
                out.try_send(notification_line(notify::SOUND, first))
            {
                return;
            }
            loop {
                match rx.recv().await {
                    Ok(v) => {
                        if let Err(mpsc::error::TrySendError::Closed(_)) =
                            out.try_send(notification_line(notify::SOUND, v))
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> api::Sound {
        serde_json::from_value(json!({
            "enabled": true, "level_bar": true,
            "capability": {"level": "full", "reason": null, "message": null, "source": "fake",
                           "volume": true, "mute": true, "microphone": true},
            "output": null, "input": null, "device": null
        }))
        .unwrap()
    }

    #[test]
    fn ipc_errors_follow_the_contract() {
        let e = |o, ask| ipc_answer(o, view(), "volume", ask).unwrap_err();
        let off = e(Outcome::Off, Request::Volume(1));
        assert_eq!(off.code, code::INVALID_PARAMS);
        assert_eq!(off.data.unwrap(), json!({"key": "volume", "reason": "off"}));
        let u = e(Outcome::Unavailable(Some("source_none")), Request::Volume(1));
        assert_eq!((u.code, u.data.unwrap()), (code::UNSUPPORTED, json!({"reason": "source_none"})));
        assert_eq!(e(Outcome::NoReply, Request::Volume(1)).code, code::TIMEOUT);
        let r = e(Outcome::Failed(SourceError::Refused("x".into())), Request::Volume(1));
        assert_eq!(r.data.unwrap()["reason"], "refused");
        let m = ipc_answer(
            Outcome::Failed(SourceError::NoMuteControl),
            view(),
            "muted",
            Request::MicMute(true),
        )
        .unwrap_err();
        assert_eq!(m.message, "the microphone has no mute control");
        assert_eq!(m.data.unwrap(), json!({"key": "muted", "reason": "no_mute_control"}));
        assert!(ipc_answer(Outcome::Ok(Default::default()), view(), "volume", Request::Volume(1)).is_ok());
    }
}
