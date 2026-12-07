//! The theme feature's state as plain data: the built-in and user themes, the slots, and what
//! follows from them (the theme in effect, `theme.list`, the section bytes). Pure: persistence and
//! notifications are the feature's (`mod.rs`).

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use m80_ipc::api::theme::{Active, Problem, Scope, ThemeInfo, ThemeSlots};
use serde_json::Value;

use super::resolve::{resolve, Resolved};
use super::section;
use super::source::{self, Parsed, SourceError, SCHEMES};
use super::store::{Slots, DEFAULT_THEME};
use super::validate;

/// The built-in theme sources (`design/tokens/themes/<id>.json`, embedded at build time), in the
/// contract's order: graphite (the default) first.
pub const BUILTIN_SOURCES: [(&str, &str); 5] = [
    ("graphite", include_str!("../../../../../../design/tokens/themes/graphite.json")),
    ("slate", include_str!("../../../../../../design/tokens/themes/slate.json")),
    ("midnight", include_str!("../../../../../../design/tokens/themes/midnight.json")),
    ("ember", include_str!("../../../../../../design/tokens/themes/ember.json")),
    ("paper", include_str!("../../../../../../design/tokens/themes/paper.json")),
];

/// True for the id of a built-in theme (reserved: no import replaces it, no delete removes it).
pub fn is_builtin(id: &str) -> bool {
    BUILTIN_SOURCES.iter().any(|(b, _)| *b == id)
}

/// A structural problem as an IPC [`Problem`] (`rule` `source`).
pub fn source_problem(e: &SourceError) -> Problem {
    Problem {
        rule: "source".into(),
        keys: e.key.iter().cloned().collect(),
        message: e.to_string(),
    }
}

/// The structural check, resolution and validation of a source: `Err` for a structural problem,
/// else the resolved theme and its findings (empty = valid).
pub fn check(v: &Value) -> Result<(Parsed, Resolved, Vec<Problem>), Problem> {
    let p = source::check(v).map_err(|e| source_problem(&e))?;
    let r = resolve(&p);
    let f = validate::findings(&r);
    Ok((p, r, f))
}

/// One theme as the service holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Its id (for a stored file: the file's stem).
    pub id: String,
    /// One of the built-ins.
    pub builtin: bool,
    /// Its source as stored.
    pub source: Value,
    /// The file text (what `theme.export` writes).
    pub text: String,
    /// The resolved theme, when the source passed the structural check.
    pub resolved: Option<Resolved>,
    /// Its problems under the current rules (empty = valid).
    pub errors: Vec<Problem>,
}

impl Theme {
    /// A theme from file text (a built-in's, or a stored user theme's file `<id>.json`).
    pub fn from_bytes(id: &str, builtin: bool, bytes: &[u8]) -> Theme {
        let text = String::from_utf8_lossy(bytes).into_owned();
        let (source, resolved, mut errors) = match source::parse_bytes(bytes) {
            Err(e) => (Value::Null, None, vec![source_problem(&e)]),
            Ok(v) => match check(&v) {
                Err(p) => (v, None, vec![p]),
                Ok((_, r, f)) => (v, Some(r), f),
            },
        };
        if let Some(r) = &resolved {
            if r.id != id {
                errors.insert(
                    0,
                    Problem {
                        rule: "source".into(),
                        keys: vec!["id".into()],
                        message: format!("id: {:?} does not match the file name {id}.json", r.id),
                    },
                );
            }
        }
        Theme {
            id: id.to_owned(),
            builtin,
            source,
            text,
            resolved,
            errors,
        }
    }

    /// A user theme from a source that passed every check, stored as its canonical text.
    pub fn user(source: Value, parsed: &Parsed, resolved: Resolved) -> Theme {
        Theme {
            id: resolved.id.clone(),
            builtin: false,
            text: source::canonical_text(&source, parsed),
            source,
            resolved: Some(resolved),
            errors: vec![],
        }
    }

    /// The resolved theme if the theme is valid.
    pub fn valid(&self) -> Option<&Resolved> {
        if self.errors.is_empty() {
            self.resolved.as_ref()
        } else {
            None
        }
    }

    fn name(&self) -> String {
        match &self.resolved {
            Some(r) => r.name.clone(),
            None => self.source["name"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .map_or_else(|| self.id.clone(), str::to_owned),
        }
    }

    fn scheme(&self) -> String {
        match &self.resolved {
            Some(r) => r.scheme_name().to_owned(),
            None => self.source["scheme"]
                .as_str()
                .filter(|s| SCHEMES.contains(s))
                .unwrap_or(SCHEMES[0])
                .to_owned(),
        }
    }

    /// Its `theme.list` entry.
    pub fn info(&self, on_keyboard: bool) -> ThemeInfo {
        ThemeInfo {
            id: self.id.clone(),
            name: self.name(),
            scheme: self.scheme(),
            builtin: self.builtin,
            on_keyboard,
            theme: self.valid().map(Resolved::to_api),
            errors: self.errors.clone(),
        }
    }
}

/// The five built-in themes, resolved once.
pub static BUILTINS: LazyLock<Arc<Vec<Theme>>> = LazyLock::new(|| {
    Arc::new(
        BUILTIN_SOURCES
            .iter()
            .map(|(id, text)| {
                let t = Theme::from_bytes(id, true, text.as_bytes());
                if !t.errors.is_empty() {
                    tracing::error!(theme = id, errors = ?t.errors, "built-in theme fails validation");
                }
                t
            })
            .collect(),
    )
});

/// Built-ins, user themes and slots.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// The built-in themes, graphite first.
    pub builtins: Arc<Vec<Theme>>,
    /// The stored user themes by id.
    pub users: BTreeMap<String, Arc<Theme>>,
    /// Slots and active scope.
    pub slots: Slots,
}

impl Model {
    /// A model with the built-ins.
    pub fn new(users: BTreeMap<String, Arc<Theme>>, slots: Slots) -> Model {
        Model {
            builtins: BUILTINS.clone(),
            users,
            slots,
        }
    }

    /// A theme by id.
    pub fn find(&self, id: &str) -> Option<&Theme> {
        self.builtins
            .iter()
            .find(|t| t.id == id)
            .or_else(|| self.users.get(id).map(|t| &**t))
    }

    fn graphite(&self) -> &Theme {
        self.builtins
            .iter()
            .find(|t| t.id == DEFAULT_THEME)
            .unwrap_or(&self.builtins[0])
    }

    /// The theme `slot` puts in effect: that slot's theme, or graphite when it names a theme that
    /// does not exist or does not validate (`theme.get {"slot"}`, gaps1 "Row 7").
    pub fn in_effect(&self, slot: Scope) -> (&Theme, &Resolved) {
        if let Some(t) = self.find(self.slots.id(slot)) {
            if let Some(r) = t.valid() {
                return (t, r);
            }
        }
        let g = self.graphite();
        let r = g
            .resolved
            .as_ref()
            .expect("the built-in graphite theme resolves (design/tokens/themes/graphite.json)");
        (g, r)
    }

    /// The theme in effect: the active slot's theme, or graphite when that names a theme that
    /// does not exist or does not validate.
    pub fn effective(&self) -> (&Theme, &Resolved) {
        self.in_effect(self.slots.scope)
    }

    /// The id each slot holds as stored (`theme.get` `slots`).
    pub fn stored_slots(&self) -> ThemeSlots {
        ThemeSlots {
            global: self.slots.global.clone(),
            this_computer: self.slots.this_computer.clone(),
        }
    }

    /// The theme in effect, as IPC `Active`.
    pub fn active(&self) -> Active {
        let (t, r) = self.effective();
        Active {
            id: t.id.clone(),
            scope: self.slots.scope,
            theme: r.to_api(),
        }
    }

    /// The user themes carried in the section's `alt`: the valid ones by id, at most 8.
    pub fn alt(&self) -> Vec<&Theme> {
        self.users
            .values()
            .filter(|t| t.valid().is_some())
            .take(section::ALT_MAX)
            .map(|t| &**t)
            .collect()
    }

    /// `theme.list`: built-ins in order, then user themes by id.
    pub fn list(&self) -> Vec<ThemeInfo> {
        let alt: Vec<&str> = self.alt().iter().map(|t| t.id.as_str()).collect();
        self.builtins
            .iter()
            .map(|t| t.info(true))
            .chain(self.users.values().map(|t| t.info(alt.contains(&t.id.as_str()))))
            .collect()
    }

    /// This computer's `theme.cbor`.
    pub fn section(&self) -> Vec<u8> {
        let (_, active) = self.effective();
        let alt: Vec<&Resolved> = self.alt().iter().filter_map(|t| t.valid()).collect();
        section::encode(active, &alt)
    }
}
