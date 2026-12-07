//! The deck feature's state and every change to it: the configuration (`deck.set`, the profile
//! part's import), the rendered icons, the section and its assets, live state, delivery and the
//! notifications. Presses and runs are in [`super::run`].
//!
//! Locks: `write` serialises configuration changes (held through validation, image import,
//! rendering and the file writes, on a blocking thread or the profile task); `st` guards the state
//! and is never held across an await, a plugin call or an executor call.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use m80_image::Fmt;
use m80_ipc::api::deck::{
    ButtonCfg, ButtonState, DeckGet, DeckNote, DeckSetResult, Delivery, LogEntry, PageCfg,
    StateNote,
};
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::chan::deck::{self as chan, Input, StateSet, BADGE_MAX, TEXT_MAX};
use m80_proto::msg::Message;
use serde_json::{json, Map, Value};
use tokio::sync::{broadcast, mpsc};

use super::actions::{DeckActions, StateHook, StatePatch, StateSource};
use super::codec;
use super::exec::Executor;
use super::glyphs;
use super::library::Library;
use super::render::Renderer;
use super::section::{self, SECTION_MAX};
use super::store::{Store, Stored, LOG_KEEP};
use super::validate::{self, Ctx, Mode};
use crate::features::activity::{ActivitySink, NewEntry};
use crate::features::profile::{
    ProfileFeature, ProfileSections, SectionAsset, SectionContent, SectionError,
};
use crate::service::ServiceHandle;

/// The base64 the export part's images may take (the archive is capped at 4 MiB).
pub const EXPORT_IMAGES_MAX: usize = 3 << 20;

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One frame for the keyboard on channel 5, for the session of link generation `gen`.
#[derive(Debug)]
pub(crate) struct Out {
    pub gen: u64,
    pub method: u16,
    pub payload: Vec<u8>,
}

/// The device session as the deck feature sees it.
#[derive(Debug, Default)]
pub(crate) struct Session {
    /// Link generation.
    pub gen: u64,
    pub linked: bool,
    /// The device has `deck` and `profile`.
    pub capable: bool,
    /// This session's last ACTIVE named this computer (presses act; state may be sent).
    pub active: bool,
    /// Recent presses of this session: (press id, button, had `long`).
    pub presses: VecDeque<(u64, String, bool)>,
}

/// An event of a device session the deck feature does not know yet. m80-link forwards a session's
/// EVTs from its start but publishes the session ("linked", the generation) only once HELLO and INFO
/// are answered, and the keyboard sends the handshake's ACTIVE right after HELLO; the controller may
/// also report the end of the previous session after the new one's first events. Such events are
/// kept in arrival order and applied by their session's `on_linked` (README "Toggles and live
/// state" (b), "Running a press").
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Early {
    /// ACTIVE, with the host it names.
    Active(Option<[u8; 16]>),
    /// INPUT.
    Input(Input),
}

/// Early events kept at most (an ACTIVE and the presses after it).
pub(crate) const EARLY_KEPT: usize = 32;

#[derive(Debug)]
pub(crate) struct State {
    pub cfg: Stored,
    pub live: BTreeMap<String, ButtonState>,
    pub section: Option<Vec<u8>>,
    pub assets: Vec<SectionAsset>,
    /// render key → icon file hex.
    pub index: BTreeMap<String, String>,
    /// Oldest first.
    pub log: VecDeque<LogEntry>,
    pub delivery: Delivery,
    pub session: Session,
    pub running: BTreeSet<String>,
    /// Events of a session not known yet ([`Early`]), oldest first, each with the link generation
    /// it arrived in: `Some` while the link showed a session whose `on_linked` has not run yet,
    /// `None` while the link showed none (the session being set up). Taken by `on_linked`.
    pub early: VecDeque<(Option<u64>, Early)>,
}

/// The deck feature's core (shared by the feature, its provider, its tasks and the registry hook).
pub(crate) struct Core {
    pub store: Store,
    pub renderer: Arc<dyn Renderer>,
    pub library: Arc<Library>,
    pub executor: Arc<dyn Executor>,
    pub actions: Arc<DeckActions>,
    pub host_id: Option<[u8; 16]>,
    write: Mutex<()>,
    pub st: Mutex<State>,
    notes: broadcast::Sender<DeckNote>,
    out: mpsc::UnboundedSender<Out>,
    pub out_rx: Mutex<Option<mpsc::UnboundedReceiver<Out>>>,
    pub h: OnceLock<ServiceHandle>,
    pub sections: OnceLock<Arc<ProfileSections>>,
    pub activity: OnceLock<Arc<dyn ActivitySink>>,
}

impl std::fmt::Debug for Core {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Core")
            .field("store", &self.store.dir())
            .field("executor", &self.executor)
            .finish()
    }
}

/// Wall clock, Unix ms.
pub(crate) fn now_ms() -> u64 {
    crate::features::profile::engine::wall_ms()
}

fn io_error(msg: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::IO_ERROR, msg)
}

/// Finds button `id` in `pages`: (page id, button).
pub(crate) fn find<'a>(pages: &'a [PageCfg], id: &str) -> Option<(&'a PageCfg, &'a ButtonCfg)> {
    pages
        .iter()
        .find_map(|p| p.buttons.iter().find(|b| b.id == id).map(|b| (p, b)))
}

/// What renders a button's icon, and its cache key `(source, width, height, format)`.
enum Job {
    Lib { svg: String, n: u32 },
    Img { hex: String, w: u32, h: u32 },
}

impl Core {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        store: Store,
        renderer: Arc<dyn Renderer>,
        library: Arc<Library>,
        executor: Arc<dyn Executor>,
        actions: Arc<DeckActions>,
        host_id: Option<[u8; 16]>,
    ) -> Core {
        let (notes, _) = broadcast::channel(256);
        let (out, out_rx) = mpsc::unbounded_channel();
        Core {
            store,
            renderer,
            library,
            executor,
            actions,
            host_id,
            write: Mutex::new(()),
            st: Mutex::new(State {
                cfg: Stored::default_config(),
                live: BTreeMap::new(),
                section: None,
                assets: Vec::new(),
                index: BTreeMap::new(),
                log: VecDeque::new(),
                delivery: Delivery::new(Delivery::WAITING),
                session: Session::default(),
                running: BTreeSet::new(),
                early: VecDeque::new(),
            }),
            notes,
            out,
            out_rx: Mutex::new(Some(out_rx)),
            h: OnceLock::new(),
            sections: OnceLock::new(),
            activity: OnceLock::new(),
        }
    }

    pub(crate) fn notify(&self, n: DeckNote) {
        let _ = self.notes.send(n);
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<DeckNote> {
        self.notes.subscribe()
    }

    /// Queues a channel 5 frame for the session `gen` (dropped if that session has ended).
    pub(crate) fn send(&self, gen: u64, method: u16, payload: Vec<u8>) {
        let _ = self.out.send(Out {
            gen,
            method,
            payload,
        });
    }

    /// The session generation if live state and PAGE may be sent to it now.
    pub(crate) fn active_gen(&self) -> Option<u64> {
        let st = lock(&self.st);
        (st.session.linked && st.session.active).then_some(st.session.gen)
    }

    // ---- icons ------------------------------------------------------------------------------

    fn job(&self, page: &PageCfg, b: &ButtonCfg) -> Option<(String, Job)> {
        let src = b.icon_src.as_deref()?;
        let g = section::glyph_for(page.cols, page.rows);
        if let Some(id) = src.strip_prefix("lib:") {
            let svg = self.library.get(id)?.svg.clone();
            return Some((format!("{src}|{g}x{g}|a8"), Job::Lib { svg, n: g }));
        }
        let hex = src.strip_prefix("img:")?.to_owned();
        let (w, h) = if b.icon_fill {
            section::body_size(page.cols, page.rows, b.w, b.h)
        } else {
            (g, g)
        };
        Some((format!("{src}|{w}x{h}|rgb"), Job::Img { hex, w, h }))
    }

    fn render(&self, job: &Job) -> Result<Vec<u8>, String> {
        let r = &*self.renderer;
        let file = match job {
            Job::Lib { svg, n } => {
                let mask = r.svg_mask(svg.as_bytes(), *n).map_err(|e| e.to_string())?;
                m80_image::encode_alpha(&mask).map_err(|e| e.to_string())?
            }
            Job::Img { hex, w, h } => {
                let png = self
                    .store
                    .read_image(hex)
                    .ok_or_else(|| format!("image {hex} is missing"))?;
                let img = r.decode(&png).map_err(|e| e.to_string())?;
                let img = r.cover(&img, *w, *h);
                let fmt = if m80_image::has_transparency(&img) {
                    Fmt::Rgb565A8
                } else {
                    Fmt::Rgb565
                };
                m80_image::encode_rgba(&img, fmt, m80_image::Quantize::Nearest)
                    .map_err(|e| e.to_string())?
            }
        };
        Ok(file.bytes)
    }

    /// Sets every button's `icon`: from `index` when its file is there, else rendered (and added
    /// to `index`). A source that cannot be rendered gives no icon (logged).
    fn render_icons(&self, pages: &mut [PageCfg], index: &mut BTreeMap<String, String>) {
        for p in pages.iter_mut() {
            let snapshot = p.clone();
            for b in p.buttons.iter_mut() {
                let Some((key, job)) = self.job(&snapshot, b) else {
                    b.icon = None;
                    continue;
                };
                if let Some(hex) = index.get(&key) {
                    if self.store.icon_path(hex).is_file() {
                        b.icon = Some(hex.clone());
                        continue;
                    }
                }
                match self.render(&job).and_then(|bytes| {
                    let hex = codec::hex(&codec::sha256(&bytes));
                    self.store
                        .write_icon(&hex, &bytes)
                        .map(|()| hex)
                        .map_err(|e| e.to_string())
                }) {
                    Ok(hex) => {
                        index.insert(key, hex.clone());
                        b.icon = Some(hex);
                    }
                    Err(e) => {
                        tracing::warn!(button = %b.id, src = ?b.icon_src, error = %e, "deck: icon not rendered; the button has no icon");
                        b.icon = None;
                    }
                }
            }
        }
    }

    /// The index the stored configuration implies (icons whose file is there).
    fn index_of(&self, pages: &[PageCfg]) -> BTreeMap<String, String> {
        let mut index = BTreeMap::new();
        for p in pages {
            for b in &p.buttons {
                if let (Some(hex), Some((key, _))) = (&b.icon, self.job(p, b)) {
                    if self.store.icon_path(hex).is_file() {
                        index.insert(key, hex.clone());
                    }
                }
            }
        }
        index
    }

    // ---- loading and the section ---------------------------------------------------------------

    /// Loads the stored configuration, state and log; renders icons whose file is missing; removes
    /// rendered files the configuration no longer references; builds the section.
    pub(crate) fn load(&self) {
        let _w = lock(&self.write);
        let mut cfg = match self.store.load_config() {
            Ok(Some(c)) => match self.check_stored(&c) {
                Ok(()) => c,
                Err(why) => {
                    tracing::warn!(error = %why, "deck: config.json is not a valid configuration; using the default (kept as config.json.bad)");
                    self.store.set_aside(&self.store.config_path(), why);
                    Stored::default_config()
                }
            },
            Ok(None) => Stored::default_config(),
            Err(why) => {
                tracing::warn!(error = %why, "deck: config.json is unreadable; using the default (kept as config.json.bad)");
                Stored::default_config()
            }
        };
        for p in &mut cfg.pages {
            for b in &mut p.buttons {
                b.state = None;
            }
        }
        let mut index = self.index_of(&cfg.pages);
        let before = cfg.pages.clone();
        self.render_icons(&mut cfg.pages, &mut index);
        if cfg.pages != before {
            if let Err(e) = self.store.save_config(&cfg) {
                tracing::warn!(error = %e, "deck: config.json not updated with the re-rendered icons");
            }
        }
        let keep = section::icon_hashes(&cfg.pages);
        let removed = self.store.remove_icons_except(&keep);
        if removed > 0 {
            tracing::debug!(removed, "deck: unreferenced icon files removed");
        }
        index.retain(|_, hex| keep.contains(hex));
        let mut live = self.store.load_state();
        live.retain(|id, s| {
            let Some((_, b)) = find(&cfg.pages, id) else {
                return false;
            };
            if b.kind != "toggle" {
                s.on = None;
            }
            !s.is_empty()
        });
        let log: VecDeque<LogEntry> = self.store.load_log().into();
        let mut st = lock(&self.st);
        st.cfg = cfg;
        st.index = index;
        st.live = live;
        st.log = log;
        self.update_section(&mut st);
    }

    fn check_stored(&self, c: &Stored) -> Result<(), String> {
        let v = serde_json::to_value(&c.pages).map_err(|e| e.to_string())?;
        let ctx = Ctx {
            mode: Mode::Stored,
            old: &[],
            library: &self.library,
            actions: &self.actions,
            has_image: &|_| true,
            renderer: &*self.renderer,
        };
        validate::pages(&ctx, &v)
            .map(drop)
            .map_err(|e| format!("{}: {}", e.key, e.message))
    }

    /// Re-encodes the section and its assets from `st.cfg`; true if its bytes changed.
    fn update_section(&self, st: &mut State) -> bool {
        let bytes = section::encode(&st.cfg.pages);
        let assets = section::icon_hashes(&st.cfg.pages)
            .into_iter()
            .filter_map(|hex| {
                let local = self.store.icon_path(&hex);
                let size = std::fs::metadata(&local).ok()?.len();
                Some(SectionAsset {
                    remote: section::remote_path(&hex),
                    sha256: codec::sha_from_hex(&hex)?,
                    size,
                    local,
                })
            })
            .collect();
        let changed = st.section != bytes;
        st.section = bytes;
        st.assets = assets;
        changed
    }

    /// The provider's `build()`.
    pub(crate) fn section_content(&self) -> Result<Option<SectionContent>, SectionError> {
        let st = lock(&self.st);
        match &st.section {
            None => Ok(None),
            Some(b) if b.len() > SECTION_MAX => Err(SectionError(format!(
                "the Quick Actions layout is {} bytes, more than {SECTION_MAX}",
                b.len()
            ))),
            Some(b) => Ok(Some(SectionContent {
                bytes: b.clone(),
                assets: st.assets.clone(),
            })),
        }
    }

    fn changed(&self) {
        if let Some(s) = self.sections.get() {
            s.changed("deck");
        }
    }

    // ---- reading ----------------------------------------------------------------------------

    fn with_state(pages: &[PageCfg], live: &BTreeMap<String, ButtonState>) -> Vec<PageCfg> {
        let mut pages = pages.to_vec();
        for b in pages.iter_mut().flat_map(|p| p.buttons.iter_mut()) {
            b.state = live.get(&b.id).filter(|s| !s.is_empty()).cloned();
        }
        pages
    }

    /// `deck.get`.
    pub(crate) fn get(&self) -> DeckGet {
        let st = lock(&self.st);
        DeckGet {
            pages: Self::with_state(&st.cfg.pages, &st.live),
            rev: st.cfg.rev,
            delivery: st.delivery.clone(),
        }
    }

    /// The current rev and delivery (the notifications sent on subscribe).
    pub(crate) fn rev_and_delivery(&self) -> (u64, Delivery) {
        let st = lock(&self.st);
        (st.cfg.rev, st.delivery.clone())
    }

    // ---- deck.set ---------------------------------------------------------------------------

    /// `deck.set` (on a blocking thread: it may decode images and render icons).
    pub(crate) fn set(&self, params: Option<Value>) -> Result<DeckSetResult, ErrorObject> {
        let pages_v = match params {
            Some(Value::Object(mut m)) => m.remove("pages").unwrap_or(Value::Null),
            None | Some(Value::Null) => Value::Null,
            Some(_) => {
                return Err(ErrorObject::new(
                    code::INVALID_PARAMS,
                    "params must be an object",
                ))
            }
        };
        let _w = lock(&self.write);
        let (old, mut index) = {
            let st = lock(&self.st);
            (st.cfg.clone(), st.index.clone())
        };
        let store = &self.store;
        let has_image = |hex: &str| store.has_image(hex);
        let ctx = Ctx {
            mode: Mode::Set,
            old: &old.pages,
            library: &self.library,
            actions: &self.actions,
            has_image: &has_image,
            renderer: &*self.renderer,
        };
        let pages_in = validate::pages(&ctx, &pages_v).map_err(|e| e.rpc())?;
        for b in pages_in.iter().flat_map(|p| &p.buttons) {
            if let Some(img) = &b.image {
                store
                    .write_image(&img.sha, &img.png)
                    .map_err(|e| io_error(format!("the image could not be stored: {e}")))?;
            }
        }
        let mut pages: Vec<PageCfg> = pages_in
            .into_iter()
            .map(|p| {
                let buttons = p
                    .buttons
                    .into_iter()
                    .map(|b| {
                        let mut c = b.cfg;
                        c.imported = find(&old.pages, &c.id).is_some_and(|(_, ob)| {
                            ob.imported && !b.confirm && ob.action == c.action
                        });
                        c
                    })
                    .collect();
                PageCfg { buttons, ..p.page }
            })
            .collect();
        self.render_icons(&mut pages, &mut index);
        let changed = pages != old.pages;
        let new = Stored {
            v: 1,
            rev: if changed { old.rev + 1 } else { old.rev },
            pages,
        };
        if changed {
            store.save_config(&new).map_err(|e| {
                io_error(format!("the Quick Actions configuration could not be written: {e}"))
            })?;
        }
        let (result, section_changed, dropped) = {
            let mut st = lock(&self.st);
            let mut dropped = Vec::new();
            let pages = &new.pages;
            st.live.retain(|id, s| match find(pages, id) {
                None => {
                    dropped.push((id.clone(), None));
                    false
                }
                Some((_, b)) if b.kind != "toggle" && s.on.is_some() => {
                    s.on = None;
                    let now = (!s.is_empty()).then(|| s.clone());
                    dropped.push((id.clone(), now.clone()));
                    now.is_some()
                }
                Some(_) => true,
            });
            if !dropped.is_empty() {
                if let Err(e) = store.save_state(&st.live) {
                    tracing::warn!(error = %e, "deck: state.json not written");
                }
            }
            st.cfg = new;
            let keep = section::icon_hashes(&st.cfg.pages);
            index.retain(|_, hex| keep.contains(hex));
            st.index = index;
            let section_changed = self.update_section(&mut st);
            let result = DeckSetResult {
                rev: st.cfg.rev,
                pages: Self::with_state(&st.cfg.pages, &st.live),
            };
            (result, section_changed, dropped)
        };
        if section_changed {
            self.changed();
        }
        if changed {
            self.notify(DeckNote::Rev(result.rev));
        }
        for (button, state) in dropped {
            self.notify(DeckNote::State(StateNote { button, state }));
        }
        self.refresh_delivery();
        Ok(result)
    }

    /// Clears button `id`'s `imported` mark (`deck.test` with that button and `action`); rev + 1
    /// when it was set. Checked again under the write lock: a mark is cleared only for the action
    /// that was tested (an import in between keeps its own mark).
    pub(crate) fn clear_imported(&self, id: &str, action: &m80_ipc::api::deck::Action) {
        let _w = lock(&self.write);
        let rev = {
            let mut st = lock(&self.st);
            let Some(b) = st
                .cfg
                .pages
                .iter_mut()
                .flat_map(|p| p.buttons.iter_mut())
                .find(|b| b.id == id && b.imported && b.action.as_ref() == Some(action))
            else {
                return;
            };
            b.imported = false;
            st.cfg.rev += 1;
            if let Err(e) = self.store.save_config(&st.cfg) {
                tracing::warn!(error = %e, "deck: config.json not written (imported mark)");
            }
            st.cfg.rev
        };
        self.notify(DeckNote::Rev(rev));
    }

    // ---- import and export -----------------------------------------------------------------------

    /// The provider's `export()`: `{"format": 1, "pages", "images"}`; None (no part) while the
    /// configuration is the default one (importing such an archive gives the default again).
    pub(crate) fn export(&self) -> Result<Option<Value>, SectionError> {
        let pages = lock(&self.st).cfg.pages.clone();
        if pages == Stored::default_config().pages {
            return Ok(None);
        }
        let mut out_pages = serde_json::to_value(&pages)
            .map_err(|e| SectionError(e.to_string()))?;
        for b in out_pages
            .as_array_mut()
            .into_iter()
            .flatten()
            .filter_map(|p| p["buttons"].as_array_mut())
            .flatten()
            .filter_map(Value::as_object_mut)
        {
            for k in ["icon", "imported", "state"] {
                b.remove(k);
            }
        }
        let mut images = Map::new();
        let mut size = 0;
        for b in pages.iter().flat_map(|p| &p.buttons) {
            let Some(hex) = b.icon_src.as_deref().and_then(|s| s.strip_prefix("img:")) else {
                continue;
            };
            if images.contains_key(hex) {
                continue;
            }
            let png = self.store.read_image(hex).ok_or_else(|| {
                SectionError(format!("the Quick Actions image {hex} is missing"))
            })?;
            let b64 = codec::b64_encode(&png);
            size += b64.len();
            if size > EXPORT_IMAGES_MAX {
                return Err(SectionError("Quick Actions images too large to export".into()));
            }
            images.insert(hex.to_owned(), Value::String(b64));
        }
        Ok(Some(json!({"format": 1, "pages": out_pages, "images": images})))
    }

    /// Checks a part (README "Import and export"); returns its pages and its decoded images.
    #[allow(clippy::type_complexity)]
    fn check_part(
        &self,
        part: &Value,
    ) -> Result<(Vec<validate::PageIn>, BTreeMap<String, Vec<u8>>), SectionError> {
        let m = part
            .as_object()
            .ok_or_else(|| SectionError("the Quick Actions part must be an object".into()))?;
        if m.get("format") != Some(&json!(1)) {
            return Err(SectionError("the Quick Actions part has another format".into()));
        }
        let mut images = BTreeMap::new();
        match m.get("images") {
            None | Some(Value::Null) => {}
            Some(Value::Object(im)) => {
                for (hex, b64) in im {
                    let bytes = b64
                        .as_str()
                        .and_then(codec::b64_decode)
                        .ok_or_else(|| SectionError(format!("image {hex} is not base64")))?;
                    if !codec::is_sha_hex(hex) || codec::hex(&codec::sha256(&bytes)) != *hex {
                        return Err(SectionError(format!(
                            "image {hex} does not match its hash"
                        )));
                    }
                    if codec::png_header(&bytes).is_none() {
                        return Err(SectionError(format!("image {hex} is not a PNG")));
                    }
                    images.insert(hex.clone(), bytes);
                }
            }
            Some(_) => return Err(SectionError("images must be an object".into())),
        }
        let pages_v = m.get("pages").cloned().unwrap_or(Value::Null);
        let old = lock(&self.st).cfg.pages.clone();
        let has_image = |hex: &str| images.contains_key(hex);
        let ctx = Ctx {
            mode: Mode::Import,
            old: &old,
            library: &self.library,
            actions: &self.actions,
            has_image: &has_image,
            renderer: &*self.renderer,
        };
        let pages = validate::pages(&ctx, &pages_v)
            .map_err(|e| SectionError(format!("{}: {}", e.key, e.message)))?;
        Ok((pages, images))
    }

    /// The provider's `check_import()`.
    pub(crate) fn check_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        match part {
            None => Ok(()),
            Some(p) => self.check_part(p).map(drop),
        }
    }

    /// The provider's `apply_import()`: images stored, the configuration replaced (rev + 1), every
    /// button with an action marked `imported`, live state cleared, icons rendered, `changed`.
    pub(crate) fn apply_import(&self, part: Option<&Value>) -> Result<(), SectionError> {
        let _w = lock(&self.write);
        if part.is_none() {
            let st = lock(&self.st);
            if st.cfg.pages == Stored::default_config().pages && st.live.is_empty() {
                return Ok(()); // already the default: nothing changes
            }
        }
        let (pages, images) = match part {
            None => (Stored::default_config().pages, BTreeMap::new()),
            Some(p) => {
                let (pages, images) = self.check_part(p)?;
                let pages = pages
                    .into_iter()
                    .map(|p| PageCfg {
                        buttons: p
                            .buttons
                            .into_iter()
                            .map(|b| {
                                let mut c = b.cfg;
                                c.imported = c.action.is_some();
                                c
                            })
                            .collect(),
                        ..p.page
                    })
                    .collect();
                (pages, images)
            }
        };
        for (hex, png) in &images {
            self.store
                .write_image(hex, png)
                .map_err(|e| SectionError(format!("image {hex} could not be stored: {e}")))?;
        }
        let (old_rev, mut index) = {
            let st = lock(&self.st);
            (st.cfg.rev, st.index.clone())
        };
        let mut pages = pages;
        self.render_icons(&mut pages, &mut index);
        let new = Stored {
            v: 1,
            rev: old_rev + 1,
            pages,
        };
        self.store
            .save_config(&new)
            .map_err(|e| SectionError(format!("the configuration could not be written: {e}")))?;
        let (cleared, gen) = {
            let mut st = lock(&self.st);
            let cleared: Vec<(String, ButtonState)> = std::mem::take(&mut st.live).into_iter().collect();
            if let Err(e) = self.store.save_state(&st.live) {
                tracing::warn!(error = %e, "deck: state.json not written");
            }
            st.cfg = new;
            let keep = section::icon_hashes(&st.cfg.pages);
            index.retain(|_, hex| keep.contains(hex));
            st.index = index;
            self.update_section(&mut st);
            let gen = (st.session.linked && st.session.active).then_some(st.session.gen);
            (cleared, gen)
        };
        self.changed();
        self.notify(DeckNote::Rev(old_rev + 1));
        for (button, was) in cleared {
            // the keyboard keeps live values until its next activation: reset them now (an unchanged
            // section activates nothing)
            if let Some(gen) = gen {
                let reset = StateSet {
                    button: button.clone(),
                    on: was.on.map(|_| None),
                    label: was.label.as_ref().map(|_| None),
                    icon: None,
                    hue: was.hue.map(|_| None),
                    badge: was.badge.as_ref().map(|_| None),
                    progress: was.progress.map(|_| None),
                };
                if !reset.is_empty() {
                    self.send(gen, chan::method::STATE_SET, reset.encode());
                }
            }
            self.notify(DeckNote::State(StateNote {
                button,
                state: None,
            }));
        }
        self.refresh_delivery();
        Ok(())
    }

    // ---- live state ---------------------------------------------------------------------------

    /// The STATE_SET that sends every live value of `button`.
    pub(crate) fn state_set_of(button: &str, s: &ButtonState) -> StateSet {
        StateSet {
            button: button.to_owned(),
            on: s.on.map(Some),
            label: s.label.as_deref().map(|l| Some(tile_text(l, TEXT_MAX))),
            icon: None,
            hue: s.hue.map(Some),
            badge: s.badge.as_deref().map(|b| Some(tile_text(b, BADGE_MAX))),
            progress: s.progress.map(Some),
        }
    }

    /// Flips toggle `button` (after a run that ended ok): persists, sends STATE_SET when a session
    /// can take it, notifies. False if it is not (any more) a toggle of the configuration.
    pub(crate) fn flip(&self, button: &str) -> bool {
        let (gen, state) = {
            let mut st = lock(&self.st);
            if !find(&st.cfg.pages, button).is_some_and(|(_, b)| b.kind == "toggle") {
                return false;
            }
            let s = st.live.entry(button.to_owned()).or_default();
            let on = !s.on.unwrap_or(false);
            s.on = Some(on);
            let state = s.clone();
            if let Err(e) = self.store.save_state(&st.live) {
                tracing::warn!(error = %e, "deck: state.json not written");
            }
            let gen = (st.session.linked && st.session.active).then_some(st.session.gen);
            (gen, state)
        };
        if let Some(gen) = gen {
            let set = StateSet {
                button: button.to_owned(),
                on: Some(state.on),
                ..StateSet::default()
            };
            self.send(gen, chan::method::STATE_SET, set.encode());
        }
        self.notify(DeckNote::State(StateNote {
            button: button.to_owned(),
            state: Some(state),
        }));
        true
    }

    /// A new device session (`capable`: it has `deck` and `profile`). Returns the events of it that
    /// arrived first ([`Early`]), in arrival order, for the caller to apply now with this `gen`
    /// (`on_active`, `on_input`); kept events of any other session are dropped.
    #[must_use]
    pub(crate) fn on_linked(&self, gen: u64, capable: bool) -> Vec<Early> {
        let mut st = lock(&self.st);
        st.session = Session {
            gen,
            linked: true,
            capable,
            active: false,
            presses: VecDeque::new(),
        };
        std::mem::take(&mut st.early)
            .into_iter()
            .filter(|(g, _)| g.is_none_or(|g| g == gen))
            .map(|(_, e)| e)
            .collect()
    }

    /// The device session ended. Kept early events stay: they belong to the session being set up
    /// (the controller may report this end after that session's first events).
    pub(crate) fn on_unlinked(&self) {
        let mut st = lock(&self.st);
        st.session.linked = false;
        st.session.active = false;
        st.session.presses.clear();
    }

    /// The generation of the event's session (`gen`: the link's generation when the event was
    /// handled, None while the link showed no session) if that session is the one known now; else
    /// `e` is kept for that session's `on_linked` ([`Early`]) and None is returned. An ACTIVE starts
    /// a new activation: what was kept before it is dropped (the device forgets its waiting presses
    /// at every activation). An INPUT with no ACTIVE kept before it came before its session's ACTIVE
    /// (or with a session that ended) and is dropped, as `on_input` would ignore it.
    pub(crate) fn current_or_keep(&self, gen: Option<u64>, e: Early) -> Option<u64> {
        let mut st = lock(&self.st);
        let s = &st.session;
        if let Some(g) = gen.filter(|g| s.linked && s.gen == *g) {
            return Some(g);
        }
        match &e {
            Early::Active(_) => st.early.clear(),
            Early::Input(i) => {
                let after_active = st.early.iter().any(|(_, e)| matches!(e, Early::Active(_)));
                if !after_active {
                    tracing::info!(button = %i.button, ev = i.ev.as_str(), "deck: INPUT before this session's ACTIVE named this computer; ignored");
                    return None;
                }
                if st.early.len() >= EARLY_KEPT {
                    tracing::info!(button = %i.button, ev = i.ev.as_str(), "deck: INPUT of a session not published yet, more than {EARLY_KEPT} kept; ignored");
                    return None;
                }
            }
        }
        tracing::debug!(?gen, "deck: an event of a session not published yet is kept for it");
        st.early.push_back((gen, e));
        None
    }

    /// After an ACTIVE of the session `gen` (None: the link showed no session yet; such an ACTIVE is
    /// applied by its session's `on_linked`): presses act when it names this computer, and then every
    /// live state is sent again (the device cleared it at the activation).
    pub(crate) fn on_active(&self, host: Option<[u8; 16]>, gen: Option<u64>) {
        let Some(gen) = self.current_or_keep(gen, Early::Active(host)) else {
            return;
        };
        let sets: Vec<StateSet> = {
            let mut st = lock(&self.st);
            if !(st.session.linked && st.session.gen == gen) {
                return; // the session ended meanwhile
            }
            let mine = self.host_id.is_some() && host == self.host_id;
            st.session.active = mine && st.session.capable;
            if !st.session.active {
                return;
            }
            st.live
                .iter()
                .filter(|(_, s)| !s.is_empty())
                .map(|(id, s)| Self::state_set_of(id, s))
                .collect()
        };
        for s in sets {
            self.send(gen, chan::method::STATE_SET, s.encode());
        }
    }

    /// A state source: the type's, `press` for built-ins and unknown types.
    pub(crate) fn state_source(&self, kind: &str) -> StateSource {
        if validate::BUILTIN_TYPES.contains(&kind) {
            return StateSource::Press;
        }
        self.actions
            .infos()
            .into_iter()
            .find(|i| i.id == kind)
            .map_or(StateSource::Press, |i| i.state)
    }

    // ---- delivery ----------------------------------------------------------------------------

    fn compute_delivery(&self, h: &ServiceHandle) -> Delivery {
        let linked = h.linked().ok().map(|(_, info)| info);
        if let Some(info) = &linked {
            if !(info.device.has_cap(chan::CAP)
                && info.device.has_cap(m80_proto::chan::profile::CAP))
            {
                return Delivery::new(Delivery::UNSUPPORTED);
            }
        }
        let fallback = if linked.is_some() {
            Delivery::SENDING
        } else {
            Delivery::WAITING
        };
        let Some(pf) = h.feature::<ProfileFeature>() else {
            return Delivery::new(fallback);
        };
        let p = pf.get();
        let theirs = p
            .sections
            .iter()
            .find(|s| s.name == "deck")
            .and_then(|s| s.sha256.clone());
        let mine = lock(&self.st)
            .section
            .as_ref()
            .map(|b| codec::hex(&codec::sha256(b)));
        if p.synced && theirs == mine {
            return Delivery::new(Delivery::DELIVERED);
        }
        if let Some(e) = p.error {
            return Delivery {
                state: Delivery::FAILED.into(),
                message: Some(e.message),
            };
        }
        Delivery::new(fallback)
    }

    /// Recomputes `delivery`; notifies when it changed.
    pub(crate) fn refresh_delivery(&self) {
        let Some(h) = self.h.get() else { return };
        let d = self.compute_delivery(h);
        let changed = {
            let mut st = lock(&self.st);
            let c = st.delivery != d;
            if c {
                st.delivery = d.clone();
            }
            c
        };
        if changed {
            self.notify(DeckNote::Delivery(d));
        }
    }

    // ---- the log and the activity history ------------------------------------------------------

    /// Adds a log entry (memory and `log.jsonl`, the last 500), notifies `result`, records the
    /// activity entry.
    pub(crate) fn log(&self, e: LogEntry) {
        {
            let mut st = lock(&self.st);
            st.log.push_back(e.clone());
            let trimmed = st.log.len() > LOG_KEEP;
            while st.log.len() > LOG_KEEP {
                st.log.pop_front();
            }
            let r = if trimmed {
                self.store.rewrite_log(st.log.iter())
            } else {
                self.store.append_log(&e)
            };
            if let Err(err) = r {
                tracing::warn!(error = %err, "deck: log.jsonl not written");
            }
        }
        if let Some(a) = self.activity.get() {
            let title = if !e.label.is_empty() {
                e.label.clone()
            } else {
                e.button.clone().unwrap_or_else(|| "Test".into())
            };
            a.record(NewEntry {
                kind: "deck_run",
                title,
                detail: e.result.clone(),
                data: Some(json!({"button": e.button, "ms": e.ms})),
            });
        }
        self.notify(DeckNote::Result(e));
    }

    /// `deck.log`: newest first.
    pub(crate) fn log_entries(&self, limit: usize) -> Vec<LogEntry> {
        lock(&self.st)
            .log
            .iter()
            .rev()
            .take(limit)
            .cloned()
            .collect()
    }

    /// `deck.log_clear`.
    pub(crate) fn log_clear(&self) -> Result<(), ErrorObject> {
        let r = {
            let mut st = lock(&self.st);
            st.log.clear();
            self.store.clear_log()
        };
        self.notify(DeckNote::LogCleared(true));
        r.map_err(|e| io_error(format!("the log file could not be removed: {e}")))
    }
}

/// A label or badge as the keyboard gets it: replaced against the tile's glyph set, cut.
fn tile_text(s: &str, max: usize) -> String {
    chan::cut(&glyphs::for_tile(s), max).to_owned()
}

impl StateHook for Core {
    fn plugin_state(&self, plugin: &str, button: &str, patch: StatePatch) {
        let (gen, set, state) = {
            let mut st = lock(&self.st);
            let owned = find(&st.cfg.pages, button)
                .and_then(|(_, b)| b.action.as_ref())
                .and_then(|a| a.kind.split_once('.'))
                .is_some_and(|(p, _)| p == plugin);
            if !owned {
                tracing::info!(plugin, button, "deck: set_state for a button whose action is not this plugin's; ignored");
                return;
            }
            let s = st.live.entry(button.to_owned()).or_default();
            let before = s.clone();
            let mut set = StateSet {
                button: button.to_owned(),
                ..StateSet::default()
            };
            if let Some(v) = patch.on {
                s.on = v;
                set.on = Some(v);
            }
            if let Some(v) = patch.label {
                set.label = Some(v.as_deref().map(|l| tile_text(l, TEXT_MAX)));
                s.label = v;
            }
            if let Some(v) = patch.hue {
                let v = v.map(|h| if h > 8 { 0 } else { h });
                s.hue = v;
                set.hue = Some(v);
            }
            if let Some(v) = patch.badge {
                set.badge = Some(v.as_deref().map(|b| tile_text(b, BADGE_MAX)));
                s.badge = v;
            }
            if let Some(v) = patch.progress {
                let v = v.map(|p| p.min(100));
                s.progress = v;
                set.progress = Some(v);
            }
            let state = s.clone();
            if state.is_empty() {
                st.live.remove(button);
            }
            if state == before || set.is_empty() {
                return;
            }
            if let Err(e) = self.store.save_state(&st.live) {
                tracing::warn!(error = %e, "deck: state.json not written");
            }
            let gen = (st.session.linked && st.session.active).then_some(st.session.gen);
            (gen, set, state)
        };
        if let Some(gen) = gen {
            self.send(gen, chan::method::STATE_SET, set.encode());
        }
        self.notify(DeckNote::State(StateNote {
            button: button.to_owned(),
            state: (!state.is_empty()).then_some(state),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::deck::exec::FakeExecutor;
    use crate::features::deck::render::FakeRenderer;

    const ME: [u8; 16] = [0xa0; 16];

    fn core() -> Core {
        Core::new(
            Store::memory(None),
            Arc::new(FakeRenderer::new()),
            Library::embedded(),
            Arc::new(FakeExecutor::new()),
            Arc::new(DeckActions::new()),
            Some(ME),
        )
    }

    fn sent(c: &Core) -> Vec<Out> {
        let mut rx = lock(&c.out_rx);
        let rx = rx.as_mut().unwrap();
        std::iter::from_fn(|| rx.try_recv().ok()).collect()
    }

    /// `on_linked` as the feature calls it, applying the session's kept ACTIVEs; returns the kept
    /// INPUTs (applying them needs the service).
    fn link(c: &Core, gen: u64, capable: bool) -> Vec<Input> {
        let mut inputs = Vec::new();
        for e in c.on_linked(gen, capable) {
            match e {
                Early::Active(host) => c.on_active(host, Some(gen)),
                Early::Input(i) => inputs.push(i),
            }
        }
        inputs
    }

    fn lights_on(c: &Core) {
        lock(&c.st).live.insert(
            "lights".into(),
            ButtonState {
                on: Some(true),
                ..ButtonState::default()
            },
        );
    }

    fn input(press: u64, ev: chan::InputEvent) -> Input {
        Input {
            page: "main".into(),
            button: "term".into(),
            ev,
            t_ms: 0,
            press,
        }
    }

    #[test]
    fn an_active_that_arrives_before_its_sessions_on_linked_is_applied_by_it() {
        let c = core();
        lights_on(&c);
        c.on_active(Some(ME), Some(2));
        assert!(!lock(&c.st).session.active, "no session yet");
        assert!(link(&c, 2, true).is_empty());
        assert!(lock(&c.st).session.active);
        let out = sent(&c);
        assert_eq!(out.len(), 1, "the live state, after the ACTIVE");
        assert_eq!((out[0].gen, out[0].method), (2, chan::method::STATE_SET));
        // an ACTIVE of another session is not applied to a later one
        c.on_active(Some(ME), Some(3));
        link(&c, 4, true);
        assert!(!lock(&c.st).session.active);
        assert!(sent(&c).is_empty());
    }

    /// The defect of host-fixes-2: the handshake's ACTIVE arrives while m80-link still shows no
    /// session (it publishes one once INFO is answered), so the feature sees no generation.
    #[test]
    fn an_active_while_no_session_is_published_is_applied_by_the_next_on_linked() {
        let c = core();
        lights_on(&c);
        c.on_active(Some(ME), None);
        assert!(!lock(&c.st).session.active && sent(&c).is_empty());
        assert!(link(&c, 1, true).is_empty());
        assert!(lock(&c.st).session.active, "presses act in session 1");
        let out = sent(&c);
        assert_eq!(out.len(), 1, "the live state, after the ACTIVE");
        assert_eq!((out[0].gen, out[0].method), (1, chan::method::STATE_SET));
    }

    /// The controller may report the end of a session after the next session's first events (it
    /// sees the state change and the EVT in one turn, in either order).
    #[test]
    fn early_events_survive_the_end_of_the_previous_session() {
        let c = core();
        lights_on(&c);
        assert!(link(&c, 1, true).is_empty());
        c.on_active(Some(ME), Some(1));
        sent(&c);
        // the link shows no session (session 2 handshaking); its ACTIVE and a tap after it come first
        c.on_active(Some(ME), None);
        let down = input(1, chan::InputEvent::Down);
        let up = input(1, chan::InputEvent::Up);
        assert_eq!(c.current_or_keep(None, Early::Input(down.clone())), None);
        assert_eq!(c.current_or_keep(None, Early::Input(up.clone())), None);
        assert!(lock(&c.st).session.active, "session 1's state is untouched until its end");
        c.on_unlinked();
        assert!(!lock(&c.st).session.active);
        assert!(sent(&c).is_empty(), "nothing goes to a session that is not known");
        assert_eq!(link(&c, 2, true), [down, up], "the tap, after the ACTIVE");
        assert!(lock(&c.st).session.active);
        let out = sent(&c);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].gen, out[0].method), (2, chan::method::STATE_SET));
        assert!(lock(&c.st).early.is_empty());
    }

    #[test]
    fn kept_inputs_need_an_active_before_them_and_an_active_drops_what_came_before() {
        let c = core();
        // an INPUT with no ACTIVE kept before it came before its session's ACTIVE: ignored
        c.current_or_keep(None, Early::Input(input(1, chan::InputEvent::Down)));
        assert!(lock(&c.st).early.is_empty());
        // a later ACTIVE (a new activation) drops the presses kept after an earlier one
        c.on_active(Some([1; 16]), None);
        c.current_or_keep(None, Early::Input(input(2, chan::InputEvent::Down)));
        c.on_active(Some(ME), None);
        c.current_or_keep(None, Early::Input(input(3, chan::InputEvent::Up)));
        let kept: Vec<Early> = lock(&c.st).early.iter().map(|(_, e)| e.clone()).collect();
        assert_eq!(
            kept,
            [Early::Active(Some(ME)), Early::Input(input(3, chan::InputEvent::Up))]
        );
        // bounded
        for p in 0..100 {
            c.current_or_keep(None, Early::Input(input(10 + p, chan::InputEvent::Down)));
        }
        assert_eq!(lock(&c.st).early.len(), EARLY_KEPT);
        // events of a session whose on_linked never ran (it ended unseen) are not applied to another
        c.on_active(Some(ME), Some(5));
        assert!(link(&c, 6, true).is_empty());
        assert!(!lock(&c.st).session.active);
        assert!(lock(&c.st).early.is_empty());
    }

    #[test]
    fn only_an_active_naming_this_computer_on_a_capable_device_lets_presses_act() {
        let c = core();
        assert!(link(&c, 1, true).is_empty());
        c.on_active(Some([1; 16]), Some(1));
        assert!(!lock(&c.st).session.active, "another computer's profile");
        c.on_active(None, Some(1));
        assert!(!lock(&c.st).session.active, "neutral");
        c.on_active(Some(ME), Some(1));
        assert!(lock(&c.st).session.active);
        c.on_active(None, Some(1));
        assert!(!lock(&c.st).session.active, "a later neutral ACTIVE ends it");
        assert!(link(&c, 2, false).is_empty());
        c.on_active(Some(ME), Some(2));
        assert!(!lock(&c.st).session.active, "no deck capability");
    }
}
