//! `deck.set`'s rules (ipc.md "deck.set", README "Action types"), shared by `profile.import`
//! (`check_import`: no file-system path is checked), `deck.test` (the action) and the start-up check
//! of a stored `config.json`. The first problem is reported, with `data.key` naming it and
//! `data.reason` where the table lists one; nothing is written here.

use std::collections::BTreeSet;
use std::path::Path;

use m80_ipc::api::deck::{Action, ButtonCfg, PageCfg};
use m80_ipc::rpc::{code, ErrorObject};
use m80_proto::chan::deck::valid_id;
use serde_json::{json, Map, Value};

use super::actions::DeckActions;
use super::codec;
use super::exec::keys;
use super::exec::MediaKey;
use super::library::Library;
use super::render::Renderer;

/// The built-in action types, in `deck.actions` order.
pub const BUILTIN_TYPES: [&str; 7] = ["command", "open", "hotkey", "media", "text", "page", "multi"];
/// Largest image file accepted (`unreadable` above).
pub const IMAGE_MAX_BYTES: u64 = 20 << 20;
/// The stored image's longer side.
pub const IMAGE_LONGEST: u32 = 448;
/// An unregistered plugin type's params, encoded, at most.
pub const PLUGIN_PARAMS_MAX: usize = 16 * 1024;

/// A rule broken: `-32602` with `data.key` (and `data.reason`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    /// The member, e.g. `pages[0].buttons[2].hue`.
    pub key: String,
    /// The table's reason, if any.
    pub reason: Option<&'static str>,
    /// For people.
    pub message: String,
}

impl Invalid {
    fn new(key: impl Into<String>, message: impl Into<String>) -> Invalid {
        Invalid {
            key: key.into(),
            reason: None,
            message: message.into(),
        }
    }

    fn why(key: impl Into<String>, reason: &'static str, message: impl Into<String>) -> Invalid {
        Invalid {
            key: key.into(),
            reason: Some(reason),
            message: message.into(),
        }
    }

    /// The JSON-RPC error.
    pub fn rpc(&self) -> ErrorObject {
        let mut data = json!({ "key": self.key });
        if let Some(r) = self.reason {
            data["reason"] = json!(r);
        }
        ErrorObject::new(code::INVALID_PARAMS, self.message.clone()).with_data(data)
    }

    /// The same problem below another key (`deck.test`'s `action`, a section part).
    pub fn prefixed(mut self, prefix: &str) -> Invalid {
        self.key = format!("{prefix}{}", self.key);
        self
    }
}

type R<T> = Result<T, Invalid>;

/// What is being validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `deck.set`: paths are checked and images given by path are decoded.
    Set,
    /// `profile.import`'s part: no file-system path is checked; `icon_src` is `lib:` or `img:`.
    Import,
    /// A stored `config.json` at start: structure only.
    Stored,
}

/// An image given by path in `deck.set`, decoded and ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewImage {
    /// SHA-256 hex of the PNG.
    pub sha: String,
    /// The normalised image (longer side at most 448 px) as PNG.
    pub png: Vec<u8>,
}

/// One validated button.
#[derive(Debug, Clone, PartialEq)]
pub struct ButtonIn {
    /// The button as it will be stored (`icon` None, `imported` false, `state` None; a path
    /// `icon_src` already replaced by `img:<sha>` of [`ButtonIn::image`]).
    pub cfg: ButtonCfg,
    /// The params carried `"imported": false` (confirmed).
    pub confirm: bool,
    /// An image given by path.
    pub image: Option<NewImage>,
}

/// One validated page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageIn {
    /// The page (buttons empty; see `buttons`).
    pub page: PageCfg,
    /// Its buttons, in (`y`, `x`) order.
    pub buttons: Vec<ButtonIn>,
}

/// What the rules are checked against.
pub struct Ctx<'a> {
    /// The mode.
    pub mode: Mode,
    /// The stored configuration (an action unchanged from it is not checked for existence again).
    pub old: &'a [PageCfg],
    /// The icon library.
    pub library: &'a Library,
    /// The plugin action types.
    pub actions: &'a DeckActions,
    /// Whether an `img:<sha>` is held (stored images; for an import, the part's images).
    pub has_image: &'a dyn Fn(&str) -> bool,
    /// Decodes images given by path (`deck.set`).
    pub renderer: &'a dyn Renderer,
}

impl std::fmt::Debug for Ctx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ctx").field("mode", &self.mode).finish()
    }
}

// ---- value helpers ------------------------------------------------------------------------

fn obj<'v>(v: &'v Value, key: &str, what: &str) -> R<&'v Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| Invalid::new(key, format!("{what} must be an object")))
}

fn uint(m: &Map<String, Value>, k: &str, key: &str, default: Option<u64>) -> R<u64> {
    match (m.get(k), default) {
        (None | Some(Value::Null), Some(d)) => Ok(d),
        (None | Some(Value::Null), None) => Err(Invalid::new(key, format!("{k} is required"))),
        (Some(v), _) => v
            .as_u64()
            .ok_or_else(|| Invalid::new(key, format!("{k} must be a whole number"))),
    }
}

fn text<'v>(m: &'v Map<String, Value>, k: &str, key: &str) -> R<Option<&'v str>> {
    match m.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(Invalid::new(key, format!("{k} must be text"))),
    }
}

fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// `[a-z0-9_-]+ "." [a-z0-9_.-]+`: the form of a plugin action type.
pub fn plugin_type_form(id: &str) -> bool {
    let Some((p, n)) = id.split_once('.') else {
        return false;
    };
    let ok = |s: &str, dot: bool| {
        !s.is_empty()
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-' || (dot && b == b'.')
            })
    };
    ok(p, false) && ok(n, true)
}

fn absolute(p: &str) -> bool {
    Path::new(p).is_absolute()
}

/// A URL `<scheme>:<rest>` with a scheme of 2 or more characters `[A-Za-z][A-Za-z0-9+.-]+`.
fn is_url(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else {
        return false;
    };
    let b = scheme.as_bytes();
    b.len() >= 2
        && b[0].is_ascii_alphabetic()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
}

fn env_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn only(m: &Map<String, Value>, allowed: &[&str], key: &str) -> R<()> {
    match m.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(Invalid::new(
            format!("{key}.{k}"),
            format!("{k} is not a parameter of this action"),
        )),
        None => Ok(()),
    }
}

// ---- actions --------------------------------------------------------------------------------

/// Validates an action (`key` names it, e.g. `pages[0].buttons[1].action`). `pages`: the page ids
/// a `page` action may name; `check`: whether paths must exist on this computer.
pub fn action(ctx: &Ctx<'_>, v: &Value, key: &str, pages: &[String], check: bool) -> R<Action> {
    action_at(ctx, v, key, pages, check, true)
}

fn action_at(
    ctx: &Ctx<'_>,
    v: &Value,
    key: &str,
    pages: &[String],
    check: bool,
    multi_ok: bool,
) -> R<Action> {
    let m = obj(v, key, "the action")?;
    let tkey = format!("{key}.type");
    let kind = match m.get("type") {
        Some(Value::String(s)) => s.clone(),
        _ => return Err(Invalid::new(tkey, "the action needs a type")),
    };
    let pkey = format!("{key}.params");
    let params = match m.get("params") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(p @ Value::Object(_)) => p.clone(),
        Some(_) => return Err(Invalid::new(pkey, "params must be an object")),
    };
    let p = params.as_object().cloned().unwrap_or_default();
    match kind.as_str() {
        "command" => command(&p, &pkey, check)?,
        "open" => open(&p, &pkey, check)?,
        "hotkey" => {
            only(&p, &["keys"], &pkey)?;
            let k = format!("{pkey}.keys");
            let list: Option<Vec<String>> = p.get("keys").and_then(Value::as_array).and_then(|a| {
                a.iter()
                    .map(|x| x.as_str().map(str::to_owned))
                    .collect()
            });
            if list.as_deref().and_then(keys::parse).is_none() {
                return Err(Invalid::why(
                    k,
                    "keys",
                    "keys must be up to four different modifiers (ctrl, alt, shift, meta), then one key",
                ));
            }
        }
        "media" => {
            only(&p, &["key"], &pkey)?;
            if p.get("key")
                .and_then(Value::as_str)
                .and_then(MediaKey::parse)
                .is_none()
            {
                return Err(Invalid::new(
                    format!("{pkey}.key"),
                    "key must be play_pause, next, previous, stop, volume_up, volume_down or mute",
                ));
            }
        }
        "text" => {
            only(&p, &["text"], &pkey)?;
            let k = format!("{pkey}.text");
            match p.get("text").and_then(Value::as_str) {
                Some(t) if !t.is_empty() && t.len() <= 4096 && !t.contains('\0') => {}
                _ => return Err(Invalid::new(k, "text must be 1 to 4096 bytes")),
            }
        }
        "page" => {
            only(&p, &["page"], &pkey)?;
            let k = format!("{pkey}.page");
            match p.get("page").and_then(Value::as_str) {
                Some(id) if pages.iter().any(|x| x == id) => {}
                _ => return Err(Invalid::new(k, "page must be a page of this configuration")),
            }
        }
        "multi" if multi_ok => {
            only(&p, &["steps", "delay_ms"], &pkey)?;
            let k = format!("{pkey}.steps");
            let steps = p
                .get("steps")
                .and_then(Value::as_array)
                .filter(|s| (1..=16).contains(&s.len()))
                .ok_or_else(|| Invalid::new(&k, "steps must be 1 to 16 actions"))?;
            // stored normalised (every step with its `params` object), as the run reads them
            let mut normal = Vec::with_capacity(steps.len());
            for (i, s) in steps.iter().enumerate() {
                let a = action_at(ctx, s, &format!("{k}[{i}]"), pages, check, false)?;
                normal.push(serde_json::to_value(a).unwrap_or(Value::Null));
            }
            if let Some(d) = p.get("delay_ms") {
                if !d.as_u64().is_some_and(|d| d <= 10_000) {
                    return Err(Invalid::new(
                        format!("{pkey}.delay_ms"),
                        "delay_ms must be 0 to 10000",
                    ));
                }
            }
            let mut params = params.clone();
            params["steps"] = Value::Array(normal);
            return Ok(Action { kind, params });
        }
        "multi" => return Err(Invalid::new(tkey, "a step cannot be several steps")),
        other => match ctx.actions.get(other) {
            Some(t) => t.validate(&params).map_err(|e| {
                Invalid::new(format!("{pkey}.{}", e.key), e.message)
            })?,
            None if plugin_type_form(other) && other.len() <= 64 => {
                let n = serde_json::to_vec(&params).map(|b| b.len()).unwrap_or(usize::MAX);
                if n > PLUGIN_PARAMS_MAX {
                    return Err(Invalid::new(pkey, "params of at most 16 KiB"));
                }
            }
            None => return Err(Invalid::new(tkey, format!("unknown action type {other:?}"))),
        },
    }
    Ok(Action { kind, params })
}

fn command(p: &Map<String, Value>, pkey: &str, check: bool) -> R<()> {
    only(p, &["program", "args", "cwd", "env"], pkey)?;
    let k = format!("{pkey}.program");
    let program = match p.get("program") {
        Some(Value::String(s)) if !s.is_empty() => s,
        _ => return Err(Invalid::new(k, "the program is required")),
    };
    if program.len() > 1024 || program.contains('\0') {
        return Err(Invalid::new(k, "the program must be a path of at most 1024 bytes"));
    }
    if !absolute(program) {
        return Err(Invalid::why(k, "absolute", "the program must be an absolute path"));
    }
    if check && !Path::new(program).is_file() {
        return Err(Invalid::why(k, "missing", format!("{program} does not exist")));
    }
    if let Some(a) = p.get("args") {
        let k = format!("{pkey}.args");
        let list = a
            .as_array()
            .filter(|l| l.len() <= 64)
            .ok_or_else(|| Invalid::new(&k, "args must be at most 64 texts"))?;
        for (i, x) in list.iter().enumerate() {
            match x.as_str() {
                Some(s) if s.len() <= 4096 && !s.contains('\0') => {}
                _ => {
                    return Err(Invalid::new(
                        format!("{k}[{i}]"),
                        "an argument is text of at most 4096 bytes",
                    ))
                }
            }
        }
    }
    if let Some(c) = p.get("cwd") {
        let k = format!("{pkey}.cwd");
        let c = c
            .as_str()
            .filter(|c| !c.is_empty() && c.len() <= 1024 && !c.contains('\0'))
            .ok_or_else(|| Invalid::new(&k, "the working folder must be a path"))?;
        if !absolute(c) {
            return Err(Invalid::why(k, "absolute", "the working folder must be an absolute path"));
        }
        if check && !Path::new(c).is_dir() {
            return Err(Invalid::why(k, "missing", format!("{c} is not a folder")));
        }
    }
    if let Some(e) = p.get("env") {
        let k = format!("{pkey}.env");
        let m = e
            .as_object()
            .filter(|m| m.len() <= 32)
            .ok_or_else(|| Invalid::new(&k, "env must be at most 32 variables"))?;
        for (name, v) in m {
            let ok = env_name(name)
                && v.as_str()
                    .is_some_and(|s| s.len() <= 4096 && !s.contains('\0'));
            if !ok {
                return Err(Invalid::new(
                    format!("{k}.{name}"),
                    "a variable is a name [A-Za-z_][A-Za-z0-9_]* and text of at most 4096 bytes",
                ));
            }
        }
    }
    Ok(())
}

fn open(p: &Map<String, Value>, pkey: &str, check: bool) -> R<()> {
    only(p, &["target"], pkey)?;
    let k = format!("{pkey}.target");
    let t = match p.get("target") {
        Some(Value::String(s)) if !s.is_empty() && s.len() <= 2048 && !s.contains('\0') => s,
        _ => return Err(Invalid::new(k, "the target must be 1 to 2048 bytes")),
    };
    if is_url(t) && !absolute(t) {
        return Ok(());
    }
    if !absolute(t) {
        return Err(Invalid::why(
            k,
            "absolute",
            "the target must be an absolute path or a link",
        ));
    }
    if check && !Path::new(t).exists() {
        return Err(Invalid::why(k, "missing", format!("{t} does not exist")));
    }
    Ok(())
}

// ---- pages and buttons ----------------------------------------------------------------------

/// The stored action of button `id`, if any.
fn stored_action<'a>(old: &'a [PageCfg], id: &str) -> Option<&'a Action> {
    old.iter()
        .flat_map(|p| &p.buttons)
        .find(|b| b.id == id)
        .and_then(|b| b.action.as_ref())
}

/// Checks `deck.set`'s `pages` (or an import part's).
pub fn pages(ctx: &Ctx<'_>, v: &Value) -> R<Vec<PageIn>> {
    let list = v
        .as_array()
        .filter(|l| (1..=16).contains(&l.len()))
        .ok_or_else(|| Invalid::new("pages", "pages must be 1 to 16 pages"))?;
    // page ids first (targets and `page` actions name them)
    let ids: Vec<String> = list
        .iter()
        .filter_map(|p| p.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let mut seen_pages = BTreeSet::new();
    let mut seen_buttons = BTreeSet::new();
    let mut out = Vec::new();
    for (i, pv) in list.iter().enumerate() {
        let key = format!("pages[{i}]");
        let m = obj(pv, &key, "a page")?;
        let id = text(m, "id", &format!("{key}.id"))?.unwrap_or("");
        if !valid_id(id) {
            return Err(Invalid::new(
                format!("{key}.id"),
                "a page id is 1 to 32 letters, digits, - or _",
            ));
        }
        if !seen_pages.insert(id.to_owned()) {
            return Err(Invalid::new(format!("{key}.id"), format!("two pages are called {id}")));
        }
        let name = text(m, "name", &format!("{key}.name"))?.unwrap_or("").trim();
        if name.is_empty() || name.len() > 48 || has_control(name) {
            return Err(Invalid::new(
                format!("{key}.name"),
                "a page name is 1 to 48 bytes without control characters",
            ));
        }
        let cols = uint(m, "cols", &format!("{key}.cols"), None)?;
        let rows = uint(m, "rows", &format!("{key}.rows"), None)?;
        for (k, n) in [("cols", cols), ("rows", rows)] {
            if !(1..=6).contains(&n) {
                return Err(Invalid::new(format!("{key}.{k}"), format!("{k} must be 1 to 6")));
            }
        }
        let bkey = format!("{key}.buttons");
        let blist = match m.get("buttons") {
            None | Some(Value::Null) => &Vec::new(),
            Some(Value::Array(a)) if a.len() <= 36 => a,
            Some(_) => return Err(Invalid::new(bkey, "buttons must be at most 36")),
        };
        let page = PageCfg {
            id: id.to_owned(),
            name: name.to_owned(),
            cols: cols as u32,
            rows: rows as u32,
            buttons: vec![],
        };
        let mut buttons: Vec<ButtonIn> = Vec::new();
        for (j, bv) in blist.iter().enumerate() {
            // the id rule comes first (unique across every page)
            if let Some(id) = bv.get("id").and_then(Value::as_str).filter(|id| valid_id(id)) {
                if !seen_buttons.insert(id.to_owned()) {
                    return Err(Invalid::new(
                        format!("{bkey}[{j}].id"),
                        format!("two buttons are called {id}"),
                    ));
                }
            }
            let b = button(ctx, bv, &format!("{bkey}[{j}]"), i, &page, &ids, &buttons)?;
            buttons.push(b);
        }
        buttons.sort_by_key(|b| (b.cfg.y, b.cfg.x));
        out.push(PageIn { page, buttons });
    }
    Ok(out)
}

fn name_of(b: &ButtonCfg) -> String {
    if b.label.is_empty() {
        b.id.clone()
    } else {
        b.label.clone()
    }
}

#[allow(clippy::too_many_arguments)]
fn button(
    ctx: &Ctx<'_>,
    v: &Value,
    key: &str,
    page_index: usize,
    page: &PageCfg,
    page_ids: &[String],
    before: &[ButtonIn],
) -> R<ButtonIn> {
    let m = obj(v, key, "a button")?;
    let k = |s: &str| format!("{key}.{s}");
    let id = text(m, "id", &k("id"))?.unwrap_or("");
    if !valid_id(id) {
        return Err(Invalid::new(k("id"), "a button id is 1 to 32 letters, digits, - or _"));
    }
    let x = uint(m, "x", &k("x"), None)?;
    let y = uint(m, "y", &k("y"), None)?;
    let w = uint(m, "w", &k("w"), Some(1))?;
    let h = uint(m, "h", &k("h"), Some(1))?;
    for (n, val) in [("w", w), ("h", h)] {
        if !(1..=6).contains(&val) {
            return Err(Invalid::new(k(n), format!("{n} must be 1 to 6")));
        }
    }
    let (cols, rows) = (u64::from(page.cols), u64::from(page.rows));
    if x >= cols {
        return Err(Invalid::new(k("x"), "the button is outside the grid"));
    }
    if x + w > cols {
        return Err(Invalid::new(k("w"), "the button does not fit the grid"));
    }
    if y >= rows {
        return Err(Invalid::new(k("y"), "the button is outside the grid"));
    }
    if y + h > rows {
        return Err(Invalid::new(k("h"), "the button does not fit the grid"));
    }
    let label = text(m, "label", &k("label"))?.unwrap_or("");
    let mut cfg = ButtonCfg {
        id: id.to_owned(),
        x: x as u32,
        y: y as u32,
        w: w as u32,
        h: h as u32,
        label: label.to_owned(),
        hue: 0,
        bg: None,
        fg: None,
        kind: String::new(),
        target: None,
        action: None,
        icon_src: None,
        icon_fill: false,
        icon: None,
        imported: false,
        state: None,
    };
    let covers = |b: &ButtonCfg, cx: u32, cy: u32| {
        (b.x..b.x + b.w).contains(&cx) && (b.y..b.y + b.h).contains(&cy)
    };
    let overlaps = |a: &ButtonCfg, b: &ButtonCfg| {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    };
    if let Some(o) = before.iter().find(|o| overlaps(&cfg, &o.cfg)) {
        return Err(Invalid::why(
            k("x"),
            "overlap",
            format!("{} overlaps {}", name_of(&cfg), name_of(&o.cfg)),
        ));
    }
    if page_index > 0 && covers(&cfg, 0, 0) {
        return Err(Invalid::why(
            k("x"),
            "back",
            "the first cell of this page is the Back tile",
        ));
    }
    if label.len() > 48 || has_control(label) {
        return Err(Invalid::new(
            k("label"),
            "a label is at most 48 bytes without control characters",
        ));
    }
    let icon_src = text(m, "icon_src", &k("icon_src"))?;
    if label.is_empty() && icon_src.is_none() {
        return Err(Invalid::why(k("label"), "empty", "a button needs a label or an icon"));
    }
    let hue = uint(m, "hue", &k("hue"), Some(0))?;
    if hue > 8 {
        return Err(Invalid::new(k("hue"), "hue must be 0-8"));
    }
    cfg.hue = hue as u32;
    for (n, slot) in [("bg", &mut cfg.bg), ("fg", &mut cfg.fg)] {
        match m.get(n) {
            None | Some(Value::Null) => {}
            Some(c) => match c.as_u64().filter(|c| *c <= 0xFF_FFFF) {
                Some(c) => *slot = Some(c as u32),
                None => {
                    return Err(Invalid::new(
                        k(n),
                        format!("{n} must be a colour 0xRRGGBB or null"),
                    ))
                }
            },
        }
    }
    let kind = text(m, "kind", &k("kind"))?.unwrap_or("");
    if !matches!(kind, "push" | "toggle" | "folder") {
        return Err(Invalid::new(k("kind"), "kind must be push, toggle or folder"));
    }
    cfg.kind = kind.to_owned();
    let target = text(m, "target", &k("target"))?;
    if kind == "folder" {
        match target {
            Some(t) if page_ids.iter().skip(1).any(|p| p == t) => {
                cfg.target = Some(t.to_owned());
            }
            _ => {
                return Err(Invalid::new(
                    k("target"),
                    "a folder opens a page of this configuration other than the first",
                ))
            }
        }
    } else if target.is_some() {
        return Err(Invalid::new(k("target"), "only a folder has a target"));
    }
    match m.get("action") {
        None | Some(Value::Null) => {}
        Some(_) if kind == "folder" => {
            return Err(Invalid::why(k("action"), "folder", "a folder has no action"));
        }
        Some(a) => {
            let check = match ctx.mode {
                Mode::Set => stored_action(ctx.old, id).is_none_or(|old| {
                    serde_json::to_value(old).ok().as_ref() != Some(a)
                }),
                Mode::Import | Mode::Stored => false,
            };
            cfg.action = Some(action(ctx, a, &k("action"), page_ids, check)?);
        }
    }
    let mut image = None;
    let mut is_image = false;
    if let Some(src) = icon_src {
        let ik = k("icon_src");
        if let Some(lib) = src.strip_prefix("lib:") {
            if ctx.library.get(lib).is_none() {
                return Err(Invalid::why(ik, "unknown_icon", format!("no icon {lib:?}")));
            }
        } else if let Some(hex) = src.strip_prefix("img:") {
            is_image = true;
            let held = codec::is_sha_hex(hex) && (ctx.mode == Mode::Stored || (ctx.has_image)(hex));
            if !held {
                return Err(Invalid::why(ik, "missing", "this image is not held"));
            }
        } else if ctx.mode == Mode::Set {
            is_image = true;
            let img = import_path(ctx.renderer, src).map_err(|(r, msg)| Invalid::why(ik, r, msg))?;
            cfg.icon_src = Some(format!("img:{}", img.sha));
            image = Some(img);
        } else {
            return Err(Invalid::why(ik, "absolute", "an icon is lib:<id> or img:<sha256>"));
        }
        if cfg.icon_src.is_none() {
            cfg.icon_src = Some(src.to_owned());
        }
    }
    match m.get("icon_fill") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => {}
        Some(Value::Bool(true)) if is_image => cfg.icon_fill = true,
        Some(Value::Bool(true)) => {
            return Err(Invalid::why(
                k("icon_fill"),
                "image_only",
                "only an image can fill the tile",
            ))
        }
        Some(_) => return Err(Invalid::new(k("icon_fill"), "icon_fill must be true or false")),
    }
    let confirm = matches!(m.get("imported"), Some(Value::Bool(false)));
    Ok(ButtonIn {
        cfg,
        confirm,
        image,
    })
}

/// An image given by path: absolute, a readable file of at most 20 MiB, decodable; normalised to a
/// longer side of at most 448 px and kept as PNG.
pub fn import_path(r: &dyn Renderer, src: &str) -> Result<NewImage, (&'static str, String)> {
    if !absolute(src) {
        return Err(("absolute", "an image path must be absolute".into()));
    }
    let bytes = read_image_file(src)?;
    let img = r
        .decode(&bytes)
        .map_err(|e| ("not_image", format!("{src}: {e}")))?;
    let png = r.png(&r.fit(&img, IMAGE_LONGEST));
    if png.is_empty() {
        return Err(("not_image", format!("{src}: images cannot be stored yet")));
    }
    Ok(NewImage {
        sha: codec::hex(&codec::sha256(&png)),
        png,
    })
}

/// Reads an image file given by path (`unreadable` when it cannot be read or is over 20 MiB).
pub fn read_image_file(src: &str) -> Result<Vec<u8>, (&'static str, String)> {
    let p = Path::new(src);
    let meta = std::fs::metadata(p).map_err(|e| ("unreadable", format!("{src}: {e}")))?;
    if !meta.is_file() {
        return Err(("unreadable", format!("{src} is not a file")));
    }
    if meta.len() > IMAGE_MAX_BYTES {
        return Err(("unreadable", format!("{src} is larger than 20 MiB")));
    }
    std::fs::read(p).map_err(|e| ("unreadable", format!("{src}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::deck::render::FakeRenderer;

    fn lib() -> Library {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/deck/fixtures/library_test.json");
        Library::parse(&std::fs::read(p).unwrap()).unwrap()
    }

    fn check(v: Value) -> R<Vec<PageIn>> {
        let lib = lib();
        let actions = DeckActions::new();
        let r = FakeRenderer::new();
        let ctx = Ctx {
            mode: Mode::Set,
            old: &[],
            library: &lib,
            actions: &actions,
            has_image: &|_| false,
            renderer: &r,
        };
        pages(&ctx, &v)
    }

    fn one(b: Value) -> R<Vec<PageIn>> {
        check(json!([{"id": "main", "name": "Main", "cols": 4, "rows": 4, "buttons": [b]}]))
    }

    fn err_key(r: R<Vec<PageIn>>) -> (String, Option<&'static str>) {
        let e = r.unwrap_err();
        (e.key, e.reason)
    }

    #[test]
    fn defaults_fill_the_optional_members() {
        let p = one(json!({"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"})).unwrap();
        let b = &p[0].buttons[0].cfg;
        assert_eq!((b.w, b.h, b.hue, b.bg, b.fg), (1, 1, 0, None, None));
        assert_eq!((b.target.clone(), b.action.clone(), b.icon_fill), (None, None, false));
    }

    #[test]
    fn one_test_per_row_of_the_table() {
        let b = |extra: Value| {
            let mut v = json!({"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"});
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            v
        };
        let k = |s: &str| format!("pages[0].buttons[0].{s}");
        assert_eq!(err_key(check(json!([]))).0, "pages");
        assert_eq!(err_key(check(json!(vec![json!({}); 17]))).0, "pages");
        let page = |id: &str| json!({"id": id, "name": "P", "cols": 2, "rows": 2, "buttons": []});
        assert_eq!(err_key(check(json!([page("a b")]))).0, "pages[0].id");
        assert_eq!(err_key(check(json!([page("a"), page("a")]))).0, "pages[1].id");
        let mut p = page("a");
        p["name"] = json!("   ");
        assert_eq!(err_key(check(json!([p]))).0, "pages[0].name");
        let mut p = page("a");
        p["cols"] = json!(7);
        assert_eq!(err_key(check(json!([p]))).0, "pages[0].cols");
        let mut p = page("a");
        p["buttons"] = json!(vec![json!({}); 37]);
        assert_eq!(err_key(check(json!([p]))).0, "pages[0].buttons");
        assert_eq!(err_key(one(b(json!({"id": "é"})))).0, k("id"));
        assert_eq!(err_key(one(b(json!({"w": 7})))).0, k("w"));
        assert_eq!(err_key(one(b(json!({"x": 4})))).0, k("x"));
        assert_eq!(err_key(one(b(json!({"x": 3, "w": 2})))).0, k("w"));
        assert_eq!(err_key(one(b(json!({"y": 4})))).0, k("y"));
        assert_eq!(err_key(one(b(json!({"y": 2, "h": 3})))).0, k("h"));
        assert_eq!(err_key(one(b(json!({"label": "x".repeat(49)})))).0, k("label"));
        assert_eq!(err_key(one(b(json!({"label": "a\nb"})))).0, k("label"));
        assert_eq!(
            err_key(one(b(json!({"label": ""})))),
            (k("label"), Some("empty"))
        );
        assert_eq!(err_key(one(b(json!({"hue": 9})))).0, k("hue"));
        assert_eq!(err_key(one(b(json!({"bg": 16_777_216})))).0, k("bg"));
        assert_eq!(err_key(one(b(json!({"fg": "red"})))).0, k("fg"));
        assert_eq!(err_key(one(b(json!({"kind": "knob"})))).0, k("kind"));
        assert_eq!(err_key(one(b(json!({"target": "main"})))).0, k("target"));
        assert_eq!(err_key(one(b(json!({"kind": "folder", "target": "main"})))).0, k("target"));
        assert_eq!(
            err_key(one(b(json!({"icon_src": "lib:lucide/nope"})))),
            (k("icon_src"), Some("unknown_icon"))
        );
        assert_eq!(
            err_key(one(b(json!({"icon_src": format!("img:{}", "a".repeat(64))})))),
            (k("icon_src"), Some("missing"))
        );
        assert_eq!(
            err_key(one(b(json!({"icon_src": "relative.png"})))),
            (k("icon_src"), Some("absolute"))
        );
        assert_eq!(
            err_key(one(b(json!({"icon_src": "/nonexistent/m80/x.png"})))),
            (k("icon_src"), Some("unreadable"))
        );
        let d = tempfile::tempdir().unwrap();
        let txt = d.path().join("x.txt");
        std::fs::write(&txt, b"plain text").unwrap();
        assert_eq!(
            err_key(one(b(json!({"icon_src": txt.to_str().unwrap()})))),
            (k("icon_src"), Some("not_image"))
        );
        assert_eq!(
            err_key(one(b(json!({"icon_src": "lib:lucide/play", "icon_fill": true})))),
            (k("icon_fill"), Some("image_only"))
        );
        // two pages: a folder on the first opens the second; the second's (0, 0) is the Back tile
        let two = |b2: Value| {
            check(json!([
                {"id": "main", "name": "Main", "cols": 2, "rows": 2, "buttons": [
                    {"id": "f", "x": 0, "y": 0, "kind": "folder", "label": "F", "target": "sub"}]},
                {"id": "sub", "name": "Sub", "cols": 2, "rows": 2, "buttons": [b2]}
            ]))
        };
        assert!(two(json!({"id": "b", "x": 1, "y": 0, "kind": "push", "label": "B"})).is_ok());
        assert_eq!(
            err_key(two(json!({"id": "b", "x": 0, "y": 0, "kind": "push", "label": "B"}))),
            ("pages[1].buttons[0].x".into(), Some("back"))
        );
        assert_eq!(
            err_key(two(json!({"id": "f", "x": 1, "y": 0, "kind": "push", "label": "B"}))).0,
            "pages[1].buttons[0].id",
            "button ids are unique across every page"
        );
        assert_eq!(
            err_key(check(json!([{"id": "main", "name": "M", "cols": 2, "rows": 2, "buttons": [
                {"id": "f", "x": 0, "y": 0, "kind": "folder", "label": "F", "target": "main",
                 "action": null}]}]))).0,
            k("target"),
            "a folder cannot open the first page"
        );
        let folder_action = check(json!([
            {"id": "main", "name": "Main", "cols": 2, "rows": 2, "buttons": [
                {"id": "f", "x": 0, "y": 0, "kind": "folder", "label": "F", "target": "sub",
                 "action": {"type": "text", "params": {"text": "x"}}}]},
            {"id": "sub", "name": "Sub", "cols": 2, "rows": 2}
        ]));
        assert_eq!(err_key(folder_action), (k("action"), Some("folder")));
        let overlap = check(json!([{"id": "main", "name": "M", "cols": 4, "rows": 4, "buttons": [
            {"id": "a", "x": 0, "y": 0, "w": 2, "kind": "push", "label": "Wide"},
            {"id": "b", "x": 1, "y": 0, "kind": "push", "label": "B"}]}]));
        let e = overlap.unwrap_err();
        assert_eq!((e.key.as_str(), e.reason), ("pages[0].buttons[1].x", Some("overlap")));
        assert_eq!(e.message, "B overlaps Wide");
    }

    #[test]
    fn one_test_per_built_in_type_rule() {
        let a = |t: &str, p: Value| {
            one(json!({"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A",
                        "action": {"type": t, "params": p}}))
        };
        let k = |s: &str| format!("pages[0].buttons[0].action.{s}");
        // command
        assert!(a("command", json!({"program": "/usr/bin/true"})).is_ok());
        assert_eq!(
            err_key(a("command", json!({"program": "true"}))),
            (k("params.program"), Some("absolute"))
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/nonexistent/m80/prog"}))),
            (k("params.program"), Some("missing"))
        );
        assert_eq!(err_key(a("command", json!({}))).0, k("params.program"));
        assert_eq!(
            err_key(a("command", json!({"program": format!("/{}", "x".repeat(1024))}))).0,
            k("params.program")
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "args": vec!["x"; 65]}))).0,
            k("params.args")
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "args": ["a\u{0}b"]}))).0,
            k("params.args[0]")
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "cwd": "rel"}))),
            (k("params.cwd"), Some("absolute"))
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "cwd": "/nonexistent/m80"}))),
            (k("params.cwd"), Some("missing"))
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "env": {"1X": "v"}}))).0,
            k("params.env.1X")
        );
        let many: Map<String, Value> = (0..33).map(|i| (format!("V{i}"), json!("x"))).collect();
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "env": many}))).0,
            k("params.env")
        );
        assert_eq!(
            err_key(a("command", json!({"program": "/usr/bin/true", "shell": true}))).0,
            k("params.shell"),
            "no member beyond the schema's"
        );
        // open
        assert!(a("open", json!({"target": "https://studio.example"})).is_ok());
        assert!(a("open", json!({"target": "/"})).is_ok());
        assert_eq!(
            err_key(a("open", json!({"target": "x:y"}))),
            (k("params.target"), Some("absolute")),
            "a scheme needs two characters"
        );
        assert_eq!(
            err_key(a("open", json!({"target": "/nonexistent/m80/doc.txt"}))),
            (k("params.target"), Some("missing"))
        );
        assert_eq!(err_key(a("open", json!({"target": ""}))).0, k("params.target"));
        // hotkey
        assert!(a("hotkey", json!({"keys": ["shift", "meta", "m"]})).is_ok());
        assert_eq!(
            err_key(a("hotkey", json!({"keys": ["meta", "meta", "m"]}))),
            (k("params.keys"), Some("keys"))
        );
        assert_eq!(err_key(a("hotkey", json!({"keys": []}))).1, Some("keys"));
        // media
        assert!(a("media", json!({"key": "play_pause"})).is_ok());
        assert_eq!(err_key(a("media", json!({"key": "louder"}))).0, k("params.key"));
        // text
        assert!(a("text", json!({"text": "Best,\nSam"})).is_ok());
        assert_eq!(err_key(a("text", json!({"text": ""}))).0, k("params.text"));
        assert_eq!(err_key(a("text", json!({"text": "x".repeat(4097)}))).0, k("params.text"));
        // page
        assert!(a("page", json!({"page": "main"})).is_ok());
        assert_eq!(err_key(a("page", json!({"page": "nope"}))).0, k("params.page"));
        // multi
        let steps = json!({"steps": [{"type": "open", "params": {"target": "https://x.example"}},
                                     {"type": "hotkey", "params": {"keys": ["meta", "a"]}}],
                           "delay_ms": 500});
        assert!(a("multi", steps).is_ok());
        assert_eq!(err_key(a("multi", json!({"steps": []}))).0, k("params.steps"));
        assert_eq!(
            err_key(a("multi", json!({"steps": [{"type": "multi", "params": {"steps": []}}]}))).0,
            k("params.steps[0].type")
        );
        assert_eq!(
            err_key(a("multi", json!({"steps": [{"type": "open", "params": {"target": "rel"}}]}))),
            (k("params.steps[0].params.target"), Some("absolute"))
        );
        assert_eq!(
            err_key(a("multi", json!({"steps": [{"type": "text", "params": {"text": "x"}}],
                                       "delay_ms": 10_001}))).0,
            k("params.delay_ms")
        );
        // types
        assert_eq!(err_key(a("shell", json!({}))).0, k("type"));
        assert!(a("weather.refresh", json!({"city": "Oslo"})).is_ok(), "a plugin type not loaded");
        let big = json!({"blob": "x".repeat(17 * 1024)});
        assert_eq!(err_key(a("weather.refresh", big)).0, k("params"));
    }

    #[test]
    fn an_unchanged_action_is_not_checked_for_existence_again() {
        let lib = lib();
        let actions = DeckActions::new();
        let r = FakeRenderer::new();
        let missing = json!({"type": "command", "params": {"program": "/nonexistent/m80/deploy.sh"}});
        let old = vec![PageCfg {
            id: "main".into(),
            name: "Main".into(),
            cols: 4,
            rows: 4,
            buttons: vec![ButtonCfg {
                id: "deploy".into(),
                x: 0,
                y: 0,
                w: 1,
                h: 1,
                label: "Deploy".into(),
                hue: 0,
                bg: None,
                fg: None,
                kind: "push".into(),
                target: None,
                action: serde_json::from_value(missing.clone()).unwrap(),
                icon_src: None,
                icon_fill: false,
                icon: None,
                imported: true,
                state: None,
            }],
        }];
        let ctx = Ctx {
            mode: Mode::Set,
            old: &old,
            library: &lib,
            actions: &actions,
            has_image: &|_| false,
            renderer: &r,
        };
        let page = |id: &str, action: Value| {
            json!([{"id": "main", "name": "Main", "cols": 4, "rows": 4, "buttons": [
                {"id": id, "x": 0, "y": 0, "kind": "push", "label": "Deploy", "action": action}]}])
        };
        assert!(pages(&ctx, &page("deploy", missing.clone())).is_ok());
        let e = pages(&ctx, &page("other", missing.clone())).unwrap_err();
        assert_eq!(e.reason, Some("missing"), "a new button's action is checked");
        let changed = json!({"type": "command", "params": {"program": "/nonexistent/m80/deploy.sh", "args": ["x"]}});
        assert_eq!(pages(&ctx, &page("deploy", changed)).unwrap_err().reason, Some("missing"));
        let import = Ctx {
            mode: Mode::Import,
            ..ctx
        };
        assert!(pages(&import, &page("other", missing)).is_ok(), "imports check no path");
    }

    #[test]
    fn a_path_image_is_imported_and_named_by_its_png() {
        let d = tempfile::tempdir().unwrap();
        let png = d.path().join("cover.png");
        std::fs::write(&png, codec::png_rgba(600, 300, &vec![[9, 9, 9, 255]; 600 * 300])).unwrap();
        let p = one(json!({"id": "c", "x": 0, "y": 0, "kind": "push",
                           "icon_src": png.to_str().unwrap(), "icon_fill": true}))
        .unwrap();
        let b = &p[0].buttons[0];
        let img = b.image.as_ref().unwrap();
        assert_eq!(b.cfg.icon_src.as_deref(), Some(format!("img:{}", img.sha).as_str()));
        assert_eq!(codec::png_header(&img.png).map(|h| (h.0, h.1)), Some((448, 224)));
        assert!(b.cfg.icon_fill);
    }

    #[test]
    fn a_duplicate_id_is_reported_on_the_id_first() {
        let e = check(json!([{"id": "main", "name": "M", "cols": 4, "rows": 4, "buttons": [
            {"id": "a", "x": 0, "y": 0, "kind": "push", "label": "A"},
            {"id": "a", "x": 0, "y": 0, "kind": "push", "label": "B", "hue": 12}]}]))
        .unwrap_err();
        assert_eq!(e.key, "pages[0].buttons[1].id");
    }

    #[test]
    fn multi_steps_are_stored_with_their_params() {
        let p = one(json!({"id": "m", "x": 0, "y": 0, "kind": "push", "label": "M",
            "action": {"type": "multi", "params": {"steps": [
                {"type": "weather.refresh"},
                {"type": "text", "params": {"text": "x"}, "extra": 1}]}}}))
        .unwrap();
        let a = p[0].buttons[0].cfg.action.clone().unwrap();
        assert_eq!(
            a.params["steps"],
            json!([{"type": "weather.refresh", "params": {}},
                   {"type": "text", "params": {"text": "x"}}])
        );
    }

    #[test]
    fn helpers() {
        assert!(plugin_type_form("weather.refresh") && plugin_type_form("a-b.c.d_e"));
        for bad in ["weather", ".x", "x.", "Weather.x", "w.x!"] {
            assert!(!plugin_type_form(bad), "{bad}");
        }
        assert!(is_url("https://x") && is_url("mailto:a@b") && !is_url("c:\\x") && !is_url("/x"));
        assert!(env_name("_A1") && !env_name("") && !env_name("A-B"));
    }
}
