//! imaging — wallpapers on the computer (`docs/contracts/imaging/`, IPC `host/docs/ipc/imaging.md`):
//! the starter set, the pictures a person adds (processed once by `m80-image` into 480 x 480 device
//! files), the two slots of the theme's scope, and the theme section's `wp` / `wp_rotate_s` keys with
//! their files (seam S2, [`keys`]). No method talks to the device: the theme feature's section provider
//! adds the keys of the active scope, and the profile feature uploads the files the card lacks.
//!
//! * [`starters`]: the six pictures of `design/assets/wallpapers/`, embedded, processed once per process
//!   and written to `<store>/starter-<id>.m80i` at start when their bytes differ;
//! * [`store`]: `[imaging]` in `config.toml` (through `crate::config::edit_section`) and the store
//!   `<data dir>/wallpapers/` (`<id>.m80i`, `library.json`; tests inject [`ImagingStoreDir`]);
//! * [`model`]: how a slot reads (stored, the global copy, the theme's default), the results, the keys
//!   and the edits;
//! * the scope is the theme's ([`ThemeFeature::active`]); an edit with `scope` switches it through the
//!   theme's own `theme.set`, and every theme `active` notification may change the effective keys;
//! * this computer's slot, while never written, reads as the copy of the global one; an edit of the
//!   global slot while this computer's scope is active first stores that copy, in the same write
//!   ([`State::copy_before`]), so an edit of the inactive slot never changes what the keyboard shows.
//!   Nothing is written at a scope switch or at start: a config written before this rule (this
//!   computer's scope active, its slot never written) reads as before until such an edit.
//!
//! Every edit is all-or-nothing (`ipc.md` "Clarifications"): the picture is processed first (no lock
//! held), then, one edit at a time, the stored file, `library.json`, `[imaging]` and the scope switch are
//! written, each undone on a later failure; then `ProfileSections::changed("theme")` when the active
//! scope's keys changed, then the `imaging` notification (sent only when its content changes).
//! Logs never hold picture contents; paths appear at `debug` only.

pub mod keys;
pub mod model;
pub mod starters;
pub mod store;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use m80_image::{ImageError, Limits, SourceFormat};
use m80_ipc::api::imaging::{
    self as api, method, notify, AddResult, ImageResult, InspectResult, Preview, Scope,
};
use m80_ipc::api::theme::{self as theme_api, ThemeNote};
use m80_ipc::rpc::{code, ErrorObject};
use serde_json::{json, Map, Value};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

use crate::feature::{
    method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    NotifySink, RpcResult,
};
use crate::features::profile::{self, ProfileSections};
use crate::features::theme::ThemeFeature;
use crate::service::ServiceHandle;
use model::{invalid, invalid_why, io_error, Edit, State};
use store::ImagingSection;

pub use keys::{wallpapers, WallpaperKeys, WallpaperSource, Wallpapers};

/// The `[imaging]` config section ([`store`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "imaging",
    validate: store::validate_section,
});

/// The wallpaper store (default `<data dir>/wallpapers`); tests insert one into
/// `ServiceOptions::extensions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagingStoreDir(pub PathBuf);

/// `imaging.inspect`'s preview: the longer side at most 448 px.
const PREVIEW_LONGEST: u32 = 448;
/// The largest PNG put in one result: its base64 (4/3 of it) and the JSON around it stay under the IPC
/// line limit of 1 MiB.
const MAX_RESULT_PNG: usize = 700_000;
/// `imaging.image`'s size range and default.
const IMAGE_SIZE_MIN: u32 = 16;
const IMAGE_SIZE_MAX: u32 = 480;
const IMAGE_SIZE_DEFAULT: u32 = 128;

/// Builds the feature: `[imaging]`, the stored pictures and names, the starter files already stored.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let config: ImagingSection = init.config.section("imaging").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[imaging]: using defaults");
        ImagingSection::default()
    });
    let dir = init
        .extensions
        .take::<ImagingStoreDir>()
        .map_or_else(|| m80_ipc::paths::data_dir().join("wallpapers"), |d| d.0);
    let host_key = match init.config.link.host_id.trim() {
        "" => "local".to_string(),
        id => id.to_ascii_lowercase(),
    };
    let state = State {
        pictures: store::read_pictures(&dir),
        names: store::read_names(&dir),
        starters: starters::starters()
            .iter()
            .filter_map(|s| store::read_starter(&dir, &s.id).map(|h| (s.id.clone(), h)))
            .collect(),
        dir: dir.clone(),
        host_key,
        config,
    };
    for id in State::referenced(&state.config) {
        if store::picture_id(&id) && !state.pictures.contains_key(&id) {
            tracing::warn!(id = %id, "wallpaper picture missing: left out of the theme section");
        }
    }
    let (ready, _) = watch::channel(false);
    let (notes, _) = broadcast::channel(64);
    Arc::new(ImagingFeature {
        wallpapers: Arc::new(Wallpapers::new()),
        inner: Arc::new(Inner {
            dir,
            state: Arc::new(Mutex::new(state)),
            edit: tokio::sync::Mutex::new(()),
            ready,
            notes,
            last: Mutex::new(None),
            last_keys: Mutex::new(None),
            sections: OnceLock::new(),
            config_path: OnceLock::new(),
        }),
    })
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The keys source the theme provider reads (in memory, never blocks).
struct Source(Arc<Mutex<State>>);

impl WallpaperSource for Source {
    fn keys(&self, scope: Scope, default_wallpaper: Option<&str>) -> WallpaperKeys {
        lock(&self.0).keys(scope, default_wallpaper)
    }
}

/// The imaging feature.
#[derive(Debug)]
pub struct ImagingFeature {
    /// The wallpaper keys for the theme section ([`wallpapers()`]).
    wallpapers: Arc<Wallpapers>,
    inner: Arc<Inner>,
}

struct Inner {
    dir: PathBuf,
    state: Arc<Mutex<State>>,
    /// Edits one at a time, in arrival order.
    edit: tokio::sync::Mutex<()>,
    /// True once the starters are processed and stored.
    ready: watch::Sender<bool>,
    notes: broadcast::Sender<api::Wallpapers>,
    /// The last `imaging` notification's content.
    last: Mutex<Option<api::Wallpapers>>,
    /// The active scope's keys as of the last `changed("theme")` (or the start).
    last_keys: Mutex<Option<WallpaperKeys>>,
    sections: OnceLock<Arc<ProfileSections>>,
    config_path: OnceLock<PathBuf>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagingInner")
            .field("dir", &self.dir)
            .finish()
    }
}

/// The active scope and the effective theme's `default-wallpaper` (global and none without a theme
/// feature).
fn theme_state(h: &ServiceHandle) -> (Scope, Option<String>) {
    h.feature::<ThemeFeature>()
        .map(|t| {
            let a = t.active();
            (a.scope, a.theme.default_wallpaper)
        })
        .unwrap_or((Scope::Global, None))
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    async fn wait_ready(&self) {
        let mut rx = self.ready.subscribe();
        let _ = rx.wait_for(|r| *r).await;
    }

    /// The active scope's wallpapers.
    fn active_view(&self, h: &ServiceHandle) -> api::Wallpapers {
        let (scope, dw) = theme_state(h);
        self.state().view(scope, scope, dw.as_deref())
    }

    /// The active scope's keys now.
    fn active_keys(&self, h: &ServiceHandle) -> WallpaperKeys {
        let (scope, dw) = theme_state(h);
        self.state().keys(scope, dw.as_deref())
    }

    /// `ProfileSections::changed("theme")` when the active scope's keys differ from the last ones
    /// signalled (README "The theme section keys": after an edit, a theme `active` notification, the
    /// starters' processing — only when the section would really change, so a scope switch or a theme
    /// change that leaves the keys as they are builds nothing new).
    fn signal(&self, h: &ServiceHandle) {
        let now = self.active_keys(h);
        let mut last = lock(&self.last_keys);
        if last.as_ref() != Some(&now) {
            *last = Some(now);
            if let Some(s) = self.sections.get() {
                s.changed("theme");
            }
        }
    }

    /// Sends the `imaging` notification if the active scope's wallpapers differ from the last one sent.
    fn notify_if_changed(&self, h: &ServiceHandle) {
        let now = self.active_view(h);
        let mut last = lock(&self.last);
        if last.as_ref() != Some(&now) {
            *last = Some(now.clone());
            let _ = self.notes.send(now);
        }
    }

    /// Stores every starter's device file (rewritten when its bytes differ) and records its hash.
    fn store_starters(&self) {
        let done = starters::processed();
        if let Err(e) = std::fs::create_dir_all(&self.dir) {
            tracing::warn!(error = %e, "wallpaper store: cannot create its directory");
        }
        let mut hashes = Vec::new();
        for p in done {
            let Some(file) = &p.file else { continue };
            let path = store::starter_file(&self.dir, &p.id);
            let same = std::fs::read(&path).is_ok_and(|b| b == file.bytes);
            if !same {
                if let Err(e) = store::write_atomic(&path, &file.bytes) {
                    tracing::warn!(id = %p.id, error = %e, "starter wallpaper not stored");
                    continue;
                }
            }
            hashes.push((p.id.clone(), file.sha256));
        }
        let mut st = self.state();
        st.starters.clear();
        st.starters.extend(hashes);
    }
}

/// Files and the config section written by an edit so far, to put back if a later step fails.
#[derive(Default)]
struct Undo {
    files: Vec<PathBuf>,
    names: Option<Option<Vec<u8>>>,
    config: Option<(PathBuf, Option<toml::Value>)>,
}

impl Undo {
    fn run(self, dir: &Path) {
        if let Some((path, prev)) = self.config {
            store::restore(&path, prev);
        }
        if let Some(prev) = self.names {
            store::restore_names(dir, prev);
        }
        for f in self.files {
            if let Err(e) = std::fs::remove_file(&f) {
                tracing::warn!(error = %e, "wallpaper store: could not undo a written file");
            }
        }
    }
}

/// A processed picture an add brings.
struct NewPicture {
    id: String,
    name: String,
    file: m80_image::DeviceImage,
}

/// Which slot an edit changes, and the scope it switches to.
#[derive(Debug, Clone, Copy)]
struct Target {
    slot: Scope,
    switch: Option<Scope>,
}

impl ImagingFeature {
    /// The wallpaper store directory (default `<data dir>/wallpapers`, or the injected
    /// [`ImagingStoreDir`]).
    pub fn store_dir(&self) -> &Path {
        &self.inner.dir
    }

    /// The `imaging` notifications as they are sent.
    pub fn subscribe_notes(&self) -> broadcast::Receiver<api::Wallpapers> {
        self.inner.notes.subscribe()
    }

    /// Resolves until the starters are processed and stored (every method waits for it).
    pub async fn ready(&self) {
        self.inner.wait_ready().await;
    }

    /// The slot an edit changes: `slot` (no switch) or `scope` (switch, then that slot) or the active
    /// one; both together are refused.
    fn target(active: Scope, scope: Option<Scope>, slot: Option<Scope>) -> Result<Target, ErrorObject> {
        match (scope, slot) {
            (Some(_), Some(_)) => Err(invalid("slot", "slot and scope cannot be given together")),
            (Some(s), None) => Ok(Target {
                slot: s,
                switch: (s != active).then_some(s),
            }),
            (None, Some(s)) => Ok(Target { slot: s, switch: None }),
            (None, None) => Ok(Target {
                slot: active,
                switch: None,
            }),
        }
    }

    /// One edit (`ipc.md` "Clarifications" Atomicity), returning the edited slot's wallpapers.
    async fn edit(
        &self,
        h: &ServiceHandle,
        scope: Option<Scope>,
        slot: Option<Scope>,
        edit: Edit,
        picture: Option<NewPicture>,
    ) -> Result<api::Wallpapers, ErrorObject> {
        let inner = &self.inner;
        let _one = inner.edit.lock().await;
        let (active, dw) = theme_state(h);
        let t = Self::target(active, scope, slot)?;
        let st = inner.state().clone();
        let next = st.edited(t.slot, dw.as_deref(), &edit)?;
        // an edit of the global slot that leaves this computer's scope active must not change what this
        // computer shows: its never-written slot is stored first, as the copy it reads as (same write)
        let own = next
            .as_ref()
            .filter(|_| t.switch.is_none())
            .and_then(|_| st.copy_before(t.slot, active, dw.as_deref()));
        let mut undo = Undo::default();
        let mut names = st.names.clone();
        let mut pictures = st.pictures.clone();
        if let Some(p) = &picture {
            if !st.pictures.contains_key(&p.id) {
                let path = store::picture_file(&inner.dir, &p.id);
                let written = std::fs::create_dir_all(&inner.dir)
                    .and_then(|()| store::write_atomic(&path, &p.file.bytes));
                if let Err(e) = written {
                    return Err(io_error(format!("the wallpaper store could not be written: {e}")));
                }
                undo.files.push(path);
                pictures.insert(p.id.clone(), p.file.sha256);
            }
            if !names.contains_key(&p.id) {
                names.insert(p.id.clone(), p.name.clone());
                let prev = store::names_bytes(&inner.dir);
                if let Err(e) = store::write_names(&inner.dir, &names) {
                    undo.run(&inner.dir);
                    return Err(io_error(format!("library.json could not be written: {e}")));
                }
                undo.names = Some(prev);
            }
        }
        let mut config = st.config.clone();
        if let Some(value) = next {
            let Some(path) = inner.config_path.get() else {
                undo.run(&inner.dir);
                return Err(io_error("there is no configuration file"));
            };
            let write = |now: ImagingSection| {
                let now = match own {
                    Some(copy) => st.with_slot(now, Scope::ThisComputer, copy),
                    None => now,
                };
                st.with_slot(now, t.slot, value)
            };
            match store::write_section(path, write) {
                Ok((written, prev)) => {
                    config = written;
                    undo.config = Some((path.clone(), prev));
                }
                Err(e) => {
                    undo.run(&inner.dir);
                    return Err(io_error(format!("the configuration could not be written: {e}")));
                }
            }
        }
        if let Some(s) = t.switch {
            let r = match h.feature::<ThemeFeature>() {
                Some(theme) => {
                    Feature::call(theme, h, theme_api::method::THEME_SET, Some(json!({ "scope": s })))
                        .await
                        .map(drop)
                }
                None => Err(ErrorObject::new(code::INTERNAL_ERROR, "no theme feature to switch the scope")),
            };
            if let Err(e) = r {
                undo.run(&inner.dir);
                return Err(e);
            }
        }
        // committed: memory follows the files
        let collect = matches!(edit, Edit::Remove(_) | Edit::Set { .. });
        let unlisted: Vec<String> = if collect {
            let listed = State::referenced(&config);
            pictures.keys().filter(|id| !listed.contains(*id)).cloned().collect()
        } else {
            vec![]
        };
        {
            let mut s = inner.state();
            s.config = config;
            s.pictures = pictures;
            s.names = names;
            for id in &unlisted {
                s.pictures.remove(id);
                s.names.remove(id);
            }
        }
        // a picture no slot lists any more is deleted (best effort: a file left behind is harmless)
        if !unlisted.is_empty() {
            for id in &unlisted {
                let path = store::picture_file(&inner.dir, id);
                match std::fs::remove_file(&path) {
                    Ok(()) => tracing::info!(id = %id, "wallpaper picture deleted: no slot lists it"),
                    Err(e) => tracing::warn!(id = %id, error = %e, "wallpaper picture not deleted"),
                }
            }
            let names = inner.state().names.clone();
            if let Err(e) = store::write_names(&inner.dir, &names) {
                tracing::warn!(error = %e, "library.json not updated after a deletion");
            }
        }
        inner.signal(h);
        inner.notify_if_changed(h);
        let (active, dw) = theme_state(h);
        Ok(inner.state().view(active, t.slot, dw.as_deref()))
    }
}

// ---- params ------------------------------------------------------------------------------------

fn params_object(p: Option<Value>) -> Result<Map<String, Value>, ErrorObject> {
    match p {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(m)) => Ok(m),
        Some(_) => Err(ErrorObject::new(code::INVALID_PARAMS, "params must be an object")),
    }
}

fn opt_str(m: &Map<String, Value>, key: &str) -> Result<Option<String>, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(invalid(key, format!("{key:?} must be a string"))),
    }
}

fn req_str(m: &Map<String, Value>, key: &str) -> Result<String, ErrorObject> {
    opt_str(m, key)?.ok_or_else(|| invalid(key, format!("{key:?} is required")))
}

fn opt_scope(m: &Map<String, Value>, key: &str) -> Result<Option<Scope>, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| invalid(key, format!("{key:?} must be \"global\" or \"this_computer\""))),
    }
}

fn opt_u32(m: &Map<String, Value>, key: &str) -> Result<Option<u32>, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| invalid(key, format!("{key:?} must be a whole number"))),
    }
}

fn opt_crop(m: &Map<String, Value>) -> Result<Option<m80_image::Crop>, ErrorObject> {
    match m.get("crop") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let c: api::Crop = serde_json::from_value(v.clone()).map_err(|_| {
                invalid("crop", "\"crop\" must be {\"x\", \"y\", \"size\"} in whole pixels")
            })?;
            Ok(Some(m80_image::Crop {
                x: c.x,
                y: c.y,
                size: c.size,
            }))
        }
    }
}

fn opt_list(m: &Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) => a
            .iter()
            .enumerate()
            .map(|(i, v)| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| invalid(&format!("{key}[{i}]"), "a wallpaper id must be a string"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(invalid(key, format!("{key:?} must be a list of wallpaper ids"))),
    }
}

// ---- pictures ----------------------------------------------------------------------------------

/// `ipc.md` Errors for a picture the pipeline refused (`size`: the picture's displayed size, for a crop).
fn picture_error(e: ImageError, size: Option<(u32, u32)>) -> ErrorObject {
    match e {
        ImageError::Unsupported => invalid_why("path", "unsupported", "not a PNG or JPEG file"),
        ImageError::Corrupt(m) => invalid_why("path", "corrupt", format!("the picture is damaged ({m})")),
        ImageError::TooLarge(m) => invalid_why("path", "too_large", format!("the picture is too large ({m})")),
        ImageError::Crop => invalid_why(
            "crop",
            "outside",
            match size {
                Some((w, h)) => format!("the crop square leaves the picture ({w} x {h})"),
                None => "the crop square leaves the picture".to_string(),
            },
        ),
        ImageError::Param(m) => ErrorObject::new(code::INTERNAL_ERROR, m),
    }
}

/// Reads a picture file for `inspect` / `add`: an absolute path, not a directory, at most 64 MiB.
fn read_picture(path: &str) -> Result<Vec<u8>, ErrorObject> {
    use std::io::Read;
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(invalid_why("path", "path", "\"path\" must be an absolute path"));
    }
    tracing::debug!(path = %p.display(), "reading a picture");
    let meta = std::fs::metadata(p).map_err(|e| io_error(format!("the file cannot be read: {e}")))?;
    if meta.is_dir() {
        return Err(invalid_why("path", "path", "\"path\" is a directory"));
    }
    let max = Limits::PICTURE.max_bytes;
    let too_large = || invalid_why("path", "too_large", format!("the file is larger than {} MiB", max >> 20));
    if meta.len() > max {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(p)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| io_error(format!("the file cannot be read: {e}")))?;
    if bytes.len() as u64 > max {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Runs blocking work off the controller task.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ErrorObject> + Send + 'static,
) -> Result<T, ErrorObject> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(ErrorObject::new(code::INTERNAL_ERROR, format!("image task failed: {e}"))))
}

/// Standard base64 without line breaks.
fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(c.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(c.get(2).copied().unwrap_or(0));
        s.push(char::from(A[(n >> 18) as usize & 63]));
        s.push(char::from(A[(n >> 12) as usize & 63]));
        s.push(if c.len() > 1 { char::from(A[(n >> 6) as usize & 63]) } else { '=' });
        s.push(if c.len() > 2 { char::from(A[n as usize & 63]) } else { '=' });
    }
    s
}

/// A PNG's size from its header.
fn png_size(png: &[u8]) -> (u32, u32) {
    let be = |i: usize| {
        png.get(i..i + 4)
            .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    (be(16), be(20))
}

/// `imaging.inspect`: the displayed size and a preview fitted to 448 px (README "Recipes"
/// `source_preview`). A preview too large for one IPC line (a transparent, incompressible picture) is sent
/// flattened over black, as the wallpaper will be.
fn inspect(bytes: &[u8]) -> Result<InspectResult, ErrorObject> {
    let (probe, mut png) =
        m80_image::source_preview(bytes, PREVIEW_LONGEST).map_err(|e| picture_error(e, None))?;
    if png.len() > MAX_RESULT_PNG {
        let img = m80_image::decode(bytes, &Limits::PICTURE).map_err(|e| picture_error(e, None))?;
        let flat = m80_image::flatten(&m80_image::fit(&img, PREVIEW_LONGEST));
        let opaque = m80_image::Rgba8 {
            w: flat.w,
            h: flat.h,
            px: flat.px.iter().map(|p| [p[0], p[1], p[2], 255]).collect(),
        };
        png = m80_image::png(&opaque);
    }
    let (w, h) = png_size(&png);
    Ok(InspectResult {
        w: probe.w,
        h: probe.h,
        format: match probe.format {
            SourceFormat::Png => "png",
            SourceFormat::Jpeg => "jpeg",
            SourceFormat::Svg => "svg",
        }
        .into(),
        preview: Preview {
            w,
            h,
            png_base64: base64(&png),
        },
    })
}

/// `imaging.add` with a path: read, crop (or the centred square), process (README "Recipes" `wallpaper`).
fn process(path: &str, crop: Option<m80_image::Crop>) -> Result<NewPicture, ErrorObject> {
    let bytes = read_picture(path)?;
    let (file, leg) = m80_image::wallpaper(&bytes, crop).map_err(|e| {
        let size = matches!(e, ImageError::Crop)
            .then(|| m80_image::probe(&bytes, &Limits::PICTURE).ok())
            .flatten()
            .map(|p| (p.w, p.h));
        picture_error(e, size)
    })?;
    tracing::debug!(k = leg.k, contrast = leg.contrast, "picture processed");
    Ok(NewPicture {
        id: file.hex()[..16].to_owned(),
        name: store::picture_name(path),
        file,
    })
}

// ---- the feature -------------------------------------------------------------------------------

impl Feature for ImagingFeature {
    fn name(&self) -> &'static str {
        "imaging"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let inner = self.inner.clone();
        let _ = inner
            .config_path
            .set(PathBuf::from(h.status().service.config_path));
        if let Err(e) = self.wallpapers.set(Arc::new(Source(inner.state.clone()))) {
            tracing::warn!(error = %e, "imaging: wallpaper source not set");
        }
        match profile::sections(&h) {
            Some(s) => {
                let _ = inner.sections.set(s);
            }
            None => tracing::info!("imaging: no profile feature; wallpapers reach no device"),
        }
        // what the theme provider builds until something changes
        let keys = inner.active_keys(&h);
        *lock(&inner.last_keys) = Some(keys);
        // subscribed before the starters are processed, so no scope switch is missed meanwhile
        let mut notes = h.feature::<ThemeFeature>().map(ThemeFeature::subscribe_notes);
        let stop = h.shutdown_token();
        Some(tokio::spawn(async move {
            let job = inner.clone();
            let stored = tokio::task::spawn_blocking(move || job.store_starters());
            // A stop during the starters' processing (≈0.5 s in a debug build) is not held up by it: the service's
            // shutdown awaits this task, and the exit record and the lock wait for the shutdown. The processing
            // finishes on the blocking pool by itself.
            tokio::select! {
                () = stop.cancelled() => return,
                r = stored => {
                    if let Err(e) = r {
                        tracing::error!(error = %e, "imaging: starters not processed");
                    }
                }
            }
            inner.ready.send_replace(true);
            inner.signal(&h);
            inner.notify_if_changed(&h);
            let Some(rx) = notes.as_mut() else {
                stop.cancelled().await;
                return;
            };
            loop {
                tokio::select! {
                    () = stop.cancelled() => break,
                    n = rx.recv() => match n {
                        // a scope or theme change: the effective keys (the default too) may differ
                        Ok(ThemeNote::Active(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {
                            inner.signal(&h);
                            inner.notify_if_changed(&h);
                        }
                        Ok(_) => {}
                        Err(broadcast::error::RecvError::Closed) => break,
                    },
                }
            }
        }))
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::IMAGING_GET,
            method::IMAGING_INSPECT,
            method::IMAGING_ADD,
            method::IMAGING_REMOVE,
            method::IMAGING_SET,
            method::IMAGING_IMAGE,
        ]
    }

    fn call<'a>(
        &'a self,
        h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            let inner = &self.inner;
            match m {
                method::IMAGING_GET => {
                    let o = params_object(p)?;
                    let slot = opt_scope(&o, "slot")?;
                    if slot.is_some() && o.get("scope").is_some_and(|v| !v.is_null()) {
                        return Err(invalid("slot", "slot and scope cannot be given together"));
                    }
                    inner.wait_ready().await;
                    let (scope, dw) = theme_state(h);
                    to_json(inner.state().view(scope, slot.unwrap_or(scope), dw.as_deref()))
                }
                method::IMAGING_INSPECT => {
                    let o = params_object(p)?;
                    let path = req_str(&o, "path")?;
                    let r = blocking(move || inspect(&read_picture(&path)?)).await?;
                    to_json(r)
                }
                method::IMAGING_ADD => {
                    let o = params_object(p)?;
                    let path = opt_str(&o, "path")?;
                    let starter = opt_str(&o, "starter")?;
                    let crop = opt_crop(&o)?;
                    let scope = opt_scope(&o, "scope")?;
                    let slot = opt_scope(&o, "slot")?;
                    if scope.is_some() && slot.is_some() {
                        return Err(invalid("slot", "slot and scope cannot be given together"));
                    }
                    inner.wait_ready().await;
                    let (id, picture) = match (path, starter) {
                        (Some(_), Some(_)) => {
                            return Err(invalid("starter", "give a \"path\" or a \"starter\", not both"))
                        }
                        (None, None) => return Err(invalid("path", "imaging.add needs a \"path\" or a \"starter\"")),
                        (None, Some(s)) => {
                            if !starters::is_starter(&s) {
                                return Err(invalid("starter", format!("unknown starter {s:?}")));
                            }
                            (s, None)
                        }
                        (Some(path), None) => {
                            let pic = blocking(move || process(&path, crop)).await?;
                            (pic.id.clone(), Some(pic))
                        }
                    };
                    let state = self.edit(h, scope, slot, Edit::Add(id.clone()), picture).await?;
                    to_json(AddResult { id, state })
                }
                method::IMAGING_REMOVE => {
                    let o = params_object(p)?;
                    let id = req_str(&o, "id")?;
                    let scope = opt_scope(&o, "scope")?;
                    let slot = opt_scope(&o, "slot")?;
                    inner.wait_ready().await;
                    if !inner.state().known(&id) {
                        return Err(invalid_why("id", "unknown", format!("unknown wallpaper {id:?}")));
                    }
                    to_json(self.edit(h, scope, slot, Edit::Remove(id), None).await?)
                }
                method::IMAGING_SET => {
                    let o = params_object(p)?;
                    let wallpapers = opt_list(&o, "wallpapers")?;
                    let rotate_s = opt_u32(&o, "rotate_s")?;
                    let scope = opt_scope(&o, "scope")?;
                    let slot = opt_scope(&o, "slot")?;
                    if wallpapers.is_none() && rotate_s.is_none() && scope.is_none() {
                        return Err(invalid(
                            "wallpapers",
                            "imaging.set needs \"wallpapers\", \"rotate_s\" or \"scope\"",
                        ));
                    }
                    inner.wait_ready().await;
                    let edit = Edit::Set { wallpapers, rotate_s };
                    to_json(self.edit(h, scope, slot, edit, None).await?)
                }
                method::IMAGING_IMAGE => {
                    let o = params_object(p)?;
                    let id = req_str(&o, "id")?;
                    let size = opt_u32(&o, "size")?.unwrap_or(IMAGE_SIZE_DEFAULT);
                    if !(IMAGE_SIZE_MIN..=IMAGE_SIZE_MAX).contains(&size) {
                        return Err(invalid("size", "\"size\" must be 16 to 480"));
                    }
                    inner.wait_ready().await;
                    let file = {
                        let st = inner.state();
                        if !st.known(&id) {
                            return Err(invalid("id", format!("unknown wallpaper {id:?}")));
                        }
                        if starters::is_starter(&id) {
                            starters::processed()
                                .iter()
                                .find(|s| s.id == id)
                                .and_then(|s| s.file.clone())
                                .map(|f| Ok(f.bytes.clone()))
                        } else {
                            st.pictures
                                .contains_key(&id)
                                .then(|| Err(store::picture_file(&st.dir, &id)))
                        }
                    };
                    let png = blocking(move || {
                        let bytes = match file {
                            Some(Ok(b)) => b,
                            Some(Err(path)) => std::fs::read(&path).map_err(|e| {
                                io_error(format!("the stored wallpaper cannot be read: {e}"))
                            })?,
                            None => return Err(io_error("the stored wallpaper is missing")),
                        };
                        m80_image::preview_png(&bytes, size)
                            .map_err(|e| io_error(format!("the stored wallpaper is unreadable: {e}")))
                    })
                    .await?;
                    let (w, h) = png_size(&png);
                    to_json(ImageResult {
                        w,
                        h,
                        png_base64: base64(&png),
                    })
                }
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        // subscribed first so nothing between the snapshot and the stream is lost
        let mut rx = self.inner.notes.subscribe();
        let inner = self.inner.clone();
        let h = h.clone();
        Some(tokio::spawn(async move {
            inner.wait_ready().await;
            let now = inner.active_view(&h);
            if out.try_send(notification_line(notify::IMAGING, &now)).is_err() {
                return;
            }
            loop {
                match rx.recv().await {
                    Ok(v) => {
                        if let Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) =
                            out.try_send(notification_line(notify::IMAGING, v))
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

    #[test]
    fn base64_and_png_size() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        let png = m80_image::png(&m80_image::Rgba8::new(7, 3, vec![[1, 2, 3, 255]; 21]).unwrap());
        assert_eq!(png_size(&png), (7, 3));
        assert_eq!(png_size(b"short"), (0, 0));
    }

    #[test]
    fn picture_errors_name_their_reason() {
        let d = |e: ErrorObject| (e.code, e.data.unwrap());
        assert_eq!(
            d(picture_error(ImageError::Unsupported, None)),
            (code::INVALID_PARAMS, json!({"key": "path", "reason": "unsupported"}))
        );
        assert_eq!(picture_error(ImageError::Unsupported, None).message, "not a PNG or JPEG file");
        assert_eq!(
            d(picture_error(ImageError::Corrupt("x".into()), None)).1["reason"],
            "corrupt"
        );
        assert_eq!(
            d(picture_error(ImageError::TooLarge("x".into()), None)).1["reason"],
            "too_large"
        );
        let crop = picture_error(ImageError::Crop, Some((4032, 3024)));
        assert_eq!(crop.message, "the crop square leaves the picture (4032 x 3024)");
        assert_eq!(crop.data.unwrap(), json!({"key": "crop", "reason": "outside"}));
    }

    #[test]
    fn edits_target_the_named_slot() {
        let t = ImagingFeature::target(Scope::Global, Some(Scope::ThisComputer), None).unwrap();
        assert_eq!((t.slot, t.switch), (Scope::ThisComputer, Some(Scope::ThisComputer)));
        let t = ImagingFeature::target(Scope::Global, Some(Scope::Global), None).unwrap();
        assert_eq!((t.slot, t.switch), (Scope::Global, None));
        let t = ImagingFeature::target(Scope::ThisComputer, None, Some(Scope::Global)).unwrap();
        assert_eq!((t.slot, t.switch), (Scope::Global, None));
        let t = ImagingFeature::target(Scope::ThisComputer, None, None).unwrap();
        assert_eq!((t.slot, t.switch), (Scope::ThisComputer, None));
        let e = ImagingFeature::target(Scope::Global, Some(Scope::Global), Some(Scope::Global)).unwrap_err();
        assert_eq!(e.data.unwrap(), json!({"key": "slot"}));
        assert_eq!(e.message, "slot and scope cannot be given together");
    }
}
