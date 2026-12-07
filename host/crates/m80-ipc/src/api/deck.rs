//! `deck.*` and the `deck` topic (`host/docs/ipc/deck.md`, contract `docs/contracts/deck/ipc.md`):
//! Quick Actions. Byte strings are lowercase hex text (`sha256` 64 digits); times are the service's
//! wall clock, Unix ms.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Method names.
pub mod method {
    /// This computer's configuration, its live state and where the keyboard is with it.
    pub const DECK_GET: &str = "deck.get";
    /// Replace this computer's whole configuration.
    pub const DECK_SET: &str = "deck.set";
    /// The action types: built-ins, then plugin types.
    pub const DECK_ACTIONS: &str = "deck.actions";
    /// Search the icon library.
    pub const DECK_ICONS_SEARCH: &str = "deck.icons.search";
    /// A PNG preview of an icon source.
    pub const DECK_ICONS_PREVIEW: &str = "deck.icons.preview";
    /// Run an action once, now.
    pub const DECK_TEST: &str = "deck.test";
    /// The run log, newest first.
    pub const DECK_LOG: &str = "deck.log";
    /// Clear the run log.
    pub const DECK_LOG_CLEAR: &str = "deck.log_clear";
}

/// Notification method names.
pub mod notify {
    /// [`super::DeckNote`]: exactly one member per notification. Topic `deck`.
    pub const DECK: &str = "deck";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["deck"];

/// What a press runs: `{"type", "params"}` (contract README "Action types").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    /// A built-in type id (`command`, `open`, ...) or a plugin type `<plugin>.<name>`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The type's parameters (a JSON object).
    pub params: Value,
}

/// A button's live values (sent to the keyboard with STATE_SET); a member is absent when that
/// property shows the layout's value.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ButtonState {
    /// A toggle's on / off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// A label a plugin type set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A hue a plugin type set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue: Option<u8>,
    /// A badge a plugin type set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// A progress (0–100) a plugin type set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<u8>,
}

impl ButtonState {
    /// True when no property has a live value.
    pub fn is_empty(&self) -> bool {
        self == &ButtonState::default()
    }
}

/// One button (`deck.get`, the `deck.set` result: every member written).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ButtonCfg {
    /// Unique across the configuration.
    pub id: String,
    /// The top-left cell's column.
    pub x: u32,
    /// The top-left cell's row.
    pub y: u32,
    /// Span in cells.
    pub w: u32,
    /// Span in cells.
    pub h: u32,
    /// `""`: no label.
    pub label: String,
    /// Hue index 0–8.
    pub hue: u32,
    /// Own body colour `0xRRGGBB`.
    pub bg: Option<u32>,
    /// Own glyph and label colour `0xRRGGBB`.
    pub fg: Option<u32>,
    /// `push`, `toggle` or `folder`.
    pub kind: String,
    /// Folders: the page they open.
    pub target: Option<String>,
    /// What a press runs.
    pub action: Option<Action>,
    /// `lib:<icon id>` or `img:<sha256 hex>`.
    pub icon_src: Option<String>,
    /// The image fills the tile body.
    pub icon_fill: bool,
    /// Read-only: SHA-256 of the rendered icon file.
    pub icon: Option<String>,
    /// Read-only: from an imported profile, not tested here yet.
    pub imported: bool,
    /// Read-only: the live state.
    pub state: Option<ButtonState>,
}

/// One page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageCfg {
    /// Unique among the pages.
    pub id: String,
    /// Shown in the editor only.
    pub name: String,
    /// Columns, 1–6.
    pub cols: u32,
    /// Rows, 1–6.
    pub rows: u32,
    /// In (`y`, `x`) order.
    pub buttons: Vec<ButtonCfg>,
}

/// Whether the keyboard has this configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    /// `delivered`, `sending`, `waiting`, `unsupported` or `failed`.
    pub state: String,
    /// The profile feature's error message (`failed` only).
    pub message: Option<String>,
}

impl Delivery {
    /// The keyboard confirmed the profile that holds this configuration.
    pub const DELIVERED: &'static str = "delivered";
    /// A capable keyboard is linked and the sync carrying it is pending or running.
    pub const SENDING: &'static str = "sending";
    /// No keyboard is linked.
    pub const WAITING: &'static str = "waiting";
    /// The linked keyboard lacks the `deck` or `profile` capability.
    pub const UNSUPPORTED: &'static str = "unsupported";
    /// The last sync attempt failed.
    pub const FAILED: &'static str = "failed";

    /// A delivery state without message.
    pub fn new(state: &str) -> Delivery {
        Delivery {
            state: state.into(),
            message: None,
        }
    }
}

/// Result of `deck.get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeckGet {
    /// The configuration.
    pub pages: Vec<PageCfg>,
    /// Incremented by every change of the stored configuration.
    pub rev: u64,
    /// Where the keyboard is with it.
    pub delivery: Delivery,
}

/// Kept for code written against the scaffold: the old name of [`DeckGet`].
pub type DeckState = DeckGet;

/// `deck.set` params: the pages, `PageCfg` with the optional members allowed absent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeckSetParams {
    /// The new configuration.
    pub pages: Vec<Value>,
}

/// Result of `deck.set`: the stored configuration, as `deck.get` gives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeckSetResult {
    /// The stored rev.
    pub rev: u64,
    /// The stored pages.
    pub pages: Vec<PageCfg>,
}

/// One action type (`deck.actions`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionType {
    /// Built-ins: a bare word; plugin types `<plugin>.<name>`.
    pub id: String,
    /// The editor's Action select label.
    pub name: String,
    /// The plugin id; null for built-ins.
    pub plugin: Option<String>,
    /// JSON-Schema of `params`.
    pub params: Value,
    /// `press` or `reported`.
    pub state: String,
}

/// Result of `deck.actions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeckActions {
    /// Built-in types, then plugin types by id.
    pub types: Vec<ActionType>,
}

/// `deck.icons.search` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconsSearchParams {
    /// The words to look for.
    pub q: String,
    /// 1–200, default 48.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One icon of the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconInfo {
    /// `<pack>/<name>`.
    pub id: String,
    /// The words of the icon.
    pub name: String,
    /// The pack id.
    pub pack: String,
}

/// Result of `deck.icons.search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconsSearchResult {
    /// At most `limit` icons, best first.
    pub icons: Vec<IconInfo>,
    /// Icons in the library.
    pub total: u64,
    /// Icons that matched (`total` for an empty `q`).
    pub matches: u64,
}

/// `deck.icons.preview` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconsPreviewParams {
    /// `lib:<id>`, `img:<sha256>` or an absolute path of a PNG, JPEG or SVG.
    pub src: String,
    /// 8–152.
    pub size: u32,
}

/// Result of `deck.icons.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconsPreviewResult {
    /// The PNG, base64.
    pub png_base64: String,
    /// A library glyph (white, tint it); false for a full-colour image.
    pub tint: bool,
}

/// `deck.test` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestParams {
    /// The action to run.
    pub action: Action,
    /// A stored button whose action equals `action` (clears its imported mark).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
}

/// Result of `deck.test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    /// `result` is `ok`.
    pub ok: bool,
    /// `ok`, `failed` or `refused`.
    pub result: String,
    /// Why it failed (`""` for a success).
    pub detail: String,
    /// How long it took; null when it did not start or has not ended.
    pub ms: Option<u64>,
    /// The last 4096 bytes of a command's output.
    pub log: String,
}

/// `deck.log` params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LogParams {
    /// 1–500, default 200.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One run or refusal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// When the run event happened (wall clock, Unix ms).
    pub t_ms: u64,
    /// The button (null for a `deck.test` without `button`).
    pub button: Option<String>,
    /// The button's label then.
    pub label: String,
    /// The page of the press (null for tests).
    pub page: Option<String>,
    /// The action that ran (null when none was configured).
    pub action: Option<Action>,
    /// `press`, `long` or `test`.
    pub source: String,
    /// `result` is `ok`.
    pub ok: bool,
    /// `ok`, `failed` or `refused`.
    pub result: String,
    /// Why it failed or was refused; `""` for a success.
    pub detail: String,
    /// Run event to end; null when it did not start.
    pub ms: Option<u64>,
}

/// Result of `deck.log`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogResult {
    /// Newest first.
    pub entries: Vec<LogEntry>,
}

/// The `state` notification's member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateNote {
    /// The button.
    pub button: String,
    /// Its live state now; null when none.
    pub state: Option<ButtonState>,
}

/// The `input` notification's member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputNote {
    /// The page shown.
    pub page: String,
    /// The button.
    pub button: String,
    /// `down`, `up`, `long` or `cancel`.
    pub ev: String,
    /// The press id.
    pub press: u64,
}

/// Params of one `deck` notification: exactly one member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckNote {
    /// The stored configuration changed.
    Rev(u64),
    /// `delivery` changed.
    Delivery(Delivery),
    /// A run ended or was refused.
    Result(LogEntry),
    /// A button's live state changed.
    State(StateNote),
    /// An INPUT arrived from the keyboard.
    Input(InputNote),
    /// `deck.log_clear` (always true).
    LogCleared(bool),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notes_have_exactly_one_member() {
        assert_eq!(json!(DeckNote::Rev(7)), json!({"rev": 7}));
        assert_eq!(json!(DeckNote::LogCleared(true)), json!({"log_cleared": true}));
        assert_eq!(
            json!(DeckNote::Delivery(Delivery::new(Delivery::SENDING))),
            json!({"delivery": {"state": "sending", "message": null}})
        );
        assert_eq!(
            json!(DeckNote::State(StateNote {
                button: "lights".into(),
                state: Some(ButtonState {
                    on: Some(false),
                    ..ButtonState::default()
                })
            })),
            json!({"state": {"button": "lights", "state": {"on": false}}})
        );
    }

    #[test]
    fn button_state_omits_layout_values_and_action_names_its_type() {
        assert_eq!(json!(ButtonState::default()), json!({}));
        assert!(ButtonState::default().is_empty());
        let a: Action = serde_json::from_value(json!({"type": "open", "params": {"target": "x"}}))
            .unwrap();
        assert_eq!(a.kind, "open");
        assert_eq!(json!(a)["type"], "open");
    }
}
