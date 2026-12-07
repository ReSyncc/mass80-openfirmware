//! The computer's sound as the sound feature sees it (`docs/contracts/sound/README.md` "Sources"):
//! the structure fixed by the contract so it is reviewable and tests can inject a source. Owner:
//! sound-host (the macOS, Windows, fake and none sources implement [`SoundSource`]).
//!
//! Below the contract's items: the capability reasons and their messages, the transport's IPC text,
//! [`apply_rules`] (the macOS rules for a request on a snapshot, which the fakes follow) and the none
//! source.

/// How the output reaches the person (IPC `Output.transport`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    BuiltIn,
    Usb,
    Bluetooth,
    Hdmi,
    DisplayPort,
    Airplay,
    Virtual,
    Aggregate,
    Other,
}

/// The default output device as read now.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub transport: Transport,
    /// 0.0..=1.0 as the system reports it; None = no level at all.
    pub volume: Option<f32>,
    pub volume_settable: bool,
    /// None = no mute control.
    pub muted: Option<bool>,
    pub mute_settable: bool,
}

/// The default input device as read now.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    pub name: String,
    pub muted: Option<bool>,
    pub mute_settable: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    /// None = no output device.
    pub output: Option<Output>,
    /// None = no input device.
    pub input: Option<Input>,
    /// Some app runs an input stream on any microphone (README "Microphone in use"); None = cannot tell.
    pub mic_in_use: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Full,
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    pub level: Level,
    pub reason: Option<&'static str>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SourceEvent {
    Changed(Snapshot),
    Capability(Capability),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// 0..=100; also unmutes the output when it has a settable mute (decision S6).
    Volume(u8),
    Mute(bool),
    MicMute(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("no output")]
    NoOutput,
    #[error("no volume control")]
    NoVolumeControl,
    #[error("no mute control")]
    NoMuteControl,
    #[error("no microphone")]
    NoMicrophone,
    #[error("refused: {0}")]
    Refused(String),
    #[error("not supported")]
    Unsupported,
}

pub trait SoundSource: Send + Sync + 'static {
    /// Starts observing (system listeners, no polling) and returns at once. Sends `Changed` with the first snapshot
    /// as soon as it is read, then after every change; a change is reported once, never repeated unchanged.
    fn start(&self, events: tokio::sync::mpsc::UnboundedSender<SourceEvent>) -> Result<(), SourceError>;
    /// Removes every listener and stops the source's thread; idempotent; `start` may follow.
    fn stop(&self);
    /// One read of the current devices, also while stopped. Blocks (called through spawn_blocking).
    fn read(&self) -> Result<Snapshot, SourceError>;
    /// Applies `req` to the current default device and returns the snapshot read back right after it. Blocks.
    fn apply(&self, req: Request) -> Result<Snapshot, SourceError>;
}

// ---------------------------------------------------------------------------------------------
// helpers (sound-host's own)

/// Capability reasons (`ipc.md` `Capability.reason`).
pub mod reason {
    /// No source for this system.
    pub const NOT_SUPPORTED: &str = "not_supported";
    /// None was given to this service (every test, every embedder but `main.rs`).
    pub const NO_SOURCE: &str = "no_source";
    /// `[sound] source = "none"`.
    pub const SOURCE_NONE: &str = "source_none";
    /// macOS: the system's audio service could not be read.
    pub const COREAUDIO_FAILED: &str = "coreaudio_failed";
    /// Windows: the system's audio service could not be read.
    pub const WASAPI_FAILED: &str = "wasapi_failed";

    /// Every reason, for parsing (the fake source's file).
    pub const ALL: [&str; 5] = [
        NOT_SUPPORTED,
        NO_SOURCE,
        SOURCE_NONE,
        COREAUDIO_FAILED,
        WASAPI_FAILED,
    ];
}

/// The people's line for a capability reason (`Capability.message`; English, one line).
pub fn message_for(r: &str) -> &'static str {
    match r {
        reason::NOT_SUPPORTED => "Sound controls are not available on this system",
        reason::NO_SOURCE => "No sound source was given to this service",
        reason::SOURCE_NONE => "Sound controls are turned off in the configuration ([sound] source = \"none\")",
        reason::COREAUDIO_FAILED | reason::WASAPI_FAILED => {
            "The system's audio service could not be read"
        }
        _ => "Sound controls are not available",
    }
}

impl Capability {
    /// A source runs.
    pub fn full() -> Capability {
        Capability {
            level: Level::Full,
            reason: None,
            message: None,
        }
    }

    /// No source, for `reason` (with its message).
    pub fn unavailable(reason: &'static str) -> Capability {
        Capability {
            level: Level::Unavailable,
            reason: Some(reason),
            message: Some(message_for(reason).to_string()),
        }
    }
}

impl Level {
    /// The IPC text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Full => "full",
            Level::Unavailable => "unavailable",
        }
    }
}

impl Transport {
    /// Every transport, in documentation order.
    pub const ALL: [Transport; 9] = [
        Transport::BuiltIn,
        Transport::Usb,
        Transport::Bluetooth,
        Transport::Hdmi,
        Transport::DisplayPort,
        Transport::Airplay,
        Transport::Virtual,
        Transport::Aggregate,
        Transport::Other,
    ];

    /// The IPC text (`built_in`, `usb`, ...).
    pub const fn as_str(self) -> &'static str {
        match self {
            Transport::BuiltIn => "built_in",
            Transport::Usb => "usb",
            Transport::Bluetooth => "bluetooth",
            Transport::Hdmi => "hdmi",
            Transport::DisplayPort => "display_port",
            Transport::Airplay => "airplay",
            Transport::Virtual => "virtual",
            Transport::Aggregate => "aggregate",
            Transport::Other => "other",
        }
    }

    /// Parses the IPC text; anything else is `other`.
    pub fn parse(s: &str) -> Transport {
        Transport::ALL
            .into_iter()
            .find(|t| t.as_str() == s)
            .unwrap_or(Transport::Other)
    }
}

impl Request {
    /// The name the fake source records (`volume`, `mute`, `mic_mute`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Request::Volume(_) => "volume",
            Request::Mute(_) => "mute",
            Request::MicMute(_) => "mic_mute",
        }
    }
}

/// The level scalar a percentage is written as (README "Levels"): `p / 100` as an f32.
pub fn scalar(percent: u8) -> f32 {
    f32::from(percent.min(100)) / 100.0
}

/// The macOS rules for `req` on `s` (README "macOS" apply): the settable flags decide, `Volume`
/// unmutes a muted output whose mute is settable, a missing device is `NoOutput` / `NoMicrophone`.
/// Returns the snapshot after the change (the fakes' in-memory apply; the macOS source plans its
/// writes with the same checks).
pub fn apply_rules(s: &Snapshot, req: Request) -> Result<Snapshot, SourceError> {
    let mut s = s.clone();
    match req {
        Request::Volume(p) => {
            let o = s.output.as_mut().ok_or(SourceError::NoOutput)?;
            if o.volume.is_none() || !o.volume_settable {
                return Err(SourceError::NoVolumeControl);
            }
            o.volume = Some(scalar(p));
            if o.muted == Some(true) && o.mute_settable {
                o.muted = Some(false);
            }
        }
        Request::Mute(m) => {
            let o = s.output.as_mut().ok_or(SourceError::NoOutput)?;
            if o.muted.is_none() || !o.mute_settable {
                return Err(SourceError::NoMuteControl);
            }
            o.muted = Some(m);
        }
        Request::MicMute(m) => {
            let i = s.input.as_mut().ok_or(SourceError::NoMicrophone)?;
            if i.muted.is_none() || !i.mute_settable {
                return Err(SourceError::NoMuteControl);
            }
            i.muted = Some(m);
        }
    }
    Ok(s)
}

/// The none source: capability unavailable with its reason; nothing to read or set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoneSource(pub &'static str);

impl SoundSource for NoneSource {
    fn start(&self, events: tokio::sync::mpsc::UnboundedSender<SourceEvent>) -> Result<(), SourceError> {
        let _ = events.send(SourceEvent::Capability(Capability::unavailable(self.0)));
        Ok(())
    }

    fn stop(&self) {}

    fn read(&self) -> Result<Snapshot, SourceError> {
        Err(SourceError::Unsupported)
    }

    fn apply(&self, _req: Request) -> Result<Snapshot, SourceError> {
        Err(SourceError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speakers() -> Snapshot {
        Snapshot {
            output: Some(Output {
                name: "Speakers".into(),
                transport: Transport::BuiltIn,
                volume: Some(0.5),
                volume_settable: true,
                muted: Some(true),
                mute_settable: true,
            }),
            input: Some(Input {
                name: "Microphone".into(),
                muted: Some(false),
                mute_settable: true,
            }),
            mic_in_use: Some(false),
        }
    }

    #[test]
    fn volume_unmutes_only_a_settable_muted_output() {
        let s = apply_rules(&speakers(), Request::Volume(35)).unwrap();
        let o = s.output.unwrap();
        assert_eq!((o.volume, o.muted), (Some(0.35), Some(false)));
        let mut fixed = speakers();
        fixed.output.as_mut().unwrap().mute_settable = false;
        let o = apply_rules(&fixed, Request::Volume(35)).unwrap().output.unwrap();
        assert_eq!(o.muted, Some(true), "a mute that cannot be set stays");
    }

    #[test]
    fn missing_controls_and_devices_are_their_errors() {
        let mut s = speakers();
        s.output.as_mut().unwrap().volume_settable = false;
        assert_eq!(apply_rules(&s, Request::Volume(1)), Err(SourceError::NoVolumeControl));
        s.output.as_mut().unwrap().muted = None;
        assert_eq!(apply_rules(&s, Request::Mute(true)), Err(SourceError::NoMuteControl));
        s.output = None;
        assert_eq!(apply_rules(&s, Request::Volume(1)), Err(SourceError::NoOutput));
        assert_eq!(apply_rules(&s, Request::Mute(true)), Err(SourceError::NoOutput));
        s.input.as_mut().unwrap().mute_settable = false;
        assert_eq!(apply_rules(&s, Request::MicMute(true)), Err(SourceError::NoMuteControl));
        s.input = None;
        assert_eq!(apply_rules(&s, Request::MicMute(true)), Err(SourceError::NoMicrophone));
        let s = apply_rules(&speakers(), Request::MicMute(true)).unwrap();
        assert_eq!(s.input.unwrap().muted, Some(true));
    }

    #[test]
    fn transports_round_trip_their_text() {
        for t in Transport::ALL {
            assert_eq!(Transport::parse(t.as_str()), t);
            assert_eq!(serde_json::to_value(t).unwrap(), t.as_str());
        }
        assert_eq!(Transport::parse("thunderbolt"), Transport::Other);
    }

    #[test]
    fn the_none_source_is_unavailable_and_sets_nothing() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let s = NoneSource(reason::NOT_SUPPORTED);
        s.start(tx).unwrap();
        assert_eq!(
            rx.try_recv().unwrap(),
            SourceEvent::Capability(Capability::unavailable("not_supported"))
        );
        assert_eq!(s.read(), Err(SourceError::Unsupported));
        assert_eq!(s.apply(Request::Mute(true)), Err(SourceError::Unsupported));
        s.stop();
    }
}
