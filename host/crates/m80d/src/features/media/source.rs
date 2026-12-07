//! The now-playing source seam (`docs/contracts/media/README.md` "Sources"): what a source reports
//! ([`SourceEvent`]: a session [`NowPlaying`] or none, and its [`Capability`]) and the commands it
//! takes ([`Command`]). One implementation per OS (`macos`, `windows`), the file-driven `fake`, and
//! tests' own (injected as `Box<dyn MediaSource>` through `ServiceOptions::extensions`).

use std::sync::Arc;

use m80_proto::chan::media::Cmd;

/// What the keyboard can show of one session; every field the system may not give is optional.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    /// Bundle id (macOS) or AppUserModelID (Windows).
    pub app_id: Option<String>,
    /// Playing (true), paused (false), unknown (None).
    pub playing: Option<bool>,
    /// Title.
    pub title: Option<String>,
    /// Artist.
    pub artist: Option<String>,
    /// Album.
    pub album: Option<String>,
    /// Only with a duration above 0.
    pub timeline: Option<Timeline>,
    /// The artwork as the system gave it.
    pub artwork: Option<Artwork>,
    /// false: only "something plays in <app>" is known (presence).
    pub metadata: bool,
    /// The commands the player honours now; None: the source cannot tell (all enabled).
    pub can: Option<Can>,
}

impl NowPlaying {
    /// "Something plays in `app_id`": presence only (macOS tier 2).
    pub fn presence(app_id: impl Into<String>) -> NowPlaying {
        NowPlaying {
            app_id: Some(app_id.into()),
            playing: None,
            title: None,
            artist: None,
            album: None,
            timeline: None,
            artwork: None,
            metadata: false,
            can: None,
        }
    }
}

/// Which transport commands the player honours now (decision M13). Sent as STATE / `media.get`
/// `can`: the names of the true fields in the order previous, play_pause, next; `None` sends no
/// `can`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Can {
    /// Previous track.
    pub previous: bool,
    /// Play or pause.
    pub play_pause: bool,
    /// Next track.
    pub next: bool,
}

impl Can {
    /// Whether `cmd` is honoured.
    pub fn allows(&self, cmd: Command) -> bool {
        match cmd {
            Command::Previous => self.previous,
            Command::PlayPause => self.play_pause,
            Command::Next => self.next,
        }
    }

    /// The names of the honoured commands, in the order previous, play_pause, next.
    pub fn names(&self) -> Vec<String> {
        m80_proto::chan::media::can_names(|c| self.allows(Command::from(c)))
    }

    /// From names (unknown ones ignored).
    pub fn from_names<S: AsRef<str>>(names: &[S]) -> Can {
        let has = |n: &str| names.iter().any(|x| x.as_ref() == n);
        Can {
            previous: has("previous"),
            play_pause: has("play_pause"),
            next: has("next"),
        }
    }
}

/// A track's position: `position_ms` was true at `at_unix_ms` and advances at `rate`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timeline {
    /// The track's length (above 0).
    pub duration_ms: u64,
    /// The position at `at_unix_ms`.
    pub position_ms: u64,
    /// Unix ms.
    pub at_unix_ms: u64,
    /// Playback speed (1.0 normal, 0 paused).
    pub rate: f64,
}

impl Timeline {
    /// The position extrapolated to `unix_ms` (clamped to the track).
    pub fn position_at(&self, unix_ms: u64) -> u64 {
        let dt = unix_ms as f64 - self.at_unix_ms as f64;
        let p = self.position_ms as f64 + dt * self.rate.max(0.0);
        (p.max(0.0) as u64).min(self.duration_ms)
    }
}

/// Artwork exactly as the system gave it; `id` changes when the picture changes.
#[derive(Clone, PartialEq, Eq)]
pub struct Artwork {
    /// Identifies the picture (the system's id, or the bytes' SHA-256).
    pub id: String,
    /// MIME type, if given.
    pub mime: Option<String>,
    /// The bytes (JPEG, PNG, ...).
    pub bytes: Arc<[u8]>,
}

impl std::fmt::Debug for Artwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Artwork({:?}, {:?}, {} bytes)",
            self.id,
            self.mime,
            self.bytes.len()
        )
    }
}

/// What the source can deliver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    /// Level.
    pub level: Level,
    /// Reason code (`ipc.md` "capability").
    pub reason: Option<&'static str>,
    /// For people.
    pub message: Option<String>,
}

impl Capability {
    /// `full`, no reason.
    pub fn full() -> Capability {
        Capability {
            level: Level::Full,
            reason: None,
            message: None,
        }
    }

    /// `transport` for `reason`, with its standard message.
    pub fn transport(reason: &'static str) -> Capability {
        Capability {
            level: Level::Transport,
            reason: Some(reason),
            message: Some(message_for(reason).into()),
        }
    }

    /// `unavailable` for `reason`, with its standard message.
    pub fn unavailable(reason: &'static str) -> Capability {
        Capability {
            level: Level::Unavailable,
            reason: Some(reason),
            message: Some(message_for(reason).into()),
        }
    }
}

/// Capability level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Everything the system gives.
    Full,
    /// Presence and commands only.
    Transport,
    /// Nothing.
    Unavailable,
}

impl Level {
    /// The IPC text.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Full => "full",
            Level::Transport => "transport",
            Level::Unavailable => "unavailable",
        }
    }
}

/// Capability reason codes (`ipc.md` "capability").
pub mod reason {
    /// macOS refused the read helper.
    pub const HELPER_DENIED: &str = "helper_denied";
    /// The read helper could not start or kept failing.
    pub const HELPER_FAILED: &str = "helper_failed";
    /// `[media] helper = "off"`.
    pub const HELPER_OFF: &str = "helper_off";
    /// MediaRemote (or its command symbol) is missing.
    pub const NO_MEDIA_REMOTE: &str = "no_media_remote";
    /// Windows' `RequestAsync` failed.
    pub const GSMTC_FAILED: &str = "gsmtc_failed";
    /// No source for this system.
    pub const NOT_SUPPORTED: &str = "not_supported";
    /// `[media] source = "none"`.
    pub const SOURCE_NONE: &str = "source_none";
    /// Media is off and the source has not run in this service run.
    pub const OFF: &str = "off";
}

/// The standard one-line message of a capability reason.
pub fn message_for(reason: &str) -> &'static str {
    match reason {
        reason::HELPER_DENIED => {
            "macOS refused the now-playing reader; only the app and the buttons work"
        }
        reason::HELPER_FAILED => {
            "The now-playing reader could not start; only the app and the buttons work"
        }
        reason::HELPER_OFF => "The now-playing reader is turned off; only the app and the buttons work",
        reason::NO_MEDIA_REMOTE => "macOS's media controls are missing on this Mac",
        reason::GSMTC_FAILED => "Windows' media controls did not answer",
        reason::NOT_SUPPORTED => "Now playing is not available on this system",
        reason::SOURCE_NONE => "Now playing is turned off in the configuration",
        reason::OFF => "Media is off on this computer",
        _ => "Now playing is limited on this computer",
    }
}

/// What a source reports.
#[derive(Debug, Clone, PartialEq)]
pub enum SourceEvent {
    /// The session now (None: nothing plays).
    Changed(Option<NowPlaying>),
    /// What the source can deliver now.
    Capability(Capability),
}

/// A transport command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Previous track.
    Previous,
    /// Toggle play / pause.
    PlayPause,
    /// Next track.
    Next,
}

impl From<Cmd> for Command {
    fn from(c: Cmd) -> Command {
        match c {
            Cmd::Previous => Command::Previous,
            Cmd::PlayPause => Command::PlayPause,
            Cmd::Next => Command::Next,
        }
    }
}

impl From<Command> for Cmd {
    fn from(c: Command) -> Cmd {
        match c {
            Command::Previous => Cmd::Previous,
            Command::PlayPause => Cmd::PlayPause,
            Command::Next => Cmd::Next,
        }
    }
}

impl Command {
    /// The wire / IPC name.
    pub fn as_str(self) -> &'static str {
        Cmd::from(self).as_str()
    }
}

/// Why a command was not done.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// No app owns now playing.
    #[error("nothing playing")]
    NoSession,
    /// The player or the system cannot do it.
    #[error("not supported")]
    Unsupported,
    /// The system did not answer.
    #[error("no reply")]
    Timeout,
    /// The player refused.
    #[error("refused: {0}")]
    Refused(String),
}

/// A now-playing source.
pub trait MediaSource: Send + Sync + 'static {
    /// Starts the source's own thread(s) and returns at once; every change goes to `events`.
    fn start(
        &self,
        events: tokio::sync::mpsc::UnboundedSender<SourceEvent>,
    ) -> Result<(), SourceError>;
    /// Stops its threads and child processes; idempotent; `start` may follow.
    fn stop(&self);
    /// One transport command; may block up to 2 s (called through spawn_blocking).
    fn send(&self, cmd: Command) -> Result<(), SourceError>;
}

/// No source (`[media] source = "none"`, or a system without one): reports `unavailable` with
/// `reason` and refuses every command.
#[derive(Debug)]
pub struct NoSource {
    /// The capability reason (`source_none`, `not_supported`).
    pub reason: &'static str,
}

impl MediaSource for NoSource {
    fn start(
        &self,
        events: tokio::sync::mpsc::UnboundedSender<SourceEvent>,
    ) -> Result<(), SourceError> {
        let _ = events.send(SourceEvent::Capability(Capability::unavailable(self.reason)));
        let _ = events.send(SourceEvent::Changed(None));
        Ok(())
    }

    fn stop(&self) {}

    fn send(&self, _cmd: Command) -> Result<(), SourceError> {
        Err(SourceError::Unsupported)
    }
}

/// Service wall clock, Unix ms.
pub fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_names_follow_the_contract_order() {
        let c = Can {
            previous: false,
            play_pause: true,
            next: false,
        };
        assert_eq!(c.names(), ["play_pause"]);
        let all = Can {
            previous: true,
            play_pause: true,
            next: true,
        };
        assert_eq!(all.names(), ["previous", "play_pause", "next"]);
        let none = Can {
            previous: false,
            play_pause: false,
            next: false,
        };
        assert!(none.names().is_empty());
        assert_eq!(Can::from_names(&["next", "previous", "rewind"]).names(), ["previous", "next"]);
    }

    #[test]
    fn timeline_extrapolates_and_clamps() {
        let t = Timeline {
            duration_ms: 10_000,
            position_ms: 1_000,
            at_unix_ms: 5_000,
            rate: 1.0,
        };
        assert_eq!(t.position_at(6_500), 2_500);
        assert_eq!(t.position_at(100_000), 10_000);
        assert_eq!(t.position_at(0), 0);
        let paused = Timeline { rate: 0.0, ..t };
        assert_eq!(paused.position_at(60_000), 1_000);
    }
}
