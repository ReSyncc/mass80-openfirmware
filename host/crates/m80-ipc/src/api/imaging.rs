//! `imaging.*` and the `imaging` topic: wallpapers (`host/docs/ipc/imaging.md`, contract
//! `docs/contracts/imaging/ipc.md`). No method talks to the device: the effective wallpapers reach it
//! inside the theme's profile section.

use serde::{Deserialize, Serialize};

pub use super::theme::Scope;

/// Method names.
pub mod method {
    /// The wallpapers of a slot (default: the active one) and the starters.
    pub const IMAGING_GET: &str = "imaging.get";
    /// A picture's displayed size and a preview, for the crop dialog (nothing is stored).
    pub const IMAGING_INSPECT: &str = "imaging.inspect";
    /// Process and store a picture (or take a starter) and append it to a slot's list.
    pub const IMAGING_ADD: &str = "imaging.add";
    /// Take a wallpaper out of a slot's list (a picture no slot lists is deleted).
    pub const IMAGING_REMOVE: &str = "imaging.remove";
    /// Replace a slot's list and / or its rotation interval, and / or switch the scope.
    pub const IMAGING_SET: &str = "imaging.set";
    /// A wallpaper's device image as a PNG.
    pub const IMAGING_IMAGE: &str = "imaging.image";
}

/// Notification method names.
pub mod notify {
    /// [`super::Wallpapers`] of the active scope, whenever a member changes. Topic `imaging`.
    pub const IMAGING: &str = "imaging";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["imaging"];

/// One wallpaper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpaper {
    /// A starter's id (`contour` …) or 16 hex digits (a picture: its file's SHA-256 prefix).
    pub id: String,
    /// At most 48 bytes of UTF-8.
    pub name: String,
    /// One of the six built-in pictures.
    pub starter: bool,
    /// 64 lowercase hex digits: SHA-256 of the device file.
    pub sha256: String,
    /// The stored file has gone (left out of the theme section).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

/// The wallpapers of one slot: result of `imaging.get` / `remove` / `set`, the `imaging` notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpapers {
    /// The active scope (the theme's).
    pub scope: Scope,
    /// The slot `wallpapers`, `rotate_s` and `default` belong to.
    pub slot: Scope,
    /// The slot's list in rotation order; the first is shown when `rotate_s` is 0.
    pub wallpapers: Vec<Wallpaper>,
    /// 0 (no rotation) or 60–604800 seconds.
    pub rotate_s: u32,
    /// The slot has never been written: the list is the theme's `default-wallpaper`.
    pub default: bool,
    /// The six built-in pictures, always, in `wallpapers.json` order.
    pub starters: Vec<Wallpaper>,
}

/// A square in the picture's displayed pixels (EXIF orientation applied).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crop {
    /// Left.
    pub x: u32,
    /// Top.
    pub y: u32,
    /// Side.
    pub size: u32,
}

/// Params of `imaging.get`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImagingGetParams {
    /// Read this slot without switching anything (default: the active one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Params of `imaging.inspect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectParams {
    /// Absolute path of a PNG or JPEG.
    pub path: String,
}

/// A PNG preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// The PNG, base64 without line breaks.
    pub png_base64: String,
}

/// Result of `imaging.inspect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectResult {
    /// Displayed width.
    pub w: u32,
    /// Displayed height.
    pub h: u32,
    /// `png` | `jpeg`.
    pub format: String,
    /// Longer side `min(448, the picture's)`.
    pub preview: Preview,
}

/// Params of `imaging.add`: `path` (with an optional `crop`) or `starter`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AddParams {
    /// Absolute path of a PNG or JPEG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The square to use (default: the centred one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    /// A starter's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter: Option<String>,
    /// Make this scope active (theme and wallpapers), then edit its slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    /// Edit this slot without switching the scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Result of `imaging.add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddResult {
    /// The added (or already listed) wallpaper's id.
    pub id: String,
    /// The slot afterwards.
    pub state: Wallpapers,
}

/// Params of `imaging.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RemoveParams {
    /// The wallpaper.
    pub id: String,
    /// Make this scope active, then edit its slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    /// Edit this slot without switching the scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Params of `imaging.set` (at least one of `wallpapers`, `rotate_s`, `scope`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SetParams {
    /// The new list (rotation order; `[]` = no wallpaper).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpapers: Option<Vec<String>>,
    /// 0 or 60–604800 seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate_s: Option<u32>,
    /// Make this scope active (alone: switch only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    /// Edit this slot without switching the scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Scope>,
}

/// Params of `imaging.image`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImageParams {
    /// The wallpaper.
    pub id: String,
    /// 16–480 (default 128).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
}

/// Result of `imaging.image`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageResult {
    /// Width (`size`).
    pub w: u32,
    /// Height (`size`).
    pub h: u32,
    /// The PNG, base64 without line breaks.
    pub png_base64: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_is_written_only_when_true() {
        let w = Wallpaper {
            id: "contour".into(),
            name: "Contour".into(),
            starter: true,
            sha256: "ab".repeat(32),
            missing: false,
        };
        let v = serde_json::to_value(&w).unwrap();
        assert!(v.get("missing").is_none());
        let back: Wallpaper = serde_json::from_value(v).unwrap();
        assert_eq!(back, w);
        let gone = Wallpaper { missing: true, ..w };
        assert_eq!(serde_json::to_value(&gone).unwrap()["missing"], json!(true));
    }

    #[test]
    fn the_contracts_examples_parse() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/imaging/fixtures");
        let read = |n: &str| -> serde_json::Value {
            serde_json::from_str(&std::fs::read_to_string(root.join(n)).unwrap()).unwrap()
        };
        let w: Wallpapers = serde_json::from_value(read("ipc_imaging_get.json")["result"].clone()).unwrap();
        assert_eq!((w.scope, w.slot, w.rotate_s, w.starters.len()), (Scope::Global, Scope::Global, 3600, 6));
        let a: AddResult = serde_json::from_value(read("ipc_imaging_add.json")["result"].clone()).unwrap();
        assert_eq!(a.state.wallpapers.last().unwrap().id, a.id);
        let p: AddParams = serde_json::from_value(read("ipc_imaging_add.json")["params"].clone()).unwrap();
        assert_eq!(p.crop, Some(Crop { x: 504, y: 0, size: 3024 }));
        let i: InspectResult = serde_json::from_value(read("ipc_imaging_inspect.json")["result"].clone()).unwrap();
        assert_eq!((i.w, i.h, i.preview.w, i.preview.h), (4032, 3024, 448, 336));
        let s: SetParams = serde_json::from_value(read("ipc_imaging_set_slot.json")["params"].clone()).unwrap();
        assert_eq!(s.slot, Some(Scope::Global));
        let r: ImageResult = serde_json::from_value(read("ipc_imaging_image.json")["result"].clone()).unwrap();
        assert_eq!((r.w, r.h), (128, 128));
        let n: Wallpapers = serde_json::from_value(read("ipc_imaging_notification.json")).unwrap();
        assert_eq!(n.rotate_s, 600);
    }
}
