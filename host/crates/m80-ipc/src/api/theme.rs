//! `theme.*` and the `theme` topic (`host/docs/ipc/theme.md`, contract `docs/contracts/theme/ipc.md`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Method names.
pub mod method {
    /// Every theme: built-ins first, then user themes by id.
    pub const THEME_LIST: &str = "theme.list";
    /// One theme (default: the active one) and the theme in effect.
    pub const THEME_GET: &str = "theme.get";
    /// Pick a theme for a scope and/or switch the active scope.
    pub const THEME_SET: &str = "theme.set";
    /// Check, resolve, validate and store a theme source file (not activated).
    pub const THEME_IMPORT: &str = "theme.import";
    /// Write a theme's source as a JSON file.
    pub const THEME_EXPORT: &str = "theme.export";
    /// Remove a user theme.
    pub const THEME_DELETE: &str = "theme.delete";
    /// Check, resolve and validate a source without storing it.
    pub const THEME_VALIDATE: &str = "theme.validate";
    /// `theme.import` with the source given inline (gaps1 "Row 40").
    pub const THEME_SAVE: &str = "theme.save";
}

/// Notification method names.
pub mod notify {
    /// [`super::ThemeNote`]: the theme in effect or the set of themes changed. Topic `theme`.
    pub const THEME: &str = "theme";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["theme"];

/// Which slot is in effect (as in power).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Every computer's (per service install).
    #[default]
    Global,
    /// This computer's own.
    ThisComputer,
}

/// The four switches of a theme, as their value names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switches {
    /// `glyph` | `tinted`.
    #[serde(rename = "tile-style")]
    pub tile_style: String,
    /// `sharp` | `soft` | `round`.
    pub radius: String,
    /// `segmented` | `solid`.
    #[serde(rename = "bar-style")]
    pub bar_style: String,
    /// `geist` | `alexandria`.
    pub typeface: String,
}

/// A resolved theme (`docs/contracts/theme/README.md` "Resolved theme"): what both surfaces
/// consume. Clients ignore members and colour keys they do not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTheme {
    /// `1`.
    pub format: u32,
    /// Theme id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `dark` | `light`.
    pub scheme: String,
    /// The switches.
    pub switches: Switches,
    /// Every colour token (`COLOR_KEYS`) as a snapped lowercase `#rrggbb`.
    pub colors: BTreeMap<String, String>,
    /// The source's `default-wallpaper`, or `null`.
    #[serde(rename = "default-wallpaper", default)]
    pub default_wallpaper: Option<String>,
}

/// One problem with a theme source: `rule` `source` for a structural problem (`keys`: the
/// offending member as a dotted path, `[]` for the whole document), else a validation rule and the
/// two colours of the failed check. `message` is for people; do not parse it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// `source` or a validation rule (`text-contrast`, ...).
    pub rule: String,
    /// Dotted member path(s) or colour keys.
    pub keys: Vec<String>,
    /// Human-readable text.
    pub message: String,
}

/// The theme in effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Active {
    /// Its id.
    pub id: String,
    /// The active scope.
    pub scope: Scope,
    /// The resolved theme.
    pub theme: ResolvedTheme,
}

/// One entry of `theme.list` / the `themes` notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeInfo {
    /// Theme id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `dark` | `light`.
    pub scheme: String,
    /// One of the five built-in themes.
    pub builtin: bool,
    /// In this computer's profile section (every built-in; the first 8 valid user themes by id).
    pub on_keyboard: bool,
    /// The resolved theme; `null` exactly when `errors` is not empty.
    pub theme: Option<ResolvedTheme>,
    /// Why a stored user theme cannot be used under the current rules.
    pub errors: Vec<Problem>,
}

/// Result of `theme.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeList {
    /// Built-ins in the order graphite, slate, midnight, ember, paper, then user themes by id.
    pub themes: Vec<ThemeInfo>,
}

/// Params of `theme.get` (`id` and `slot` not together).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ThemeGetParams {
    /// The theme to describe (default: the active one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Describe the theme this slot puts in effect instead; the scope does not change (gaps1 "Row 7").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// The id each slot holds as stored (`theme.get` `slots`, gaps1 "Row 7").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSlots {
    /// The global slot's theme id.
    pub global: String,
    /// This computer's slot; null while it was never set (it is then a copy of the global one).
    pub this_computer: Option<String>,
}

/// Result of `theme.get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeGet {
    /// The requested theme's id.
    pub id: String,
    /// It is a built-in theme.
    pub builtin: bool,
    /// Its source (as stored).
    pub source: Value,
    /// Its resolved theme; `null` when `errors` is not empty.
    pub theme: Option<ResolvedTheme>,
    /// Its problems under the current rules.
    pub errors: Vec<Problem>,
    /// The theme in effect.
    pub active: Active,
    /// The id each slot holds as stored; absent from a service before gaps1 "Row 7" (which also
    /// ignores `slot`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<ThemeSlots>,
}

/// Params of `theme.set` (at least one member).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ThemeSetParams {
    /// The theme for the scope's slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Make this scope active (default: the active scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    /// Set this slot's theme (`id` required) without switching the scope; never with `scope`
    /// (gaps1 "Row 7").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Result of `theme.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSetResult {
    /// The theme now in effect.
    pub active: Active,
}

/// Params of `theme.import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeImportParams {
    /// Absolute path of the theme source file (at most 64 KiB).
    pub path: String,
    /// Replace an existing user theme with the same id.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replace: bool,
}

/// Result of `theme.import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeImportResult {
    /// The stored theme's id.
    pub id: String,
}

/// Params of `theme.export`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeExportParams {
    /// The theme.
    pub id: String,
    /// Absolute path of the file to write.
    pub path: String,
}

/// Params of `theme.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeDeleteParams {
    /// The user theme.
    pub id: String,
}

/// Params of `theme.save`: `theme.import` with the source inline (gaps1 "Row 40").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeSaveParams {
    /// The theme source (at most 64 KiB serialised compactly).
    pub source: Value,
    /// Replace an existing user theme with the same id.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replace: bool,
}

/// Result of `theme.save`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSaveResult {
    /// The stored theme's id.
    pub id: String,
}

/// Params of `theme.validate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeValidateParams {
    /// The theme source (any JSON value; a non-object is reported as a problem).
    pub source: Value,
}

/// Result of `theme.validate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeValidateResult {
    /// No problem.
    pub valid: bool,
    /// One `source` problem, or every failed validation check in order.
    pub errors: Vec<Problem>,
    /// The resolved theme (also when validation failed); `null` for a structural problem.
    pub theme: Option<ResolvedTheme>,
}

/// Params of a `theme` notification: exactly one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeNote {
    /// The theme in effect changed (`{"active": Active}`).
    Active(Box<Active>),
    /// The set of themes changed (`{"themes": [ThemeInfo]}`).
    Themes(Vec<ThemeInfo>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn resolved() -> ResolvedTheme {
        ResolvedTheme {
            format: 1,
            id: "graphite".into(),
            name: "Graphite".into(),
            scheme: "dark".into(),
            switches: Switches {
                tile_style: "tinted".into(),
                radius: "soft".into(),
                bar_style: "segmented".into(),
                typeface: "geist".into(),
            },
            colors: BTreeMap::from([("bg".to_string(), "#080808".to_string())]),
            default_wallpaper: None,
        }
    }

    #[test]
    fn resolved_theme_keeps_the_contract_member_names() {
        let mut v = serde_json::to_value(resolved()).unwrap();
        assert_eq!(v["switches"]["tile-style"], "tinted");
        assert_eq!(v["switches"]["bar-style"], "segmented");
        assert_eq!(v["default-wallpaper"], Value::Null);
        // unknown members are ignored, a missing default-wallpaper reads as null
        v.as_object_mut().unwrap().remove("default-wallpaper");
        v["later"] = json!(1);
        let back: ResolvedTheme = serde_json::from_value(v).unwrap();
        assert_eq!(back, resolved());
    }

    #[test]
    fn notes_have_one_member() {
        let n = ThemeNote::Themes(vec![]);
        assert_eq!(serde_json::to_value(&n).unwrap(), json!({"themes": []}));
        let a = Active {
            id: "graphite".into(),
            scope: Scope::ThisComputer,
            theme: resolved(),
        };
        let v = serde_json::to_value(ThemeNote::Active(Box::new(a.clone()))).unwrap();
        assert_eq!(v["active"]["scope"], "this_computer");
        assert_eq!(
            serde_json::from_value::<ThemeNote>(v).unwrap(),
            ThemeNote::Active(Box::new(a))
        );
    }

    #[test]
    fn params_omit_absent_members() {
        assert_eq!(
            serde_json::to_value(ThemeSetParams::default()).unwrap(),
            json!({})
        );
        let p: ThemeImportParams = serde_json::from_value(json!({"path": "/x.json"})).unwrap();
        assert!(!p.replace);
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({"path": "/x.json"}));
        let s = ThemeSetParams {
            id: Some("paper".into()),
            slot: Some(Scope::Global),
            ..ThemeSetParams::default()
        };
        assert_eq!(
            serde_json::to_value(s).unwrap(),
            json!({"id": "paper", "slot": "global"})
        );
        let g = ThemeGetParams {
            slot: Some(Scope::ThisComputer),
            ..ThemeGetParams::default()
        };
        assert_eq!(
            serde_json::to_value(g).unwrap(),
            json!({"slot": "this_computer"})
        );
        let sv: ThemeSaveParams = serde_json::from_value(json!({"source": {"id": "x"}})).unwrap();
        assert!(!sv.replace);
        assert_eq!(serde_json::to_value(&sv).unwrap(), json!({"source": {"id": "x"}}));
    }

    #[test]
    fn slots_keep_a_null_this_computer_and_an_older_get_has_none() {
        let s = ThemeSlots {
            global: "graphite".into(),
            this_computer: None,
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({"global": "graphite", "this_computer": null})
        );
        let a = Active {
            id: "graphite".into(),
            scope: Scope::Global,
            theme: resolved(),
        };
        let old = json!({
            "id": "graphite", "builtin": true, "source": {}, "theme": null, "errors": [],
            "active": serde_json::to_value(&a).unwrap(),
        });
        let g: ThemeGet = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(g.slots, None);
        assert_eq!(serde_json::to_value(&g).unwrap(), old);
    }
}
