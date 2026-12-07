//! theme — themes on the computer (`docs/contracts/theme/`, IPC `host/docs/ipc/theme.md`).
//!
//! A theme is data: 49 colours and four switches. Sources (JSON) are checked, resolved and
//! validated here ([`source`], [`resolve`], [`validate`]); the effective theme and up to eight user
//! themes reach the device as this computer's profile section `theme.cbor` ([`section`]), handed to
//! the profiles feature through its `SectionProvider` seam ([`provider`]). No method talks to the
//! device. The feature:
//!
//! * embeds the five built-in sources (`design/tokens/themes/<id>.json`) and stores user themes as
//!   source files in the service's data directory (`<data dir>/themes/<id>.json`; tests inject
//!   [`ThemeStoreDir`]);
//! * keeps two slots (global, this computer) and one active scope in the `[theme]` config section,
//!   as power does ([`store`]);
//! * serves `theme.list`, `theme.get`, `theme.set`, `theme.import`, `theme.export`,
//!   `theme.delete`, `theme.validate`, `theme.save` and the `theme` topic; `theme.get {"slot"}` and
//!   `theme.set {"id", "slot"}` read and write either slot without switching the scope, and every
//!   `theme.get` reports the stored `slots` (`docs/contracts/gaps1/` "Row 7"); `theme.save` is
//!   `theme.import` with the source inline ("Row 40");
//! * registers, at start, the `theme` section provider (with the profile part for
//!   `profile.export` / `profile.import`) and the `theme` handler for picks made on the keyboard
//!   ([`pick`], settings-device seam);
//! * takes, at start, the imaging feature's wallpaper keys (`imaging::wallpapers`, imaging seam S2):
//!   the section the provider builds is the theme's own plus `wp` / `wp_rotate_s` of the active
//!   scope and the effective theme's `default-wallpaper`, with their files as assets
//!   ([`section::with_wallpaper`]; theme amendment T1). With no wallpaper it is the theme's own.
//!
//! Every change is all-or-nothing: the new state is computed first, then theme files and
//! config.toml are written (undone on failure), then the state is swapped, then
//! `ProfileSections::changed("theme")` is called exactly when the section bytes changed, then the
//! `active` / `themes` notifications are sent for what changed (`active` first).

pub mod color;
pub mod model;
pub mod resolve;
pub mod section;
pub mod source;
pub mod store;
pub mod validate;

mod pick;
mod provider;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use m80_ipc::api::theme::{
    self as api, method, notify, Active, Problem, Scope, ThemeGet, ThemeImportResult, ThemeList,
    ThemeNote, ThemeSaveResult, ThemeSetResult, ThemeValidateResult,
};
use m80_ipc::api::Empty;
use m80_ipc::rpc::{code, ErrorObject};
use serde_json::{json, Map, Value};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::feature::{
    method_not_found, notification_line, to_json, BoxFuture, ConfigSection, Feature, FeatureInit,
    NotifySink, RpcResult,
};
use crate::features::imaging::{self, Wallpapers};
use crate::features::profile::{self, ProfileSections, SectionContent, SectionProvider};
use crate::features::settings_device::{self, DeviceSettingHandler, Rejection};
use crate::service::ServiceHandle;
use model::{is_builtin, source_problem, Model, Theme};
use store::{Slots, ThemeSection, DEFAULT_THEME, MAX_FILE_BYTES};

/// The `[theme]` config section ([`store`]).
pub const CONFIG: Option<ConfigSection> = Some(ConfigSection {
    name: "theme",
    validate: store::validate_section,
});

/// The user theme store directory (default `<data dir>/themes`); tests insert one into
/// `ServiceOptions::extensions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeStoreDir(pub PathBuf);

/// Builds the feature: the `[theme]` slots, the stored user themes and the built-ins.
pub fn build(init: &mut FeatureInit<'_>) -> Arc<dyn Feature> {
    let section: ThemeSection = init.config.section("theme").unwrap_or_else(|e| {
        tracing::warn!(error = %e, "[theme]: using defaults");
        ThemeSection::default()
    });
    let dir = init
        .extensions
        .take::<ThemeStoreDir>()
        .map_or_else(|| m80_ipc::paths::data_dir().join("themes"), |d| d.0);
    let host_key = match init.config.link.host_id.trim() {
        "" => "local".to_string(),
        id => id.to_ascii_lowercase(),
    };
    Arc::new(ThemeFeature::new(dir, host_key, section))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- errors ------------------------------------------------------------------------------

/// `-32602` naming the offending param in `data.key`.
fn invalid(key: &str, message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, message).with_data(json!({ "key": key }))
}

/// `-32602` with a full `data` object.
fn invalid_data(message: impl Into<String>, data: Value) -> ErrorObject {
    ErrorObject::new(code::INVALID_PARAMS, message).with_data(data)
}

/// `-32004`.
fn io_error(message: impl Into<String>) -> ErrorObject {
    ErrorObject::new(code::IO_ERROR, message)
}

fn unknown_theme(id: &str) -> String {
    format!("unknown theme {id:?}")
}

/// Why `theme.set` (or a pick) was refused.
#[derive(Debug)]
enum SetError {
    Unknown(String),
    NeedsFixing(String, Vec<Problem>),
    Io(String),
}

impl SetError {
    fn rpc(self) -> ErrorObject {
        match self {
            SetError::Unknown(id) => invalid("id", unknown_theme(&id)),
            SetError::NeedsFixing(id, errors) => invalid_data(
                format!("theme {id:?} needs fixing"),
                json!({ "key": "id", "errors": errors }),
            ),
            SetError::Io(e) => io_error(e),
        }
    }

    /// The reason shown on the keyboard ("Theme failed: <reason>").
    fn rejection(self) -> Rejection {
        Rejection(
            match self {
                SetError::Unknown(_) => "unknown theme",
                SetError::NeedsFixing(..) => "theme needs fixing",
                SetError::Io(_) => "could not save",
            }
            .into(),
        )
    }
}

// ---- params --------------------------------------------------------------------------------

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

fn opt_bool(m: &Map<String, Value>, key: &str) -> Result<bool, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(invalid(key, format!("{key:?} must be true or false"))),
    }
}

/// A `Scope` param (`scope`, `slot`): absent or null = None.
fn opt_scope(m: &Map<String, Value>, key: &str) -> Result<Option<Scope>, ErrorObject> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| invalid(key, format!("{key:?} must be \"global\" or \"this_computer\""))),
    }
}

/// Which slot `theme.set` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The active scope's slot (`id` alone; a pick on the keyboard).
    Active,
    /// Make this scope active and, with an `id`, set its slot (`scope`).
    Scope(Scope),
    /// Set this slot and leave the scope as it is (`slot`, gaps1 "Row 7").
    Slot(Scope),
}

/// `theme.set`'s params: the theme id and the [`Target`].
fn set_params(o: &Map<String, Value>) -> Result<(Option<String>, Target), ErrorObject> {
    let id = opt_str(o, "id")?;
    let scope = opt_scope(o, "scope")?;
    let slot = opt_scope(o, "slot")?;
    let target = match (scope, slot) {
        (Some(_), Some(_)) => return Err(invalid("slot", "give either scope or slot, not both")),
        (None, Some(_)) if id.is_none() => {
            return Err(invalid("id", "theme.set with a \"slot\" needs an \"id\""))
        }
        (None, Some(s)) => Target::Slot(s),
        (Some(s), None) => Target::Scope(s),
        (None, None) if id.is_none() => {
            return Err(invalid("id", "theme.set needs an \"id\" or a \"scope\""))
        }
        (None, None) => Target::Active,
    };
    Ok((id, target))
}

fn absolute(path: &str) -> Result<&Path, ErrorObject> {
    let p = Path::new(path);
    if p.is_absolute() {
        Ok(p)
    } else {
        Err(invalid("path", format!("{path:?} is not an absolute path")))
    }
}

// ---- state and changes ---------------------------------------------------------------------

#[derive(Debug, Clone)]
struct State {
    model: Model,
    /// `[theme]` as last loaded or written (other installs' entries are kept).
    config: ThemeSection,
    /// The current section bytes (what `build()` returns).
    bytes: Vec<u8>,
}

/// A file change in the user theme store.
#[derive(Debug)]
enum FileOp {
    Write { id: String, text: String },
    Remove { id: String },
}

/// A state change: the new model, the store files it needs, and a deleted id whose slots (other
/// installs' too) are pointed at graphite.
#[derive(Debug)]
struct Change {
    model: Model,
    files: Vec<FileOp>,
    repoint: Option<String>,
}

impl Change {
    fn model(model: Model) -> Change {
        Change {
            model,
            files: vec![],
            repoint: None,
        }
    }
}

/// The user theme from one stored file.
fn load_user(id: &str, data: Result<Vec<u8>, String>) -> Theme {
    match data {
        Ok(bytes) => Theme::from_bytes(id, false, &bytes),
        Err(e) => Theme {
            id: id.to_owned(),
            builtin: false,
            source: Value::Null,
            text: String::new(),
            resolved: None,
            errors: vec![Problem {
                rule: "source".into(),
                keys: vec![],
                message: format!("cannot read {id}.json: {e}"),
            }],
        },
    }
}

/// A profile part (`docs/contracts/theme/README.md` "Profile part"), checked.
#[derive(Debug)]
struct Part {
    scope: Scope,
    this_computer: Option<String>,
    themes: Vec<Theme>,
}

pub(crate) struct Inner {
    dir: PathBuf,
    host_key: String,
    config_path: OnceLock<PathBuf>,
    sections: OnceLock<Arc<ProfileSections>>,
    /// The imaging feature's wallpaper keys (set at start when that feature is part of the service).
    wallpapers: OnceLock<Arc<Wallpapers>>,
    /// Serialises changes (a change reads the state, writes files, then swaps the state).
    write: Mutex<()>,
    state: Mutex<State>,
    notes: broadcast::Sender<ThemeNote>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThemeInner")
            .field("dir", &self.dir)
            .field("host_key", &self.host_key)
            .finish()
    }
}

impl Inner {
    fn new(dir: PathBuf, host_key: String, config: ThemeSection) -> Inner {
        let mut users = BTreeMap::new();
        for (id, data) in store::read_store(&dir) {
            if is_builtin(&id) {
                tracing::warn!(id, "theme store: a file named after a built-in theme is ignored");
                continue;
            }
            let t = load_user(&id, data);
            if !t.errors.is_empty() {
                tracing::warn!(id, errors = ?t.errors, "stored theme fails the current rules");
            }
            users.insert(id, Arc::new(t));
        }
        let model = Model::new(users, config.slots(&host_key));
        let bytes = model.section();
        let (notes, _) = broadcast::channel(64);
        Inner {
            dir,
            host_key,
            config_path: OnceLock::new(),
            sections: OnceLock::new(),
            wallpapers: OnceLock::new(),
            write: Mutex::new(()),
            state: Mutex::new(State {
                model,
                config,
                bytes,
            }),
            notes,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn snapshot(&self) -> State {
        self.state().clone()
    }

    /// What the provider builds: the theme's own section plus the wallpaper keys of the active scope
    /// for the effective theme's `default-wallpaper`, and their files as assets. The keys are asked
    /// for outside the state lock.
    fn section_content(&self) -> SectionContent {
        let (bytes, scope, default_wallpaper) = {
            let st = self.state();
            let (_, r) = st.model.effective();
            (st.bytes.clone(), st.model.slots.scope, r.default_wallpaper.clone())
        };
        let keys = self
            .wallpapers
            .get()
            .map(|w| w.keys(scope, default_wallpaper.as_deref()))
            .unwrap_or_default();
        SectionContent {
            bytes: section::with_wallpaper(&bytes, &keys),
            assets: keys.assets,
        }
    }

    /// Persists `ch` (store files, then config.toml; undone on failure), swaps the state in,
    /// signals the profile feature if the section bytes changed and notifies what changed. The
    /// caller holds `self.write`.
    fn commit(&self, old: &State, ch: Change) -> Result<(), String> {
        let mut config = old.config.clone();
        if let Some(id) = &ch.repoint {
            config = config.repointed(id, DEFAULT_THEME);
        }
        let write_config = config != old.config || ch.model.slots != old.model.slots;
        if write_config {
            config = config.with_slots(&ch.model.slots, &self.host_key);
        }
        let mut undo: Vec<(PathBuf, Option<Vec<u8>>)> = vec![];
        for op in &ch.files {
            let (id, r) = match op {
                FileOp::Write { id, text } => {
                    let path = store::theme_file(&self.dir, id);
                    let prev = std::fs::read(&path).ok();
                    let r = std::fs::create_dir_all(&self.dir)
                        .and_then(|()| store::write_atomic(&path, text.as_bytes()));
                    if r.is_ok() {
                        undo.push((path, prev));
                    }
                    (id, r)
                }
                FileOp::Remove { id } => {
                    let path = store::theme_file(&self.dir, id);
                    let prev = std::fs::read(&path).ok();
                    let r = match std::fs::remove_file(&path) {
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        r => r,
                    };
                    if r.is_ok() {
                        undo.push((path, prev));
                    }
                    (id, r)
                }
            };
            if let Err(e) = r {
                rollback(undo);
                return Err(format!("theme store {}: {id}.json: {e}", self.dir.display()));
            }
        }
        if write_config {
            let written = match self.config_path.get() {
                Some(path) => store::write_section(path, &config).map(drop),
                None => Err("no configuration file".to_string()),
            };
            if let Err(e) = written {
                rollback(undo);
                return Err(format!("the configuration could not be written: {e}"));
            }
        }
        let bytes = ch.model.section();
        let (old_active, new_active) = (old.model.active(), ch.model.active());
        let (old_list, new_list) = (old.model.list(), ch.model.list());
        {
            let mut st = self.state();
            st.model = ch.model;
            if write_config {
                st.config = config;
            }
            st.bytes = bytes.clone();
        }
        if bytes != old.bytes {
            if let Some(s) = self.sections.get() {
                s.changed("theme");
            }
        }
        if new_active != old_active {
            let _ = self.notes.send(ThemeNote::Active(Box::new(new_active)));
        }
        if new_list != old_list {
            let _ = self.notes.send(ThemeNote::Themes(new_list));
        }
        Ok(())
    }

    // ---- operations (the IPC methods, the keyboard pick, the profile part) ----------------

    fn list(&self) -> ThemeList {
        ThemeList {
            themes: self.state().model.list(),
        }
    }

    /// `theme.get`: the theme `id` names, or the one `slot` puts in effect, or (neither) the one
    /// in effect; with the theme in effect and the stored slots.
    fn get(&self, id: Option<&str>, slot: Option<Scope>) -> Result<ThemeGet, ErrorObject> {
        let st = self.state();
        let m = &st.model;
        let t = match (id, slot) {
            (Some(_), Some(_)) => return Err(invalid("slot", "give either id or slot, not both")),
            (Some(id), None) => m.find(id).ok_or_else(|| invalid("id", unknown_theme(id)))?,
            (None, Some(slot)) => m.in_effect(slot).0,
            (None, None) => m.effective().0,
        };
        Ok(ThemeGet {
            id: t.id.clone(),
            builtin: t.builtin,
            source: t.source.clone(),
            theme: t.valid().map(resolve::Resolved::to_api),
            errors: t.errors.clone(),
            active: m.active(),
            slots: Some(m.stored_slots()),
        })
    }

    /// `theme.set` (and a pick: `Target::Active`). A target without an id only switches the
    /// scope; `Target::Slot` always comes with an id ([`set_params`]).
    fn set(&self, id: Option<String>, target: Target) -> Result<Active, SetError> {
        let _w = lock(&self.write);
        let old = self.snapshot();
        if let Some(id) = &id {
            match old.model.find(id) {
                None => return Err(SetError::Unknown(id.clone())),
                Some(t) if !t.errors.is_empty() => {
                    return Err(SetError::NeedsFixing(id.clone(), t.errors.clone()))
                }
                Some(_) => {}
            }
        }
        let mut m = old.model.clone();
        match (target, id) {
            // that slot, the scope as it is: the inactive one changes only the configuration
            (Target::Slot(slot), Some(id)) => m.slots = m.slots.with_slot(slot, &id),
            (Target::Slot(_), None) => {}
            (target, id) => {
                let scope = match target {
                    Target::Scope(s) => s,
                    _ => m.slots.scope,
                };
                m.slots.scope = scope;
                match (scope, id) {
                    (Scope::Global, Some(id)) => m.slots.global = id,
                    (Scope::ThisComputer, Some(id)) => m.slots.this_computer = Some(id),
                    // the "this computer" slot starts as a copy of the global one when first used
                    (Scope::ThisComputer, None) if m.slots.this_computer.is_none() => {
                        m.slots.this_computer = Some(m.slots.global.clone());
                    }
                    _ => {}
                }
            }
        }
        if m.slots == old.model.slots {
            return Ok(old.model.active());
        }
        let active = m.active();
        self.commit(&old, Change::model(m)).map_err(SetError::Io)?;
        Ok(active)
    }

    /// `theme.save`: exactly `theme.import` with the source given inline (gaps1 "Row 40").
    fn save(&self, source: &Value, replace: bool) -> Result<String, ErrorObject> {
        let size = serde_json::to_vec(source).map_or(usize::MAX, |b| b.len());
        if size as u64 > MAX_FILE_BYTES {
            return Err(invalid("source", "the source is larger than 64 KiB"));
        }
        let (parsed, r, findings) = model::check(source).map_err(|p| {
            invalid_data(
                "the source is not a valid theme",
                json!({ "key": "source", "errors": [p] }),
            )
        })?;
        if !findings.is_empty() {
            return Err(invalid_data(
                "the theme does not pass validation",
                json!({ "key": "source", "errors": findings }),
            ));
        }
        self.store(source.clone(), &parsed, r, replace, |id| {
            format!("a user theme {id:?} exists; save with \"replace\": true to overwrite it")
        })
    }

    /// Stores a user theme that passed every check (`theme.import`, `theme.save`): refuses a
    /// built-in id, and an existing user id without `replace` (`exists` words that refusal);
    /// writes the canonical file, then commits.
    fn store(
        &self,
        v: Value,
        parsed: &source::Parsed,
        r: resolve::Resolved,
        replace: bool,
        exists: impl FnOnce(&str) -> String,
    ) -> Result<String, ErrorObject> {
        let id = r.id.clone();
        if is_builtin(&id) {
            return Err(invalid("id", format!("theme {id:?} is built in and cannot be replaced")));
        }
        let _w = lock(&self.write);
        let old = self.snapshot();
        if old.model.users.contains_key(&id) && !replace {
            return Err(invalid("id", exists(&id)));
        }
        let theme = Theme::user(v, parsed, r);
        let mut ch = Change::model(old.model.clone());
        ch.files.push(FileOp::Write {
            id: id.clone(),
            text: theme.text.clone(),
        });
        ch.model.users.insert(id.clone(), Arc::new(theme));
        self.commit(&old, ch)
            .map_err(|e| io_error(format!("theme {id:?} not stored: {e}")))?;
        Ok(id)
    }

    fn import(&self, path: &str, replace: bool) -> Result<String, ErrorObject> {
        let p = absolute(path)?;
        let meta = std::fs::metadata(p).map_err(|e| io_error(format!("cannot read {path}: {e}")))?;
        if meta.is_dir() {
            return Err(invalid("path", format!("{path} is a directory")));
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(invalid("path", format!("{path} is larger than 64 KiB")));
        }
        let bytes = std::fs::read(p).map_err(|e| io_error(format!("cannot read {path}: {e}")))?;
        let not_a_theme = |errors: Vec<Problem>| {
            invalid_data(
                format!("{path} is not a valid theme"),
                json!({ "key": "path", "errors": errors }),
            )
        };
        let v = source::parse_bytes(&bytes).map_err(|e| not_a_theme(vec![source_problem(&e)]))?;
        let (parsed, r, findings) = model::check(&v).map_err(|p| not_a_theme(vec![p]))?;
        if !findings.is_empty() {
            return Err(not_a_theme(findings));
        }
        self.store(v, &parsed, r, replace, |id| {
            format!("theme {id:?} already exists (import with \"replace\": true to replace it)")
        })
    }

    fn export(&self, id: &str, path: &str) -> Result<(), ErrorObject> {
        let text = {
            let st = self.state();
            let t = st.model.find(id).ok_or_else(|| invalid("id", unknown_theme(id)))?;
            t.text.clone()
        };
        let p = absolute(path)?;
        if p.is_dir() {
            return Err(invalid("path", format!("{path} is a directory")));
        }
        if text.is_empty() {
            return Err(io_error(format!("the stored file of theme {id:?} is unreadable")));
        }
        store::write_atomic(p, text.as_bytes())
            .map_err(|e| io_error(format!("cannot write {path}: {e}")))
    }

    fn delete(&self, id: &str) -> Result<(), ErrorObject> {
        if is_builtin(id) {
            return Err(invalid_data(
                format!("theme {id:?} is built in and cannot be deleted"),
                json!({ "key": "id", "reason": "builtin" }),
            ));
        }
        let _w = lock(&self.write);
        let old = self.snapshot();
        if !old.model.users.contains_key(id) {
            return Err(invalid_data(
                unknown_theme(id),
                json!({ "key": "id", "reason": "unknown" }),
            ));
        }
        let mut m = old.model.clone();
        m.users.remove(id);
        if m.slots.global == id {
            m.slots.global = DEFAULT_THEME.into();
        }
        if m.slots.this_computer.as_deref() == Some(id) {
            m.slots.this_computer = Some(DEFAULT_THEME.into());
        }
        let ch = Change {
            model: m,
            files: vec![FileOp::Remove { id: id.to_owned() }],
            repoint: Some(id.to_owned()),
        };
        self.commit(&old, ch)
            .map_err(|e| io_error(format!("theme {id:?} not deleted: {e}")))
    }

    fn validate(&self, source: &Value) -> ThemeValidateResult {
        match model::check(source) {
            Err(p) => ThemeValidateResult {
                valid: false,
                errors: vec![p],
                theme: None,
            },
            Ok((_, r, findings)) => ThemeValidateResult {
                valid: findings.is_empty(),
                errors: findings,
                theme: Some(r.to_api()),
            },
        }
    }

    /// A pick on the keyboard (`DeviceSettingHandler::apply` for the key `theme`): exactly
    /// `theme.set {"id"}` on the active scope.
    fn pick(&self, value: &m80_proto::Value) -> Result<(), Rejection> {
        let Some(id) = value.as_text() else {
            return Err(Rejection("unknown theme".into()));
        };
        self.set(Some(id.to_owned()), Target::Active)
            .map(drop)
            .map_err(SetError::rejection)
    }

    // ---- profile part --------------------------------------------------------------------

    fn export_part(&self) -> Value {
        let st = self.state();
        let s = &st.model.slots;
        let themes: Vec<Value> = st
            .model
            .users
            .values()
            .filter(|t| t.source.is_object())
            .map(|t| t.source.clone())
            .collect();
        json!({
            "scope": s.scope,
            "this_computer": s.this_computer,
            "user_themes": themes,
        })
    }

    fn parse_part(v: &Value, m: &Model) -> Result<Part, String> {
        const MEMBERS: [&str; 3] = ["scope", "this_computer", "user_themes"];
        let o = v.as_object().ok_or("the theme part is not a JSON object")?;
        if let Some(k) = o.keys().find(|k| !MEMBERS.contains(&k.as_str())) {
            return Err(format!("theme part: unknown member {k:?}"));
        }
        if let Some(k) = MEMBERS.iter().find(|k| !o.contains_key(**k)) {
            return Err(format!("theme part: {k:?} is missing"));
        }
        let scope: Scope = serde_json::from_value(o["scope"].clone())
            .map_err(|_| format!("theme part: bad scope {}", o["scope"]))?;
        let list = o["user_themes"]
            .as_array()
            .ok_or("theme part: \"user_themes\" is not an array")?;
        let mut themes: Vec<Theme> = vec![];
        for (i, src) in list.iter().enumerate() {
            let label = src["id"]
                .as_str()
                .map_or_else(|| format!("#{}", i + 1), |id| format!("{id:?}"));
            let bad = |what: String| format!("theme part: user theme {label}: {what}");
            let (parsed, r, findings) = model::check(src).map_err(|p| bad(p.message))?;
            if !findings.is_empty() {
                let all: Vec<String> = findings.into_iter().map(|f| f.message).collect();
                return Err(bad(all.join("; ")));
            }
            if is_builtin(&r.id) {
                return Err(bad("the id of a built-in theme".into()));
            }
            if themes.iter().any(|t| t.id == r.id) {
                return Err(bad("listed twice".into()));
            }
            themes.push(Theme::user(src.clone(), &parsed, r));
        }
        let this_computer = match &o["this_computer"] {
            Value::Null => None,
            Value::String(id) => {
                let known = is_builtin(id)
                    || m.users.contains_key(id)
                    || themes.iter().any(|t| &t.id == id);
                if !known {
                    return Err(format!("theme part: \"this_computer\" names no theme ({id:?})"));
                }
                Some(id.clone())
            }
            other => return Err(format!("theme part: bad \"this_computer\" {other}")),
        };
        Ok(Part {
            scope,
            this_computer,
            themes,
        })
    }

    fn check_part(&self, part: Option<&Value>) -> Result<(), String> {
        match part {
            None => Ok(()),
            Some(v) => Inner::parse_part(v, &self.state().model).map(drop),
        }
    }

    fn apply_part(&self, part: Option<&Value>) -> Result<(), String> {
        let _w = lock(&self.write);
        let old = self.snapshot();
        let mut ch = Change::model(old.model.clone());
        match part {
            // no part: global scope, the "this computer" slot cleared; user themes stay
            None => {
                ch.model.slots.scope = Scope::Global;
                ch.model.slots.this_computer = None;
            }
            Some(v) => {
                let part = Inner::parse_part(v, &old.model)?;
                for t in part.themes {
                    ch.files.push(FileOp::Write {
                        id: t.id.clone(),
                        text: t.text.clone(),
                    });
                    ch.model.users.insert(t.id.clone(), Arc::new(t));
                }
                let s = &mut ch.model.slots;
                s.scope = part.scope;
                s.this_computer = part.this_computer;
                if s.scope == Scope::ThisComputer && s.this_computer.is_none() {
                    s.this_computer = Some(s.global.clone());
                }
            }
        }
        self.commit(&old, ch)
    }
}

/// Puts back the store files a failed change wrote or removed (best effort).
fn rollback(undo: Vec<(PathBuf, Option<Vec<u8>>)>) {
    for (path, prev) in undo.into_iter().rev() {
        let r = match prev {
            Some(bytes) => store::write_atomic(&path, &bytes),
            None => std::fs::remove_file(&path),
        };
        if let Err(e) = r {
            tracing::warn!(path = %path.display(), error = %e, "theme store: could not undo");
        }
    }
}

// ---- the feature ---------------------------------------------------------------------------

/// The theme feature.
#[derive(Debug)]
pub struct ThemeFeature {
    inner: Arc<Inner>,
}

impl ThemeFeature {
    fn new(dir: PathBuf, host_key: String, config: ThemeSection) -> ThemeFeature {
        ThemeFeature {
            inner: Arc::new(Inner::new(dir, host_key, config)),
        }
    }

    /// The user theme store directory (default `<data dir>/themes`, or the injected
    /// [`ThemeStoreDir`]).
    pub fn store_dir(&self) -> &Path {
        &self.inner.dir
    }

    /// The theme in effect.
    pub fn active(&self) -> Active {
        self.inner.state().model.active()
    }

    /// This computer's current `theme.cbor` (with the wallpaper keys, as the provider builds it).
    pub fn section_bytes(&self) -> Vec<u8> {
        self.inner.section_content().bytes
    }

    /// The slots and the active scope.
    pub fn slots(&self) -> Slots {
        self.inner.state().model.slots.clone()
    }

    /// `theme` notifications as they happen.
    pub fn subscribe_notes(&self) -> broadcast::Receiver<ThemeNote> {
        self.inner.notes.subscribe()
    }

    /// The `theme` section provider (registered with the profile feature at start).
    pub fn section_provider(&self) -> Arc<dyn SectionProvider> {
        Arc::new(provider::ThemeSectionProvider(self.inner.clone()))
    }

    /// The handler of the `theme` key reported by the keyboard (registered at start).
    pub fn pick_handler(&self) -> Arc<dyn DeviceSettingHandler> {
        Arc::new(pick::ThemePickHandler(self.inner.clone()))
    }
}

impl Feature for ThemeFeature {
    fn name(&self) -> &'static str {
        "theme"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn start(self: Arc<Self>, h: ServiceHandle) -> Option<JoinHandle<()>> {
        let _ = self
            .inner
            .config_path
            .set(PathBuf::from(h.status().service.config_path));
        match imaging::wallpapers(&h) {
            Some(w) => {
                let _ = self.inner.wallpapers.set(w);
            }
            None => tracing::info!("theme: no imaging feature; the theme section carries no wallpaper"),
        }
        match profile::sections(&h) {
            Some(s) => {
                let _ = self.inner.sections.set(s.clone());
                if let Err(e) = s.register(self.section_provider()) {
                    tracing::warn!(error = %e, "theme: section provider not registered");
                }
            }
            None => tracing::info!("theme: no profile feature; the theme reaches no device"),
        }
        match settings_device::device_settings(&h) {
            Some(d) => {
                if let Err(e) = d.register(self.pick_handler()) {
                    tracing::warn!(error = %e, "theme: keyboard pick handler not registered");
                }
            }
            None => tracing::info!("theme: no settings_device feature; keyboard picks are not applied"),
        }
        None
    }

    fn methods(&self) -> &'static [&'static str] {
        &[
            method::THEME_LIST,
            method::THEME_GET,
            method::THEME_SET,
            method::THEME_IMPORT,
            method::THEME_EXPORT,
            method::THEME_DELETE,
            method::THEME_VALIDATE,
            method::THEME_SAVE,
        ]
    }

    fn call<'a>(
        &'a self,
        _h: &'a ServiceHandle,
        m: &'a str,
        p: Option<Value>,
    ) -> BoxFuture<'a, RpcResult> {
        Box::pin(async move {
            let inner = &self.inner;
            match m {
                method::THEME_LIST => to_json(inner.list()),
                method::THEME_GET => {
                    let o = params_object(p)?;
                    let id = opt_str(&o, "id")?;
                    let slot = opt_scope(&o, "slot")?;
                    to_json(inner.get(id.as_deref(), slot)?)
                }
                method::THEME_SET => {
                    let o = params_object(p)?;
                    let (id, target) = set_params(&o)?;
                    let active = inner.set(id, target).map_err(SetError::rpc)?;
                    to_json(ThemeSetResult { active })
                }
                method::THEME_IMPORT => {
                    let o = params_object(p)?;
                    let path = req_str(&o, "path")?;
                    let replace = opt_bool(&o, "replace")?;
                    let id = inner.import(&path, replace)?;
                    to_json(ThemeImportResult { id })
                }
                method::THEME_EXPORT => {
                    let o = params_object(p)?;
                    let id = req_str(&o, "id")?;
                    let path = req_str(&o, "path")?;
                    inner.export(&id, &path)?;
                    to_json(Empty {})
                }
                method::THEME_DELETE => {
                    let o = params_object(p)?;
                    let id = req_str(&o, "id")?;
                    inner.delete(&id)?;
                    to_json(Empty {})
                }
                method::THEME_VALIDATE => {
                    let o = params_object(p)?;
                    let source = o
                        .get("source")
                        .ok_or_else(|| invalid("source", "\"source\" is required"))?;
                    to_json(inner.validate(source))
                }
                method::THEME_SAVE => {
                    let o = params_object(p)?;
                    let source = match o.get("source") {
                        None | Some(Value::Null) => {
                            return Err(invalid("source", "\"source\" is required"))
                        }
                        Some(v) => v,
                    };
                    let replace = opt_bool(&o, "replace")?;
                    let id = inner.save(source, replace)?;
                    to_json(ThemeSaveResult { id })
                }
                other => Err(method_not_found(other)),
            }
        })
    }

    fn topics(&self) -> &'static [&'static str] {
        api::TOPICS
    }

    fn subscribe(&self, _h: &ServiceHandle, _topic: &str, out: NotifySink) -> Option<JoinHandle<()>> {
        // Subscribe first so nothing between the snapshot and the stream is lost.
        let rx = self.inner.notes.subscribe();
        let (active, list) = {
            let st = self.inner.state();
            (st.model.active(), st.model.list())
        };
        for n in [ThemeNote::Active(Box::new(active)), ThemeNote::Themes(list)] {
            let _ = out.try_send(notification_line(notify::THEME, n));
        }
        Some(crate::feature::forward(rx, notify::THEME, out))
    }
}
