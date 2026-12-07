//! deck — Quick Actions, the service side (`docs/contracts/deck/`, IPC `host/docs/ipc/deck.md`).
//!
//! Buttons on the keyboard's screen run actions this computer's owner configured here. The
//! configuration lives in this service ([`store`]: `<config dir>/deck/`); the keyboard gets only what
//! it draws, as this computer's profile section `deck.cbor` ([`section`]) with its icons as section
//! assets ([`render`], [`library`]), through the profile feature's sync. Channel 5 carries live
//! state, presses, the page shown and acknowledgements.
//!
//! The feature:
//!
//! * serves `deck.get`, `deck.set`, `deck.actions`, `deck.icons.search`, `deck.icons.preview`,
//!   `deck.test`, `deck.log`, `deck.log_clear` and the `deck` topic;
//! * registers, at start, the `deck` section provider (with the profile part for `profile.export`
//!   / `profile.import`) and the activity kind `deck_run`;
//! * runs presses (`run.rs`) through one [`exec::Executor`] (`[deck] executor = "system" | "record"`,
//!   or a test's `Box<dyn Executor>` in `ServiceOptions::extensions`), never through a shell;
//! * holds the plugin action registry ([`actions`]: [`DeckActions`], reached with [`actions()`]).
//!
//! Safety rules (README "Safety rules"): the keyboard sends only a button id; what runs is the
//! stored configuration's, written only through IPC (`deck.set`) and `profile.import` (whose
//! buttons stay refused until tested here); a press is refused while the computer is locked; one
//! run per button at a time; every run event is acknowledged.

pub mod actions;
pub mod codec;
mod core;
pub mod exec;
pub mod glyphs;
pub mod library;
pub mod reasons;
pub mod render;
mod run;
pub mod section;
pub mod store;
pub mod validate;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use m80_ipc::api::deck::{
    self as api, method, notify, DeckActions as ActionsResult, DeckNote, IconsPreviewResult,
    LogResult,
};
use m80_ipc::rpc::{code, ErrorObject};
use m80_link::LinkInfo;
use m80_proto::chan::deck::{self as chan, Input};
use m80_proto::chan::profile::{self as profile_chan, ActiveEvt};
use m80_proto::msg::Message;
use m80_proto::Frame;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::task::JoinHandle;

use self::core::{lock, Core, Early};
use crate::feature::{
    forward, method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature,
    FeatureInit, NotifySink, RpcResult,
};
use crate::features::profile::{
    self, ProfileFeature, SectionContent, SectionError, SectionProvider,
};
use crate::service::ServiceHandle;
use exec::{Executor, RecordExecutor, SystemExecutor};
use library::{DeckLibrary, Library};
use render::{ImageRenderer, Renderer};

pub use actions::{
    actions, ActionType, ActionTypeInfo, DeckActions, InputEv, ParamError, RunCtx, RunOutcome,
    RunSource, StatePatch, StateSource,
};

/// The `[deck]` config section.
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "deck",
    validate: validate_section,
});

/// `[deck]` in config.toml.
///
/// ```toml
/// [deck]
/// executor = "record"                         # "system" (default) or "record" (cross-stack suite)
/// record_file = "/tmp/m80-deck-record.jsonl"  # absolute; required with "record"
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeckSection {
    /// `system` or `record`.
    pub executor: Option<String>,
    /// The recorder's file.
    pub record_file: Option<String>,
}

/// Validator for [`CONFIG`].
pub fn validate_section(v: &toml::Value) -> Result<(), String> {
    let s: DeckSection = v.clone().try_into().map_err(|e| e.to_string())?;
    match s.executor.as_deref() {
        None | Some("system") => Ok(()),
        Some("record") => match s.record_file.as_deref() {
            Some(f) if Path::new(f).is_absolute() => Ok(()),
            _ => Err(
                "record_file: an absolute path is required with executor = \"record\"".into(),
            ),
        },
        Some(other) => Err(format!(
            "executor: {other:?} is not \"system\" or \"record\""
        )),
    }
}

/// Where a service without a config directory keeps its image and icon files (default: a new
/// directory in the system's temp dir); tests put it in their private directory
/// (`ServiceOptions::extensions`). A service with a config directory uses `<config dir>/deck/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckFilesDir(pub PathBuf);

/// What `start` builds the core from.
struct Parts {
    executor: Arc<dyn Executor>,
    renderer: Arc<dyn Renderer>,
    library: Arc<Library>,
    host_id: Option<[u8; 16]>,
    files: Option<PathBuf>,
}

/// Builds the feature. Tests inject `Box<dyn Executor>`, `Box<dyn Renderer>` and [`DeckLibrary`].
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let section: DeckSection = init.config.section("deck").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[deck]: using defaults");
        DeckSection::default()
    });
    let executor: Arc<dyn Executor> = match init.extensions.take::<Box<dyn Executor>>() {
        Some(e) => Arc::from(e),
        None => match (section.executor.as_deref(), section.record_file) {
            (Some("record"), Some(f)) => Arc::new(RecordExecutor::new(f)),
            _ => Arc::new(SystemExecutor),
        },
    };
    let renderer: Arc<dyn Renderer> = init
        .extensions
        .take::<Box<dyn Renderer>>()
        .map_or_else(|| Arc::new(ImageRenderer) as Arc<dyn Renderer>, Arc::from);
    let library = init
        .extensions
        .take::<DeckLibrary>()
        .and_then(|l| {
            Library::parse(&l.0)
                .inspect_err(
                    |e| tracing::warn!(error = %e, "deck: the injected library is unusable"),
                )
                .ok()
        })
        .map_or_else(Library::embedded, Arc::new);
    Arc::new(DeckFeature {
        actions: Arc::new(DeckActions::new()),
        parts: Mutex::new(Some(Parts {
            executor,
            renderer,
            library,
            host_id: init.config.host_id(),
            files: init.extensions.take::<DeckFilesDir>().map(|d| d.0),
        })),
        core: OnceLock::new(),
    })
}

/// The deck feature.
pub struct DeckFeature {
    /// The plugin action registry ([`actions()`]).
    actions: Arc<DeckActions>,
    parts: Mutex<Option<Parts>>,
    core: OnceLock<Arc<Core>>,
}

impl std::fmt::Debug for DeckFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckFeature")
            .field("actions", &self.actions)
            .field("core", &self.core.get())
            .finish()
    }
}

/// The `deck` section provider.
struct Provider(Arc<Core>);

impl SectionProvider for Provider {
    fn name(&self) -> &'static str {
        "deck"
    }
    fn max_bytes(&self) -> usize {
        section::SECTION_MAX
    }
    fn build(&self) -> Result<Option<SectionContent>, SectionError> {
        self.0.section_content()
    }
    fn export(&self) -> Result<Option<Value>, SectionError> {
        self.0.export()
    }
    fn check_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        self.0.check_import(part)
    }
    fn apply_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        self.0.apply_import(part)
    }
}

/// The built-in action types with their schemas, as `deck.actions` lists them.
const BUILTIN_TYPES_JSON: &str = include_str!("builtin_types.json");

fn not_running() -> ErrorObject {
    ErrorObject::new(code::INTERNAL_ERROR, "the deck feature is not running")
}

fn invalid(key: &str, message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, message).with_data(json!({ "key": key }))
}

fn invalid_why(key: &str, reason: &str, message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, message)
        .with_data(json!({ "key": key, "reason": reason }))
}

fn object(p: Option<Value>) -> Result<serde_json::Map<String, Value>, ErrorObject> {
    match p {
        None | Some(Value::Null) => Ok(serde_json::Map::new()),
        Some(Value::Object(m)) => Ok(m),
        Some(_) => Err(ErrorObject::new(
            code::INVALID_PARAMS,
            "params must be an object",
        )),
    }
}

/// An optional whole-number param, 1 to `max`.
fn limit(
    m: &serde_json::Map<String, Value>,
    key: &str,
    default: usize,
    max: usize,
) -> Result<usize, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=max as u64).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| invalid(key, format!("{key} must be 1 to {max}"))),
    }
}

impl DeckFeature {
    fn core(&self) -> Result<&Arc<Core>, ErrorObject> {
        self.core.get().ok_or_else(not_running)
    }

    /// Where the feature keeps its files (`<config dir>/deck`, or a temporary directory); None
    /// before start.
    pub fn store_dir(&self) -> Option<PathBuf> {
        self.core.get().map(|c| c.store.dir().to_path_buf())
    }

    fn deck_actions(&self) -> RpcResult {
        let mut types: Vec<api::ActionType> = serde_json::from_str(BUILTIN_TYPES_JSON)
            .map_err(|e| ErrorObject::new(code::INTERNAL_ERROR, e.to_string()))?;
        types.extend(self.actions.infos().into_iter().map(|i| api::ActionType {
            id: i.id,
            name: i.name,
            plugin: Some(i.plugin),
            params: i.params,
            state: match i.state {
                StateSource::Press => "press".into(),
                StateSource::Reported => "reported".into(),
            },
        }));
        to_json(ActionsResult { types })
    }

    fn search(&self, p: Option<Value>) -> RpcResult {
        let core = self.core()?;
        let m = object(p)?;
        let q = match m.get("q") {
            Some(Value::String(s)) => s.clone(),
            _ => return Err(invalid("q", "q must be text")),
        };
        let n = limit(&m, "limit", library::DEFAULT_LIMIT, library::MAX_LIMIT)?;
        to_json(core.library.search(&q, n))
    }

    async fn preview(&self, p: Option<Value>) -> RpcResult {
        let core = self.core()?.clone();
        let m = object(p)?;
        let size = match m.get("size").and_then(Value::as_u64) {
            Some(n) if (8..=152).contains(&n) => n as u32,
            _ => return Err(invalid("size", "size must be 8 to 152")),
        };
        let src = match m.get("src") {
            Some(Value::String(s)) => s.clone(),
            _ => return Err(invalid("src", "src must be text")),
        };
        let r = tokio::task::spawn_blocking(move || preview(&core, &src, size))
            .await
            .map_err(|e| ErrorObject::new(code::INTERNAL_ERROR, e.to_string()))??;
        to_json(r)
    }
}

/// `deck.icons.preview`: a library icon as white with the glyph in alpha (`tint`), an image
/// centre-cropped to a square in full colour.
fn preview(core: &Core, src: &str, size: u32) -> Result<IconsPreviewResult, ErrorObject> {
    let r = &*core.renderer;
    let unavailable = |e: String| {
        ErrorObject::new(
            code::INTERNAL_ERROR,
            format!("the preview could not be made: {e}"),
        )
    };
    let (png, tint) = if let Some(id) = src.strip_prefix("lib:") {
        let icon = core
            .library
            .get(id)
            .ok_or_else(|| invalid_why("src", "unknown_icon", format!("no icon {id:?}")))?;
        let mask = r
            .svg_mask(icon.svg.as_bytes(), size)
            .map_err(|e| unavailable(e.to_string()))?;
        (r.png_alpha(&mask), true)
    } else {
        let bytes = match src.strip_prefix("img:") {
            Some(hex) => core
                .store
                .read_image(hex)
                .filter(|_| codec::is_sha_hex(hex))
                .ok_or_else(|| invalid_why("src", "missing", "this image is not held"))?,
            None => {
                if !Path::new(src).is_absolute() {
                    return Err(invalid_why(
                        "src",
                        "absolute",
                        "an image path must be absolute",
                    ));
                }
                validate::read_image_file(src)
                    .map_err(|(why, msg)| invalid_why("src", why, msg))?
            }
        };
        let img = r
            .decode(&bytes)
            .map_err(|e| invalid_why("src", "not_image", format!("{src}: {e}")))?;
        (r.png(&r.cover(&img, size, size)), false)
    };
    if png.is_empty() {
        return Err(unavailable(
            "PNG encoding is not available (m80-image)".into(),
        ));
    }
    Ok(IconsPreviewResult {
        png_base64: codec::b64_encode(&png),
        tint,
    })
}

async fn next<T: Clone>(rx: &mut Option<tokio::sync::broadcast::Receiver<T>>) -> bool {
    match rx.as_mut() {
        Some(r) => !matches!(
            r.recv().await,
            Err(tokio::sync::broadcast::error::RecvError::Closed)
        ),
        None => std::future::pending().await,
    }
}

async fn next_out(
    rx: &mut Option<tokio::sync::mpsc::UnboundedReceiver<self::core::Out>>,
) -> Option<self::core::Out> {
    match rx.as_mut() {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// The feature's task: delivery follows the link and the profile feature; channel 5 frames go out
/// in order, each only to the session it was made for.
async fn run_tasks(
    core: Arc<Core>,
    h: ServiceHandle,
    mut out_rx: Option<tokio::sync::mpsc::UnboundedReceiver<self::core::Out>>,
) {
    let shutdown = h.shutdown_token();
    let mut link = h.watch_link();
    let mut notes = h
        .feature::<ProfileFeature>()
        .map(ProfileFeature::subscribe_notes);
    core.refresh_delivery();
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            r = link.changed() => {
                if r.is_err() {
                    break;
                }
                core.refresh_delivery();
            }
            alive = next(&mut notes) => {
                if !alive {
                    notes = None;
                }
                core.refresh_delivery();
            }
            o = next_out(&mut out_rx) => match o {
                Some(o) => {
                    if let Ok((session, info)) = h.linked() {
                        if info.generation == o.gen {
                            if let Err(e) = session.notify(chan::ID, o.method, o.payload).await {
                                tracing::debug!(error = %e, "deck: frame not sent");
                            }
                        }
                    }
                }
                None => out_rx = None,
            },
        }
    }
}

impl Feature for DeckFeature {
    fn name(&self) -> &'static str {
        "deck"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let parts = lock(&self.parts).take()?;
        let store = store::Store::open(Path::new(&h.status().service.config_path), parts.files);
        let core = Arc::new(Core::new(
            store,
            parts.renderer,
            parts.library,
            parts.executor,
            self.actions.clone(),
            parts.host_id,
        ));
        let _ = core.h.set(h.clone());
        core.load();
        let hook: Arc<dyn actions::StateHook> = core.clone();
        self.actions.set_hook(Arc::downgrade(&hook));
        if let Some(a) = crate::features::activity::activity(&h) {
            match a.register("deck", &["deck_run"]) {
                Ok(sink) => {
                    let _ = core.activity.set(sink);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "deck: the activity kind deck_run is not recorded")
                }
            }
        }
        if let Some(sections) = profile::sections(&h) {
            if let Err(e) = sections.register(Arc::new(Provider(core.clone()))) {
                tracing::warn!(error = %e, "deck: the deck section provider is not registered");
            }
            let _ = core.sections.set(sections);
        }
        let out_rx = lock(&core.out_rx).take();
        let _ = self.core.set(core.clone());
        Some(tokio::spawn(run_tasks(core, h, out_rx)))
    }

    fn on_linked(&self, h: &ServiceHandle, info: &Arc<LinkInfo>) {
        let Some(core) = self.core.get() else { return };
        let gen = info.generation;
        let early = core.on_linked(
            gen,
            info.device.has_cap(chan::CAP) && info.device.has_cap(profile_chan::CAP),
        );
        // the session's events that came before it was published (the handshake's ACTIVE first)
        for e in early {
            match e {
                Early::Active(host) => core.on_active(host, Some(gen)),
                Early::Input(i) => core.on_input(h, Some(gen), i),
            }
        }
        core.refresh_delivery();
    }

    fn on_unlinked(&self, _h: &ServiceHandle) {
        let Some(core) = self.core.get() else { return };
        core.on_unlinked();
        core.refresh_delivery();
    }

    fn device_channels(&self) -> &'static [u8] {
        &[chan::ID]
    }

    fn on_event(&self, h: &ServiceHandle, f: &Frame) {
        let Some(core) = self.core.get() else { return };
        // None while the link shows no session: the event is then the handshake's (m80-link publishes
        // a session only once HELLO and INFO are answered) and is kept for its `on_linked`
        let gen = || h.link().state().linked().map(|i| i.generation);
        match (f.chan, f.method) {
            (profile_chan::ID, profile_chan::method::ACTIVE) => {
                if let Ok(e) = ActiveEvt::decode(&f.payload) {
                    core.on_active(e.host_id.map(|h| h.0), gen());
                }
            }
            (chan::ID, chan::method::INPUT) => match Input::decode(&f.payload) {
                Ok(i) => core.on_input(h, gen(), i),
                Err(e) => tracing::debug!(error = %e, "deck: bad INPUT dropped"),
            },
            (chan::ID, chan::method::PAGE) => match chan::Page::decode(&f.payload) {
                Ok(p) => tracing::debug!(page = %p.page, "deck: the keyboard shows page"),
                Err(e) => tracing::debug!(error = %e, "deck: bad PAGE dropped"),
            },
            _ => {}
        }
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::DECK_GET,
            method::DECK_SET,
            method::DECK_ACTIONS,
            method::DECK_ICONS_SEARCH,
            method::DECK_ICONS_PREVIEW,
            method::DECK_TEST,
            method::DECK_LOG,
            method::DECK_LOG_CLEAR,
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
                method::DECK_GET => to_json(self.core()?.get()),
                method::DECK_SET => {
                    let core = self.core()?.clone();
                    let r = tokio::task::spawn_blocking(move || core.set(params))
                        .await
                        .map_err(|e| ErrorObject::new(code::INTERNAL_ERROR, e.to_string()))??;
                    to_json(r)
                }
                method::DECK_ACTIONS => self.deck_actions(),
                method::DECK_ICONS_SEARCH => self.search(params),
                method::DECK_ICONS_PREVIEW => self.preview(params).await,
                method::DECK_TEST => to_json(self.core()?.test(params).await?),
                method::DECK_LOG => {
                    let n = limit(&object(params)?, "limit", 200, store::LOG_KEEP)?;
                    to_json(LogResult {
                        entries: self.core()?.log_entries(n),
                    })
                }
                method::DECK_LOG_CLEAR => {
                    object(params)?;
                    self.core()?.log_clear()?;
                    to_json(m80_ipc::api::Empty {})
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
        let core = self.core.get()?;
        // subscribe first, so nothing between the current values and the stream is lost
        let rx = core.subscribe();
        let (rev, delivery) = core.rev_and_delivery();
        let _ = out.try_send(notification_line(notify::DECK, DeckNote::Rev(rev)));
        let _ = out.try_send(notification_line(
            notify::DECK,
            DeckNote::Delivery(delivery),
        ));
        Some(forward(rx, notify::DECK, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deck_section_is_validated() {
        let v = |s: &str| -> toml::Value { toml::from_str(s).unwrap() };
        assert!(validate_section(&v("")).is_ok());
        assert!(validate_section(&v("executor = \"system\"")).is_ok());
        assert!(
            validate_section(&v("executor = \"record\"\nrecord_file = \"/tmp/r.jsonl\"")).is_ok()
        );
        assert!(validate_section(&v("executor = \"record\"")).is_err());
        assert!(validate_section(&v("executor = \"record\"\nrecord_file = \"r.jsonl\"")).is_err());
        assert!(validate_section(&v("executor = \"shell\"")).is_err());
        assert!(validate_section(&v("other = 1")).is_err());
    }

    #[test]
    fn deck_actions_lists_the_built_ins_of_the_fixture() {
        let types: Value = serde_json::from_str(BUILTIN_TYPES_JSON).unwrap();
        let want: Value = serde_json::from_str(include_str!(
            "../../../../../../docs/contracts/deck/fixtures/ipc_deck_actions.json"
        ))
        .unwrap();
        assert_eq!(types, want["result"]["types"]);
        let ids: Vec<&str> = types
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, validate::BUILTIN_TYPES);
    }
}
