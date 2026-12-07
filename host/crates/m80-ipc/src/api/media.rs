//! `media.*` and the `media` topic: now playing on the keyboard's Home (`host/docs/ipc/media.md`,
//! contract `docs/contracts/media/ipc.md`). The media on/off is not here: it is `home.set
//! {"media"}`; `media.get` reports it.

use serde::{Deserialize, Serialize};

/// Method names.
pub mod method {
    /// The media state: on/off, capability, form, what plays, what the keyboard shows.
    pub const MEDIA_GET: &str = "media.get";
    /// One transport command, the same path as a press on the keyboard.
    pub const MEDIA_COMMAND: &str = "media.command";
    /// The current track's processed cover or background as a PNG.
    pub const MEDIA_ARTWORK: &str = "media.artwork";
}

/// Notification method names.
pub mod notify {
    /// The whole [`super::Media`], on subscribe and whenever a member changes. Topic `media`.
    pub const MEDIA: &str = "media";
}

/// Notification topics (`subscribe`).
pub const TOPICS: &[&str] = &["media"];

/// `-32602` `data.reason` codes of `media.command` and `media.artwork`.
pub mod reason {
    /// Nothing plays (or an excluded app does).
    pub const NOTHING_PLAYING: &str = "nothing_playing";
    /// Media is off for this computer.
    pub const OFF: &str = "off";
    /// The command is not in `now.can`, or the player has that button disabled.
    pub const NOT_SUPPORTED: &str = "not_supported";
    /// The player refused the command.
    pub const REFUSED: &str = "refused";
    /// No processed artwork for the current track (`media.artwork`).
    pub const NO_ARTWORK: &str = "no_artwork";
}

/// Result of `media.get`, params of the `media` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Media {
    /// `[home] media` for this computer: while false nothing is read.
    pub enabled: bool,
    /// What the source can deliver now.
    pub capability: Capability,
    /// The form the service chooses now: `full` | `no_artwork` | `transport` | `absent`.
    pub form: String,
    /// The reason of `form` when it is not `full` (`off`, `locked`, `unavailable`,
    /// `nothing_playing`, `excluded`, `presence_only`, `artwork_off`, `no_artwork`,
    /// `artwork_pending`, `artwork_failed`); null with `full`.
    pub why: Option<String>,
    /// The session as read, before the form is applied; null when nothing plays or media is off.
    pub now: Option<NowPlaying>,
    /// The last STATE the keyboard accepted in this session; null while not linked or when the
    /// device lacks `media`.
    pub device: Option<Device>,
}

/// What the source can deliver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    /// `full` | `transport` | `unavailable` | `unknown` (the source has not run in this service run).
    pub level: String,
    /// `helper_denied`, `helper_failed`, `helper_off` (with `transport`); `no_media_remote`,
    /// `gsmtc_failed`, `not_supported`, `source_none` (with `unavailable`); `off` (with
    /// `unknown`); null with `full`.
    pub reason: Option<String>,
    /// For people (English, one line); do not parse it.
    pub message: Option<String>,
    /// `macos` | `windows` | `fake` | `none`: which source kind runs.
    pub source: String,
}

/// The session as read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NowPlaying {
    /// Bundle id (macOS) or AppUserModelID (Windows).
    pub app_id: Option<String>,
    /// The app's name (README "Source label and app name").
    pub app: Option<String>,
    /// The upper-case source label.
    pub source: Option<String>,
    /// Title.
    pub title: Option<String>,
    /// Artist.
    pub artist: Option<String>,
    /// Album.
    pub album: Option<String>,
    /// Playing (true), paused (false) or unknown (null).
    pub playing: Option<bool>,
    /// The track's length (null: no position, e.g. a live stream).
    pub duration_ms: Option<u64>,
    /// The position at `at_ms`.
    pub position_ms: Option<u64>,
    /// Service wall-clock time (Unix ms) at which `position_ms` was true.
    pub at_ms: Option<u64>,
    /// Playback speed (1.0 normal, 0 paused).
    pub rate: Option<f64>,
    /// The hashes of the two processed files, when they exist.
    pub artwork: Option<ArtworkHashes>,
    /// The commands the player honours now (`previous`, `play_pause`, `next`, in that order);
    /// absent when the source cannot tell (all three enabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can: Option<Vec<String>>,
}

/// The processed artwork files (64 lowercase hex digits each).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtworkHashes {
    /// SHA-256 of the 84 x 84 cover file.
    pub cover: String,
    /// SHA-256 of the 480 x 480 background file.
    pub background: String,
}

/// The last STATE the keyboard accepted in this session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Its form.
    pub form: String,
    /// Its track (0 for `absent`).
    pub track: u32,
}

/// Params of `media.command`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandParams {
    /// `previous` | `play_pause` | `next`.
    pub cmd: String,
}

/// Params of `media.artwork`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtworkParams {
    /// `cover` | `background`.
    pub kind: String,
    /// The PNG's side, 16–480 (default: the image's own size).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
}

/// Result of `media.artwork`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtworkResult {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// The PNG, standard base64.
    pub png_base64: String,
}
