//! Plugin action types: the service seam of the deck feature (`docs/contracts/deck/README.md`
//! "Seams", "Service: plugin action registry"). Owner: deck-host; consumer: the plugin runtime (a
//! later wave), which registers the action types a plugin's computer part provides.
//!
//! Rules (normative for deck-host; the plugin runtime may rely on them): built-in types are the
//! deck feature's own and are never registered (bare ids); `deck.actions` lists built-ins, then
//! registered types by id; `validate` is called by `deck.set` and `check_import` for actions of
//! that type (an unregistered type's params are stored as they are); `run` is called at most once
//! per run event, after the refusal checks, and the deck feature applies the 2 s `running` ACK, the
//! final ACK and the log around it; a type whose `state` is `press` gets its toggles flipped like a
//! built-in's.
//!
//! deck-host's bodies (replacing the scaffold's stub, every signature kept): `register` refuses a
//! taken id, an id not of the form `[a-z0-9_-]+ "." [a-z0-9_.-]+` of at most 64 bytes, one not
//! starting with `<plugin>.`, a name outside 1–48 bytes and a `params` schema outside the form
//! subset (ipc.md "ActionType"); `unregister_plugin` removes a plugin's types (their buttons keep
//! their actions, their presses are refused `action not available`); `set_state` hands the patch to
//! the deck feature, which applies it only to buttons whose action's type belongs to that plugin,
//! sends STATE_SET to the keyboard when a session can take it and keeps it for every later
//! handshake; `ids` lists the registered types.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

/// How a toggle whose action is of this type decides on or off (GAPS row 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateSource {
    /// The deck feature flips the toggle after every run that ends ok (every built-in type).
    Press,
    /// The action type reports it with `DeckActions::set_state`.
    Reported,
}

/// A plugin action type as `deck.actions` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionTypeInfo {
    /// `<plugin>.<name>`: `[a-z0-9_-]+` "." `[a-z0-9_.-]+`, at most 64 bytes, starting with `plugin` and a dot.
    pub id: String,
    /// The Action select's label, 1-48 bytes.
    pub name: String,
    /// The plugin id.
    pub plugin: String,
    /// JSON-Schema of `params` in the form subset (ipc.md "ActionType").
    pub params: serde_json::Value,
    /// How its toggles decide on or off.
    pub state: StateSource,
}

/// One INPUT event of a button (channel.md "INPUT").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEv {
    /// The finger went down on the button.
    Down,
    /// The finger went up on the button.
    Up,
    /// The press became a long press.
    Long,
    /// The press was cancelled.
    Cancel,
}

/// What started a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunSource {
    /// A press on the keyboard.
    Press,
    /// A long press on the keyboard.
    Long,
    /// `deck.test`.
    Test,
}

/// One run, as the action type sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCtx {
    /// The button id; None for a `deck.test` without `button`.
    pub button: Option<String>,
    /// What started the run.
    pub source: RunSource,
}

/// How a run ended. `Failed` carries the detail ("Failed: <detail>"; the ACK reason is it cut to 48 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    /// The run succeeded.
    Ok,
    /// The run failed, with the detail.
    Failed(String),
}

/// `params` refused by `validate`: the member (a path below `params`, e.g. "city") and a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamError {
    /// The member, a path below `params`.
    pub key: String,
    /// Why it was refused.
    pub message: String,
}

/// A plugin action type (registered by the plugin runtime).
pub trait ActionType: Send + Sync + 'static {
    /// The type as `deck.actions` lists it.
    fn info(&self) -> ActionTypeInfo;
    /// May `params` be stored (deck.set, profile.import)? No I/O; changes nothing.
    fn validate(&self, params: &serde_json::Value) -> Result<(), ParamError>;
    /// Runs once. Never called again for the same button before the previous run ended.
    fn run<'a>(
        &'a self,
        h: &'a crate::service::ServiceHandle,
        ctx: RunCtx,
        params: &'a serde_json::Value,
    ) -> crate::feature::BoxFuture<'a, RunOutcome>;
    /// Every INPUT of a button whose action is of this type, in arrival order, before the run its run event
    /// starts. Must not block.
    fn on_input(&self, h: &crate::service::ServiceHandle, button: &str, ev: InputEv) {
        let _ = (h, button, ev);
    }
}

/// A change of a button's live state. Per member: None = unchanged, Some(None) = back to the layout's value,
/// Some(Some(v)) = set (STATE_SET, channel.md).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatePatch {
    /// Toggle state.
    pub on: Option<Option<bool>>,
    /// Label.
    pub label: Option<Option<String>>,
    /// Hue index.
    pub hue: Option<Option<u8>>,
    /// Badge text.
    pub badge: Option<Option<String>>,
    /// Progress, percent.
    pub progress: Option<Option<u8>>,
}

/// Where `set_state` patches go (the deck feature's core).
pub(crate) trait StateHook: Send + Sync {
    /// A plugin type's patch for `button`.
    fn plugin_state(&self, plugin: &str, button: &str, patch: StatePatch);
}

/// A registered type and the info it gave at registration.
struct Entry {
    t: Arc<dyn ActionType>,
    info: ActionTypeInfo,
}

/// The registry, owned by the deck feature.
pub struct DeckActions {
    /// Registered types by id.
    types: Mutex<BTreeMap<String, Entry>>,
    /// The deck feature's core, once it runs.
    hook: OnceLock<Weak<dyn StateHook>>,
}

impl std::fmt::Debug for DeckActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckActions")
            .field("ids", &self.ids())
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `<plugin>.<name>`: `[a-z0-9_-]+` "." `[a-z0-9_.-]+`, at most 64 bytes.
fn valid_type_id(id: &str) -> bool {
    id.len() <= 64 && super::validate::plugin_type_form(id)
}

/// The form subset of JSON-Schema (ipc.md "ActionType"): a top-level `"type": "object"` with
/// `properties` and `required`; each property `string` (optional `enum`, `maxLength`), `integer` or
/// `number` (optional `minimum`, `maximum`) or `boolean`, each with optional `title`,
/// `description`, `default`; nothing nested.
pub(crate) fn form_subset(schema: &serde_json::Value) -> Result<(), String> {
    use serde_json::Value;
    let top = schema.as_object().ok_or("the schema must be an object")?;
    for k in top.keys() {
        if !matches!(
            k.as_str(),
            "type" | "properties" | "required" | "additionalProperties" | "title" | "description"
                | "$schema"
        ) {
            return Err(format!("the schema has {k:?}, outside the form subset"));
        }
    }
    if top.get("type") != Some(&Value::String("object".into())) {
        return Err("the schema's type must be \"object\"".into());
    }
    let empty = serde_json::Map::new();
    let props = match top.get("properties") {
        None => &empty,
        Some(Value::Object(p)) => p,
        Some(_) => return Err("properties must be an object".into()),
    };
    if let Some(r) = top.get("required") {
        let list = r.as_array().ok_or("required must be a list")?;
        for n in list {
            let n = n.as_str().ok_or("required names properties")?;
            if !props.contains_key(n) {
                return Err(format!("required {n:?} is not a property"));
            }
        }
    }
    if let Some(a) = top.get("additionalProperties") {
        if !a.is_boolean() {
            return Err("additionalProperties must be true or false".into());
        }
    }
    for (name, p) in props {
        let p = p
            .as_object()
            .ok_or_else(|| format!("property {name:?} must be an object"))?;
        let ty = p.get("type").and_then(Value::as_str).unwrap_or("");
        let extra: &[&str] = match ty {
            "string" => &["enum", "maxLength"],
            "integer" | "number" => &["minimum", "maximum"],
            "boolean" => &[],
            _ => return Err(format!("property {name:?} has an unsupported type")),
        };
        for (k, v) in p {
            let ok = match k.as_str() {
                "type" | "default" => true,
                "title" | "description" => v.is_string(),
                "enum" if extra.contains(&"enum") => v
                    .as_array()
                    .is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_string)),
                "maxLength" if extra.contains(&"maxLength") => v.is_u64(),
                "minimum" | "maximum" if extra.contains(&k.as_str()) => v.is_number(),
                _ => false,
            };
            if !ok {
                return Err(format!(
                    "property {name:?} has {k:?}, outside the form subset"
                ));
            }
        }
    }
    Ok(())
}

impl DeckActions {
    /// An empty registry (the deck feature's build).
    pub(crate) fn new() -> DeckActions {
        DeckActions {
            types: Mutex::new(BTreeMap::new()),
            hook: OnceLock::new(),
        }
    }

    /// Connects `set_state` to the deck feature's core (once, at its start).
    pub(crate) fn set_hook(&self, hook: Weak<dyn StateHook>) {
        let _ = self.hook.set(hook);
    }

    /// The registered type `id`.
    pub(crate) fn get(&self, id: &str) -> Option<Arc<dyn ActionType>> {
        lock(&self.types).get(id).map(|e| e.t.clone())
    }

    /// The registered types' infos (as given at registration), by id.
    pub(crate) fn infos(&self) -> Vec<ActionTypeInfo> {
        lock(&self.types).values().map(|e| e.info.clone()).collect()
    }

    /// Registers a plugin action type (the plugin runtime, when a plugin's computer part loads). Err if the id is
    /// taken, not of the `<plugin>.<name>` form or not starting with `info().plugin`, or the schema is outside the
    /// form subset.
    pub fn register(&self, t: std::sync::Arc<dyn ActionType>) -> Result<(), String> {
        let info = t.info();
        if !valid_type_id(&info.id) {
            return Err(format!(
                "action type {:?} is not of the form <plugin>.<name>",
                info.id
            ));
        }
        if info.plugin.is_empty() || !info.id.starts_with(&format!("{}.", info.plugin)) {
            return Err(format!(
                "action type {:?} does not start with its plugin {:?} and a dot",
                info.id, info.plugin
            ));
        }
        if info.name.is_empty() || info.name.len() > 48 {
            return Err(format!(
                "action type {:?}: the name must be 1 to 48 bytes",
                info.id
            ));
        }
        form_subset(&info.params).map_err(|e| format!("action type {:?}: {e}", info.id))?;
        let mut types = lock(&self.types);
        if types.contains_key(&info.id) {
            return Err(format!("action type {:?} is already registered", info.id));
        }
        types.insert(info.id.clone(), Entry { t, info });
        Ok(())
    }

    /// Removes every type of `plugin` (its computer part stopped). Buttons keep their actions; their presses are
    /// refused `action not available` until the types are back.
    pub fn unregister_plugin(&self, plugin: &str) {
        lock(&self.types).retain(|_, e| e.info.plugin != plugin);
    }

    /// Sets `button`'s live state if its action's type belongs to `plugin` (else ignored and logged). Sent to the
    /// keyboard at once when linked, and again after every handshake. Never blocks.
    pub fn set_state(&self, plugin: &str, button: &str, patch: StatePatch) {
        match self.hook.get().and_then(Weak::upgrade) {
            Some(core) => core.plugin_state(plugin, button, patch),
            None => tracing::debug!(plugin, button, "deck: set_state before the feature runs; ignored"),
        }
    }

    /// The registered type ids, sorted (diagnostics, tests).
    pub fn ids(&self) -> Vec<String> {
        lock(&self.types).keys().cloned().collect()
    }
}

/// The deck feature's registry, or None if the deck feature is not part of this service.
pub fn actions(h: &crate::service::ServiceHandle) -> Option<std::sync::Arc<DeckActions>> {
    h.feature::<super::DeckFeature>()
        .map(|f| f.actions.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::BoxFuture;
    use crate::service::ServiceHandle;
    use serde_json::{json, Value};

    struct Weather {
        id: &'static str,
        plugin: &'static str,
        params: Value,
    }

    impl ActionType for Weather {
        fn info(&self) -> ActionTypeInfo {
            ActionTypeInfo {
                id: self.id.into(),
                name: "Weather".into(),
                plugin: self.plugin.into(),
                params: self.params.clone(),
                state: StateSource::Press,
            }
        }
        fn validate(&self, _params: &Value) -> Result<(), ParamError> {
            Ok(())
        }
        fn run<'a>(
            &'a self,
            _h: &'a ServiceHandle,
            _ctx: RunCtx,
            _params: &'a Value,
        ) -> BoxFuture<'a, RunOutcome> {
            Box::pin(async { RunOutcome::Ok })
        }
    }

    fn t(id: &'static str, plugin: &'static str) -> Arc<dyn ActionType> {
        Arc::new(Weather {
            id,
            plugin,
            params: json!({"type": "object"}),
        })
    }

    /// The stub's rules hold for the real body.
    #[test]
    fn register_refuses_taken_dotless_and_foreign_ids() {
        let r = DeckActions::new();
        r.register(t("weather.show", "weather")).unwrap();
        r.register(t("weather.city.set", "weather")).unwrap();
        r.register(t("clock.alarm", "clock")).unwrap();
        assert!(r.register(t("weather.show", "weather")).is_err(), "taken");
        assert!(r.register(t("weather", "weather")).is_err(), "no dot");
        assert!(r.register(t("clock.show", "weather")).is_err(), "another plugin's");
        assert!(r.register(t("weatherx.show", "weather")).is_err(), "not <plugin>.");
        assert_eq!(r.ids(), ["clock.alarm", "weather.city.set", "weather.show"]);
        r.unregister_plugin("weather");
        assert_eq!(r.ids(), ["clock.alarm"]);
        r.set_state("clock", "b1", StatePatch::default());
        assert_eq!(r.ids(), ["clock.alarm"]);
        assert!(r.get("clock.alarm").is_some() && r.get("weather.show").is_none());
    }

    #[test]
    fn register_checks_the_id_form_and_the_schema() {
        let r = DeckActions::new();
        let with = |params: Value| -> Arc<dyn ActionType> {
            Arc::new(Weather {
                id: "w.x",
                plugin: "w",
                params,
            })
        };
        for bad in ["W.x", "w.X", "w.x y", "w.", ".x", "w-x"] {
            let a: Arc<dyn ActionType> = Arc::new(Weather {
                id: Box::leak(bad.to_string().into_boxed_str()),
                plugin: "w",
                params: json!({"type": "object"}),
            });
            assert!(r.register(a).is_err(), "{bad}");
        }
        let long: &'static str = Box::leak(format!("w.{}", "x".repeat(63)).into_boxed_str());
        assert!(r.register(t(long, "w")).is_err(), "longer than 64 bytes");
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../../../docs/contracts/deck/fixtures/ipc_deck_actions_plugin.json"
        ))
        .unwrap();
        let weather = fixture["result"]["types"][7]["params"].clone();
        assert!(form_subset(&weather).is_ok(), "{weather}");
        for bad in [
            json!({"type": "array"}),
            json!({"type": "object", "properties": {"a": {"type": "object"}}}),
            json!({"type": "object", "properties": {"a": {"type": "string", "minimum": 1}}}),
            json!({"type": "object", "properties": {"a": {"type": "integer", "enum": [1]}}}),
            json!({"type": "object", "properties": {"a": {"type": "string"}}, "required": ["b"]}),
            json!({"type": "object", "properties": {}, "oneOf": []}),
            json!({"type": "object", "properties": {"a": {"type": "string", "items": {}}}}),
        ] {
            assert!(form_subset(&bad).is_err(), "{bad}");
            assert!(r.register(with(bad)).is_err());
        }
        assert!(r.register(with(weather)).is_ok());
        assert_eq!(r.infos()[0].id, "w.x");
    }

    #[test]
    fn state_source_is_snake_case_on_the_wire() {
        assert_eq!(json!(StateSource::Press), json!("press"));
        assert_eq!(json!(StateSource::Reported), json!("reported"));
    }
}
