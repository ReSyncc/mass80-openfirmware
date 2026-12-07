//! Feasibility prototype of an m80d `media` feature (see docs/research/media-now-playing.md).
//!
//! * [`NowPlaying`]: what the keyboard's media widget needs, normalised across OSes. Every field the OS
//!   may not supply is optional; [`NowPlaying::form`] maps what is present to the widget's degraded
//!   forms (`design/components/keyboard/media-widget.md`).
//! * [`MediaSource`]: the seam. One implementation per OS (`macos::MacSource`, `windows::WinSource`);
//!   both push [`MediaEvent`]s into a channel and accept [`Command`]s. The prototype uses std threads
//!   and `mpsc`; inside m80d the same shape maps to a sensor thread feeding a `tokio::sync::watch`.
//! * [`Timeline`]: position as (position at an instant, rate), never a ticking counter: neither OS
//!   sends periodic position updates, and the keyboard advances the elapsed time itself.

use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos_sys;
#[cfg(windows)]
pub mod windows;

/// Playing state as the widget shows it ("play" glyph for paused and unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Playing,
    Paused,
    Unknown,
}

/// Track position: `position_ms` was true at `at_unix_ms`; it advances at `rate` (0 when paused).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timeline {
    pub duration_ms: u64,
    pub position_ms: u64,
    pub at_unix_ms: u64,
    pub rate: f64,
}

impl Timeline {
    /// Position now, extrapolated and clamped to the track. Both OSes report position only when it
    /// changes discontinuously (play, pause, seek, track change; Windows apps "about every 5 s").
    pub fn position_at(&self, now_unix_ms: u64) -> u64 {
        let dt = now_unix_ms.saturating_sub(self.at_unix_ms) as f64;
        let p = self.position_ms as f64 + dt * self.rate.max(0.0);
        (p as u64).min(self.duration_ms)
    }
}

/// Cover art exactly as the OS gave it (JPEG/PNG/TIFF/...); m80d's image pipeline decodes, scales,
/// blurs and dithers it. `id` changes when the picture changes, so it is fetched/forwarded once.
#[derive(Clone, PartialEq, Eq)]
pub struct Artwork {
    pub id: String,
    pub mime: Option<String>,
    pub bytes: Arc<[u8]>,
}

impl std::fmt::Debug for Artwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Artwork({}, {:?}, {} bytes)",
            self.id,
            self.mime,
            self.bytes.len()
        )
    }
}

/// Which transport buttons do something. macOS does not say per app (all `true` there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controls {
    pub play_pause: bool,
    pub next: bool,
    pub previous: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            play_pause: true,
            next: true,
            previous: true,
        }
    }
}

/// One now-playing session.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    /// Bundle id (macOS) or AppUserModelID (Windows) of the player.
    pub app_id: Option<String>,
    pub state: PlaybackState,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub timeline: Option<Timeline>,
    pub artwork: Option<Artwork>,
    pub controls: Controls,
    /// False when only "something is playing in <app>" is known (macOS without the read helper).
    pub metadata_available: bool,
}

/// The widget's forms, `design/components/keyboard/media-widget.md` "States".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Full,
    NoArtwork,
    NoPosition,
    NoArtworkNoPosition,
    TransportOnly,
    Absent,
}

impl NowPlaying {
    pub fn form(np: Option<&NowPlaying>) -> Form {
        let Some(np) = np else { return Form::Absent };
        if !np.metadata_available || np.title.is_none() {
            return Form::TransportOnly;
        }
        let pos = np.timeline.is_some_and(|t| t.duration_ms > 0);
        match (np.artwork.is_some(), pos) {
            (true, true) => Form::Full,
            (false, true) => Form::NoArtwork,
            (true, false) => Form::NoPosition,
            (false, false) => Form::NoArtworkNoPosition,
        }
    }

    /// Short uppercase source label for the widget ("MUSIC", "CHROME"); a UI concern, but app ids
    /// are what both OSes give, so the mapping lives next to them.
    pub fn source_label(&self) -> Option<String> {
        let id = self.app_id.as_deref()?;
        let known = [
            ("com.apple.Music", "MUSIC"),
            ("com.apple.podcasts", "PODCASTS"),
            ("com.apple.TV", "TV"),
            ("com.spotify.client", "SPOTIFY"),
            ("com.google.Chrome", "CHROME"),
            ("com.apple.Safari", "SAFARI"),
            ("com.apple.WebKit.GPU", "SAFARI"),
            ("org.mozilla.firefox", "FIREFOX"),
            ("com.brave.Browser", "BRAVE"),
            ("Spotify.exe", "SPOTIFY"),
            ("Chrome", "CHROME"),
            ("MSEdge", "EDGE"),
            ("AppleInc.AppleMusicWin", "MUSIC"),
        ];
        if let Some((_, l)) = known.iter().find(|(k, _)| id.contains(k)) {
            return Some((*l).to_owned());
        }
        let last = id.rsplit(['.', '\\', '!']).next().unwrap_or(id);
        Some(last.trim_end_matches(".exe").to_uppercase())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    TogglePlayPause,
    Play,
    Pause,
    Next,
    Previous,
}

/// How much a source can deliver right now (it can change at run time, e.g. when the macOS helper
/// stops working and the source drops to presence + transport).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Metadata, state, position, artwork where the app supplies it, transport.
    Full,
    /// Which app is playing + transport; no metadata (macOS without a working read helper).
    PresenceAndTransport,
    /// Nothing usable: the widget is absent.
    None,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // a few events per track change; boxing buys nothing
pub enum MediaEvent {
    /// The current session (or none) changed in any visible way.
    Changed(Option<NowPlaying>),
    /// The source's capability changed (logged by m80d; affects which form the widget can reach).
    Tier(Tier),
}

#[derive(Debug)]
pub enum MediaError {
    NoSession,
    Unsupported,
    Os(String),
}

/// The per-OS seam. `start` spawns the source's own thread(s) and returns immediately.
pub trait MediaSource: Send {
    fn start(&mut self, events: Sender<MediaEvent>) -> Result<(), MediaError>;
    fn send(&self, cmd: Command) -> Result<(), MediaError>;
}

/// The platform's default source.
pub fn default_source() -> Option<Box<dyn MediaSource>> {
    #[cfg(target_os = "macos")]
    return Some(Box::new(macos::MacSource::new(
        macos::HelperConfig::default(),
    )));
    #[cfg(windows)]
    return Some(Box::new(windows::WinSource::new()));
    #[allow(unreachable_code)]
    None
}

pub fn unix_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn np() -> NowPlaying {
        NowPlaying {
            app_id: Some("com.apple.Music".into()),
            state: PlaybackState::Playing,
            title: Some("t".into()),
            artist: None,
            album: None,
            timeline: Some(Timeline {
                duration_ms: 180_000,
                position_ms: 10_000,
                at_unix_ms: 1_000,
                rate: 1.0,
            }),
            artwork: Some(Artwork {
                id: "a".into(),
                mime: None,
                bytes: Arc::from(&b"x"[..]),
            }),
            controls: Controls::default(),
            metadata_available: true,
        }
    }

    #[test]
    fn forms_follow_the_design_table() {
        let mut n = np();
        assert_eq!(NowPlaying::form(Some(&n)), Form::Full);
        n.artwork = None;
        assert_eq!(NowPlaying::form(Some(&n)), Form::NoArtwork);
        n.timeline = None;
        assert_eq!(NowPlaying::form(Some(&n)), Form::NoArtworkNoPosition);
        n.artwork = np().artwork;
        assert_eq!(NowPlaying::form(Some(&n)), Form::NoPosition);
        n.metadata_available = false;
        assert_eq!(NowPlaying::form(Some(&n)), Form::TransportOnly);
        assert_eq!(NowPlaying::form(None), Form::Absent);
    }

    #[test]
    fn position_extrapolates_and_clamps() {
        let t = np().timeline.unwrap();
        assert_eq!(t.position_at(1_000), 10_000);
        assert_eq!(t.position_at(6_000), 15_000);
        assert_eq!(t.position_at(10_000_000), 180_000);
        let paused = Timeline { rate: 0.0, ..t };
        assert_eq!(paused.position_at(60_000), 10_000);
    }

    #[test]
    fn source_labels() {
        assert_eq!(np().source_label().as_deref(), Some("MUSIC"));
        let mut n = np();
        n.app_id = Some("org.videolan.vlc".into());
        assert_eq!(n.source_label().as_deref(), Some("VLC"));
        n.app_id = Some("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic".into());
        assert_eq!(n.source_label().as_deref(), Some("ZUNEMUSIC"));
    }
}
