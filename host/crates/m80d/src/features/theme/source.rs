//! Theme sources (`docs/contracts/theme/README.md` "Theme source"): the token tables, the
//! structural check, JSON parsing that refuses duplicated members, and the canonical file text.
//!
//! [`check`] is the reference's `check_source` (`design/tools/m80design/resolve.py`) rule for rule
//! and in the same order, with the same keys and messages (Python `%r` included, [`py_repr`]), so
//! `fixtures/invalid_<case>.json` `error`s are reproduced exactly. JSON objects are maps sorted by
//! key here (serde_json without `preserve_order`), so where a source has several unknown members
//! the one reported may differ from the reference's; the contract leaves that open.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use super::color::{self, Rgb};

/// The source `format` this service reads.
pub const FORMAT: u64 = 1;
/// Longest `name`, in bytes of UTF-8.
pub const NAME_MAX_BYTES: usize = 48;
/// Longest `id`, in characters (ASCII).
pub const ID_MAX: usize = 32;

/// The eight hues, in hue-index order (index 1..=8).
pub const HUES: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];
/// `neutrals` members, in `COLOR_KEYS` order (token ids 0..=11).
pub const NEUTRAL_KEYS: [&str; 12] = [
    "bg", "bg-app", "bg-side", "surface", "surface-2", "raise", "line", "track", "text", "text-2",
    "muted", "off",
];
/// `status` members (token ids 14..=16).
pub const STATUS_KEYS: [&str; 3] = ["ok", "warn", "error"];
/// `scheme` values; the position is the wire index.
pub const SCHEMES: [&str; 2] = ["dark", "light"];
/// The switches and their values; a value's position is its wire index (`sw`).
pub const SWITCHES: [(&str, &[&str]); 4] = [
    ("tile-style", &["glyph", "tinted"]),
    ("radius", &["sharp", "soft", "round"]),
    ("bar-style", &["segmented", "solid"]),
    ("typeface", &["geist", "alexandria"]),
];
/// The colour tokens; a key's position is its token id (append-only, at most 64).
pub const COLOR_KEYS: [&str; 49] = [
    "bg", "bg-app", "bg-side", "surface", "surface-2", "raise", "line", "track", "text", "text-2",
    "muted", "off", "accent", "on-accent", "ok", "warn", "error",
    "hue-red", "hue-red-fill", "hue-red-edge", "hue-red-on",
    "hue-orange", "hue-orange-fill", "hue-orange-edge", "hue-orange-on",
    "hue-yellow", "hue-yellow-fill", "hue-yellow-edge", "hue-yellow-on",
    "hue-green", "hue-green-fill", "hue-green-edge", "hue-green-on",
    "hue-teal", "hue-teal-fill", "hue-teal-edge", "hue-teal-on",
    "hue-blue", "hue-blue-fill", "hue-blue-edge", "hue-blue-on",
    "hue-purple", "hue-purple-fill", "hue-purple-edge", "hue-purple-on",
    "hue-pink", "hue-pink-fill", "hue-pink-edge", "hue-pink-on",
];
/// Number of colour tokens.
pub const TOKEN_COUNT: usize = COLOR_KEYS.len();

const REQUIRED: [&str; 10] = [
    "format", "id", "name", "scheme", "switches", "neutrals", "accent", "on-accent", "status", "hues",
];
const OPTIONAL: [&str; 2] = ["overrides", "default-wallpaper"];

/// The token id of a colour key.
pub fn token(key: &str) -> Option<usize> {
    COLOR_KEYS.iter().position(|k| *k == key)
}

/// `[a-z][a-z0-9-]{0,31}`: 1–32 characters, starting with a letter.
pub fn valid_id(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= ID_MAX
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A structural problem: the offending member as a dotted path (`None`: the whole document) and
/// the reference's message for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError {
    /// Dotted member path, e.g. `neutrals.bg`.
    pub key: Option<String>,
    /// What is wrong, e.g. `missing`.
    pub message: String,
}

impl SourceError {
    fn at(key: impl Into<String>, message: impl Into<String>) -> SourceError {
        SourceError {
            key: Some(key.into()),
            message: message.into(),
        }
    }

    fn whole(message: impl Into<String>) -> SourceError {
        SourceError {
            key: None,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.key {
            Some(k) => write!(f, "{k}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// A source that passed every structural rule, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// `id`.
    pub id: String,
    /// `name`.
    pub name: String,
    /// `scheme` wire index.
    pub scheme: u8,
    /// Switch wire indexes, in [`SWITCHES`] order.
    pub switches: [u8; 4],
    /// `neutrals`, in [`NEUTRAL_KEYS`] order.
    pub neutrals: [Rgb; 12],
    /// `accent`.
    pub accent: Rgb,
    /// `on-accent`.
    pub on_accent: Rgb,
    /// `status`, in [`STATUS_KEYS`] order.
    pub status: [Rgb; 3],
    /// `hues`, in [`HUES`] order.
    pub hues: [Rgb; 8],
    /// `overrides` as (token id, colour), in [`COLOR_KEYS`] order.
    pub overrides: Vec<(usize, Rgb)>,
    /// `default-wallpaper`.
    pub default_wallpaper: Option<String>,
}

/// Python's `str.isspace` (`str.strip` removes these): Unicode white space plus U+001C..U+001F.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn colour(key: &str, v: &Value) -> Result<Rgb, SourceError> {
    v.as_str().and_then(color::parse).ok_or_else(|| {
        SourceError::at(key, format!("not a lowercase #rrggbb colour: {}", py_repr(v)))
    })
}

/// `source[key]`: an object with exactly `names`, each a colour (parsed, in `names` order).
fn section<const N: usize>(src: &Map<String, Value>, key: &str, names: &[&str; N]) -> Result<[Rgb; N], SourceError> {
    let Some(sec) = src[key].as_object() else {
        return Err(SourceError::at(key, "must be an object"));
    };
    if let Some(unknown) = sec.keys().find(|k| !names.contains(&k.as_str())) {
        return Err(SourceError::at(format!("{key}.{unknown}"), "unknown key"));
    }
    if let Some(missing) = names.iter().find(|n| !sec.contains_key(**n)) {
        return Err(SourceError::at(format!("{key}.{missing}"), "missing"));
    }
    let mut out = [[0u8; 3]; N];
    for (slot, name) in out.iter_mut().zip(names) {
        *slot = colour(&format!("{key}.{name}"), &sec[*name])?;
    }
    Ok(out)
}

/// The structural check (the reference's `check_source`): the first problem found, or the parsed
/// source. Nothing partial is ever returned.
pub fn check(v: &Value) -> Result<Parsed, SourceError> {
    let Some(src) = v.as_object() else {
        return Err(SourceError::whole("a theme source is a JSON object"));
    };
    if let Some(k) = src
        .keys()
        .find(|k| !REQUIRED.contains(&k.as_str()) && !OPTIONAL.contains(&k.as_str()))
    {
        return Err(SourceError::at(k.as_str(), "unknown key"));
    }
    if let Some(k) = REQUIRED.iter().find(|k| !src.contains_key(**k)) {
        return Err(SourceError::at(*k, "missing"));
    }
    if src["format"].as_u64() != Some(FORMAT) || src["format"].is_f64() {
        return Err(SourceError::at(
            "format",
            format!("must be {FORMAT}: {}", py_repr(&src["format"])),
        ));
    }
    let id = match src["id"].as_str() {
        Some(id) if valid_id(id) => id.to_owned(),
        _ => {
            return Err(SourceError::at(
                "id",
                format!(
                    "must be 1-32 characters of a-z, 0-9 and -, starting with a letter: {}",
                    py_repr(&src["id"])
                ),
            ))
        }
    };
    let name = match src["name"].as_str() {
        Some(n) if n.chars().any(|c| !py_space(c)) => n.to_owned(),
        _ => return Err(SourceError::at("name", "must be a non-empty string")),
    };
    if name.len() > NAME_MAX_BYTES {
        return Err(SourceError::at(
            "name",
            format!("is {} bytes of UTF-8; at most {NAME_MAX_BYTES}", name.len()),
        ));
    }
    let scheme = match src["scheme"].as_str().and_then(|s| SCHEMES.iter().position(|x| *x == s)) {
        Some(i) => i as u8,
        None => {
            return Err(SourceError::at(
                "scheme",
                format!("must be one of {}: {}", SCHEMES.join(", "), py_repr(&src["scheme"])),
            ))
        }
    };
    let Some(sw) = src["switches"].as_object() else {
        return Err(SourceError::at("switches", "must be an object"));
    };
    if let Some(k) = sw.keys().find(|k| !SWITCHES.iter().any(|(n, _)| n == k)) {
        return Err(SourceError::at(format!("switches.{k}"), "unknown key"));
    }
    let mut switches = [0u8; 4];
    for (slot, (name, values)) in switches.iter_mut().zip(SWITCHES) {
        let Some(v) = sw.get(name) else {
            return Err(SourceError::at(format!("switches.{name}"), "missing"));
        };
        match v.as_str().and_then(|s| values.iter().position(|x| *x == s)) {
            Some(i) => *slot = i as u8,
            None => {
                return Err(SourceError::at(
                    format!("switches.{name}"),
                    format!("must be one of {}: {}", values.join(", "), py_repr(v)),
                ))
            }
        }
    }
    let default_wallpaper = match src.get("default-wallpaper") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(_) => {
            return Err(SourceError::at(
                "default-wallpaper",
                "must be a non-empty string or null",
            ))
        }
    };
    let neutrals = section(src, "neutrals", &NEUTRAL_KEYS)?;
    let accent = colour("accent", &src["accent"])?;
    let on_accent = colour("on-accent", &src["on-accent"])?;
    let status = section(src, "status", &STATUS_KEYS)?;
    let hues = section(src, "hues", &HUES)?;
    let mut overrides = Vec::new();
    match src.get("overrides") {
        None => {}
        Some(Value::Object(ov)) => {
            for (k, v) in ov {
                let Some(t) = token(k) else {
                    return Err(SourceError::at(
                        format!("overrides.{k}"),
                        "unknown key (overrides take colour token names)",
                    ));
                };
                overrides.push((t, colour(&format!("overrides.{k}"), v)?));
            }
        }
        Some(_) => return Err(SourceError::at("overrides", "must be an object")),
    }
    overrides.sort_by_key(|(t, _)| *t);
    Ok(Parsed {
        id,
        name,
        scheme,
        switches,
        neutrals,
        accent,
        on_accent,
        status,
        hues,
        overrides,
        default_wallpaper,
    })
}

// ---- JSON text with duplicate detection ----------------------------------------------------

/// Parses a theme file's text. Invalid JSON is a whole-document problem; a member name that
/// occurs twice in one object is a problem naming that member (dotted path).
pub fn parse_text(text: &str) -> Result<Value, SourceError> {
    let dup = Rc::new(RefCell::new(None));
    let seed = NoDup {
        path: String::new(),
        dup: dup.clone(),
    };
    let mut de = serde_json::Deserializer::from_str(text);
    let res = seed.deserialize(&mut de).and_then(|v| de.end().map(|()| v));
    match res {
        Ok(v) => Ok(v),
        Err(e) => match dup.borrow_mut().take() {
            Some(path) => Err(SourceError::at(path, "duplicate key")),
            None => Err(SourceError::whole(format!("not valid JSON: {e}"))),
        },
    }
}

/// Parses bytes read from a file (UTF-8 required).
pub fn parse_bytes(bytes: &[u8]) -> Result<Value, SourceError> {
    match std::str::from_utf8(bytes) {
        Ok(t) => parse_text(t),
        Err(e) => Err(SourceError::whole(format!("not valid JSON: not UTF-8 ({e})"))),
    }
}

struct NoDup {
    path: String,
    dup: Rc<RefCell<Option<String>>>,
}

impl NoDup {
    fn child(&self, key: &str) -> NoDup {
        NoDup {
            path: if self.path.is_empty() {
                key.to_owned()
            } else {
                format!("{}.{key}", self.path)
            },
            dup: self.dup.clone(),
        }
    }
}

impl<'de> DeserializeSeed<'de> for NoDup {
    type Value = Value;
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for NoDup {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(Number::from_f64(v).map_or(Value::Null, Value::Number))
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }
    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut out = Vec::new();
        while let Some(v) = seq.next_element_seed(NoDup {
            path: self.path.clone(),
            dup: self.dup.clone(),
        })? {
            out.push(v);
        }
        Ok(Value::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut out = Map::new();
        while let Some(k) = map.next_key::<String>()? {
            if out.contains_key(&k) {
                *self.dup.borrow_mut() = Some(self.child(&k).path);
                return Err(de::Error::custom("duplicate key"));
            }
            let v = map.next_value_seed(self.child(&k))?;
            out.insert(k, v);
        }
        Ok(Value::Object(out))
    }
}

// ---- canonical text ------------------------------------------------------------------------

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// The file text of a structurally valid source: its members in the contract's order (nested
/// members in table order, `overrides` in `COLOR_KEYS` order), two-space indentation and a final
/// newline, the layout of `design/tokens/themes/<id>.json` (`json.dumps(indent=2,
/// ensure_ascii=False)`). The value is unchanged, so importing the text gives the same theme.
pub fn canonical_text(v: &Value, p: &Parsed) -> String {
    let src = v.as_object();
    let mut out = String::from("{\n");
    let mut first = true;
    let mut member = |out: &mut String, key: &str, body: String| {
        if !first {
            out.push_str(",\n");
        }
        first = false;
        let _ = write!(out, "  {}: {body}", json_str(key));
    };
    let object = |entries: Vec<(&str, String)>| -> String {
        if entries.is_empty() {
            return "{}".into();
        }
        let inner: Vec<String> = entries
            .iter()
            .map(|(k, v)| format!("    {}: {v}", json_str(k)))
            .collect();
        format!("{{\n{}\n  }}", inner.join(",\n"))
    };
    let hex = |c: Rgb| json_str(&color::fmt(c));
    member(&mut out, "format", FORMAT.to_string());
    member(&mut out, "id", json_str(&p.id));
    member(&mut out, "name", json_str(&p.name));
    member(&mut out, "scheme", json_str(SCHEMES[usize::from(p.scheme)]));
    let sw = SWITCHES
        .iter()
        .zip(p.switches)
        .map(|((n, values), i)| (*n, json_str(values[usize::from(i)])))
        .collect();
    member(&mut out, "switches", object(sw));
    let neutrals = NEUTRAL_KEYS.iter().zip(p.neutrals).map(|(k, c)| (*k, hex(c))).collect();
    member(&mut out, "neutrals", object(neutrals));
    member(&mut out, "accent", hex(p.accent));
    member(&mut out, "on-accent", hex(p.on_accent));
    let status = STATUS_KEYS.iter().zip(p.status).map(|(k, c)| (*k, hex(c))).collect();
    member(&mut out, "status", object(status));
    let hues = HUES.iter().zip(p.hues).map(|(k, c)| (*k, hex(c))).collect();
    member(&mut out, "hues", object(hues));
    if src.is_some_and(|s| s.contains_key("overrides")) {
        let ov = p.overrides.iter().map(|(t, c)| (COLOR_KEYS[*t], hex(*c))).collect();
        member(&mut out, "overrides", object(ov));
    }
    if src.is_some_and(|s| s.contains_key("default-wallpaper")) {
        let wp = p.default_wallpaper.as_deref().map_or("null".into(), json_str);
        member(&mut out, "default-wallpaper", wp);
    }
    out.push_str("\n}\n");
    out
}

// ---- Python repr (messages) ----------------------------------------------------------------

/// Python's `repr()` of a JSON value as `json.load` would give it (`None`, `True`, `'text'`,
/// `[1, 2]`, `{'k': 1}`), for messages identical to the reference's `%r`.
pub fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (None, Some(u), _) => u.to_string(),
            (_, _, Some(f)) => py_float(f),
            _ => n.to_string(),
        },
        Value::String(s) => py_str(s),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}: {}", py_str(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Python's `repr(float)`: the shortest round-trip digits, `.0` for integral values, exponent form
/// below 1e-4 and from 1e16.
fn py_float(f: f64) -> String {
    let a = f.abs();
    if a != 0.0 && !(1e-4..1e16).contains(&a) {
        let s = format!("{f:e}");
        let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let exp: i32 = exp.parse().unwrap_or(0);
        format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        let s = format!("{f}");
        if s.contains('.') {
            s
        } else {
            format!("{s}.0")
        }
    }
}

/// Characters Python's `str.isprintable` rejects (an approximation of the Unicode categories
/// Cc, Cf, Zl, Zp, Zs other than the space, Co and Cs for the common blocks).
fn py_unprintable(c: char) -> bool {
    let u = u32::from(c);
    c.is_control()
        || (c != ' ' && c.is_whitespace())
        || matches!(u, 0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x180e | 0x200b..=0x200f
            | 0x202a..=0x202e | 0x2060..=0x2064 | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb
            | 0xe000..=0xf8ff | 0xf0000..)
}

/// Python's `repr(str)`.
fn py_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if py_unprintable(c) => {
                let u = u32::from(c);
                let _ = match u {
                    0..=0xff => write!(out, "\\x{u:02x}"),
                    0x100..=0xffff => write!(out, "\\u{u:04x}"),
                    _ => write!(out, "\\U{u:08x}"),
                };
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn color_keys_follow_the_contract_numbering() {
        assert_eq!(TOKEN_COUNT, 49);
        assert_eq!(&COLOR_KEYS[..12], &NEUTRAL_KEYS[..]);
        assert_eq!(&COLOR_KEYS[12..17], &["accent", "on-accent", "ok", "warn", "error"]);
        for (i, h) in HUES.iter().enumerate() {
            let h_idx = i + 1;
            assert_eq!(COLOR_KEYS[13 + 4 * h_idx], format!("hue-{h}"));
            assert_eq!(COLOR_KEYS[14 + 4 * h_idx], format!("hue-{h}-fill"));
            assert_eq!(COLOR_KEYS[15 + 4 * h_idx], format!("hue-{h}-edge"));
            assert_eq!(COLOR_KEYS[16 + 4 * h_idx], format!("hue-{h}-on"));
        }
        assert_eq!(token("hue-red-fill"), Some(18));
        assert_eq!(token("hue-neutral"), None);
    }

    #[test]
    fn ids() {
        for ok in ["a", "graphite", "my-theme-2", "a234567890123456789012345678901b"] {
            assert!(valid_id(ok), "{ok:?}");
        }
        for bad in ["", "Graphite", "1abc", "-abc", "graphite\n", "a_b", "a2345678901234567890123456789012b", "é"] {
            assert!(!valid_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn duplicated_members_are_named_by_their_dotted_path() {
        let e = parse_text(r#"{"a": 1, "b": {"c": 1, "c": 2}}"#).unwrap_err();
        assert_eq!(e, SourceError::at("b.c", "duplicate key"));
        let e = parse_text(r#"{"a": 1, "a": 1}"#).unwrap_err();
        assert_eq!(e.key.as_deref(), Some("a"));
        let e = parse_text("{\"a\": [{\"x\": 1, \"x\": 1}]}").unwrap_err();
        assert_eq!(e.key.as_deref(), Some("a.x"));
        let e = parse_text("{\"a\": 1,}").unwrap_err();
        assert_eq!(e.key, None);
        assert!(e.message.starts_with("not valid JSON: "), "{e}");
        assert!(parse_text("{} x").is_err());
        assert!(parse_bytes(b"\xff").unwrap_err().message.contains("UTF-8"));
        assert_eq!(
            parse_text(r#"{"a": [1, -2, 3.5, true, null, "x"]}"#).unwrap(),
            json!({"a": [1, -2, 3.5, true, null, "x"]})
        );
    }

    #[test]
    fn python_repr() {
        assert_eq!(py_repr(&json!("#f1f2f4\n")), r"'#f1f2f4\n'");
        assert_eq!(py_repr(&json!("it's")), r#""it's""#);
        assert_eq!(py_repr(&json!("it's \"x\"")), r#"'it\'s "x"'"#);
        assert_eq!(py_repr(&json!("Gräphite\u{7f}\u{a0}")), r"'Gräphite\x7f\xa0'");
        assert_eq!(py_repr(&json!(2)), "2");
        assert_eq!(py_repr(&json!(-2)), "-2");
        assert_eq!(py_repr(&json!(1.0)), "1.0");
        assert_eq!(py_repr(&json!(0.5)), "0.5");
        assert_eq!(py_repr(&json!(1e20)), "1e+20");
        assert_eq!(py_repr(&json!(1.5e-7)), "1.5e-07");
        assert_eq!(py_repr(&json!(null)), "None");
        assert_eq!(py_repr(&json!(true)), "True");
        assert_eq!(py_repr(&json!([1, "a"])), "[1, 'a']");
        assert_eq!(py_repr(&json!({"k": false})), "{'k': False}");
    }
}
