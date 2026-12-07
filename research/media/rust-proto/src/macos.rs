//! macOS source: three layers, each still useful when the one above it fails.
//!
//! 1. **Read helper** (tier `Full`): `/usr/bin/perl` hosts `np_helper.dylib`, which reads MediaRemote
//!    and streams JSON lines (event-driven; see `../mediaremote/np_helper.m`). Restarted with backoff
//!    when it exits.
//! 2. **Presence** (tier `PresenceAndTransport`): this process asks MediaRemote which app owns
//!    now-playing (allowed without any entitlement). Used when the helper cannot run or is denied.
//! 3. **Commands**: always sent from this process with `MRMediaRemoteSendCommand` (allowed without any
//!    entitlement), never through the helper.
//!
//! Denial detection: if the helper keeps reporting "none" while presence sees an app, Apple has closed
//! the helper route; the source stops the helper, drops to tier 2 and retries the helper rarely.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command as Proc, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use serde::Deserialize;

use crate::macos_sys as sys;
use crate::{
    unix_ms, Artwork, Command, Controls, MediaError, MediaEvent, MediaSource, NowPlaying,
    PlaybackState, Tier, Timeline,
};

/// Loads the helper dylib into perl and calls its entry point; the dylib path is `$ARGV[0]`.
const LOADER: &str = r#"use DynaLoader; my $l = DynaLoader::dl_load_file($ARGV[0], 0) or die DynaLoader::dl_error(); my $s = DynaLoader::dl_find_symbol($l, "m80np_xs") or die "m80np_xs missing"; &{DynaLoader::dl_install_xsub("main::m80np", $s)}();"#;

#[derive(Debug, Clone)]
pub struct HelperConfig {
    pub perl: PathBuf,
    pub dylib: PathBuf,
    /// Presence poll period while the helper is not delivering (tier 2) or reports "none".
    pub presence_every: Duration,
    /// "none" from the helper while presence sees an app for this long = helper denied.
    pub denial_after: Duration,
    /// While nothing plays, repeat that cross-check this often (an app starting playback while the
    /// helper is denied is caught at the latest after this long).
    pub idle_recheck: Duration,
    /// Retry the helper this often after a denial.
    pub retry_denied_every: Duration,
    pub backoff_max: Duration,
}

impl Default for HelperConfig {
    fn default() -> Self {
        Self {
            // $M80NP_HOST: prototype-only override of the helper host, used to simulate Apple denying it.
            perl: std::env::var_os("M80NP_HOST")
                .map(PathBuf::from)
                .unwrap_or_else(|| "/usr/bin/perl".into()),
            dylib: env!("M80NP_HELPER_DYLIB").into(),
            presence_every: Duration::from_secs(2),
            denial_after: Duration::from_secs(6),
            idle_recheck: Duration::from_secs(60),
            retry_denied_every: Duration::from_secs(600),
            backoff_max: Duration::from_secs(60),
        }
    }
}

#[derive(Debug)]
pub struct MacSource {
    cfg: HelperConfig,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl MacSource {
    pub fn new(cfg: HelperConfig) -> Self {
        Self {
            cfg,
            stop: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
        }
    }
}

impl Drop for MacSource {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl MediaSource for MacSource {
    fn start(&mut self, events: Sender<MediaEvent>) -> Result<(), MediaError> {
        let (cfg, stop, child) = (self.cfg.clone(), self.stop.clone(), self.child.clone());
        thread::Builder::new()
            .name("media-macos".into())
            .spawn(move || supervise(cfg, stop, child, events))
            .map_err(|e| MediaError::Os(e.to_string()))?;
        Ok(())
    }

    fn send(&self, cmd: Command) -> Result<(), MediaError> {
        let code = match cmd {
            Command::TogglePlayPause => sys::MR_TOGGLE,
            Command::Play => sys::MR_PLAY,
            Command::Pause => sys::MR_PAUSE,
            Command::Next => sys::MR_NEXT,
            Command::Previous => sys::MR_PREVIOUS,
        };
        match sys::send_command(code) {
            Some(true) => Ok(()),
            Some(false) => Err(MediaError::NoSession),
            None => Err(MediaError::Unsupported),
        }
    }
}

/// One helper line (protocol v1, see np_helper.m). Unknown fields are ignored.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    Hello {},
    None,
    State(Box<StateLine>),
    Error { error: String },
}

#[derive(Debug, Deserialize)]
struct StateLine {
    #[serde(default)]
    app: AppLine,
    playing: bool,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration_ms: Option<u64>,
    elapsed_ms: Option<u64>,
    rate: Option<f64>,
    at_unix_ms: Option<u64>,
    artwork: Option<ArtLine>,
    artwork_b64: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct AppLine {
    bundle_id: Option<String>,
    parent_bundle_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArtLine {
    id: Option<String>,
    mime: Option<String>,
    len: Option<u64>,
}

/// Turns helper lines into sessions, keeping artwork bytes across lines (they are sent once per id).
#[derive(Debug, Default)]
struct Translator {
    art: Option<Artwork>,
}

impl Translator {
    fn state(&mut self, s: StateLine) -> NowPlaying {
        if let (Some(meta), Some(b64)) = (&s.artwork, &s.artwork_b64) {
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                self.art = Some(Artwork {
                    id: meta.id.clone().unwrap_or_default(),
                    mime: meta.mime.clone(),
                    bytes: bytes.into(),
                });
            }
        }
        let artwork = match &s.artwork {
            Some(ArtLine {
                id: Some(id),
                len: Some(_),
                ..
            }) => self.art.clone().filter(|a| &a.id == id),
            _ => None, // announced but bytes not (yet) delivered: widget shows the placeholder
        };
        let timeline = match (s.duration_ms, s.elapsed_ms) {
            (Some(d), Some(p)) if d > 0 => Some(Timeline {
                duration_ms: d,
                position_ms: p.min(d),
                at_unix_ms: s.at_unix_ms.unwrap_or_else(|| unix_ms(SystemTime::now())),
                rate: s.rate.unwrap_or(if s.playing { 1.0 } else { 0.0 }),
            }),
            _ => None,
        };
        NowPlaying {
            // WebKit reports its GPU process; the parent app (Safari, a WKWebView app) is more useful.
            app_id: s.app.parent_bundle_id.or(s.app.bundle_id),
            state: if s.playing {
                PlaybackState::Playing
            } else {
                PlaybackState::Paused
            },
            title: s.title,
            artist: s.artist,
            album: s.album,
            timeline,
            artwork,
            controls: Controls::default(),
            metadata_available: true,
        }
    }
}

fn presence_session(app: String) -> NowPlaying {
    NowPlaying {
        app_id: Some(app),
        state: PlaybackState::Unknown,
        title: None,
        artist: None,
        album: None,
        timeline: None,
        artwork: None,
        controls: Controls::default(),
        metadata_available: false,
    }
}

fn spawn_helper(cfg: &HelperConfig) -> std::io::Result<Child> {
    Proc::new(&cfg.perl)
        .arg("-e")
        .arg(LOADER)
        .arg(&cfg.dylib)
        // The user's Perl environment must not inject code into the helper.
        .env_remove("PERL5OPT")
        .env_remove("PERL5LIB")
        .env_remove("PERLLIB")
        .stdin(Stdio::piped()) // held open; the helper exits on EOF
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

fn supervise(
    cfg: HelperConfig,
    stop: Arc<AtomicBool>,
    slot: Arc<Mutex<Option<Child>>>,
    tx: Sender<MediaEvent>,
) {
    let mut backoff = Duration::from_secs(1);
    let mut denied_until: Option<Instant> = None;
    let mut last_sent: Option<Option<NowPlaying>> = None;
    let mut emit = |np: Option<NowPlaying>, tx: &Sender<MediaEvent>| {
        if last_sent.as_ref() != Some(&np) {
            last_sent = Some(np.clone());
            let _ = tx.send(MediaEvent::Changed(np));
        }
    };
    while !stop.load(Ordering::SeqCst) {
        // Tier 2 while the helper is denied (or cannot start): presence + transport.
        if denied_until.is_some_and(|t| Instant::now() < t) {
            emit(sys::now_playing_bundle_id().map(presence_session), &tx);
            thread::sleep(cfg.presence_every);
            continue;
        }
        let mut child = match spawn_helper(&cfg) {
            Ok(c) => c,
            Err(_) => {
                let _ = tx.send(MediaEvent::Tier(Tier::PresenceAndTransport));
                denied_until = Some(Instant::now() + cfg.retry_denied_every);
                continue;
            }
        };
        let stdout = child.stdout.take().expect("piped");
        *slot.lock().unwrap() = Some(child);
        let started = Instant::now();
        let mut tr = Translator::default();
        // When to cross-check a "none" from the helper against presence (None: helper delivering).
        let mut check_at: Option<Instant> = None;
        let mut delivered = false;
        let (ltx, lrx) = std::sync::mpsc::channel::<String>();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if ltx.send(line).is_err() {
                    break;
                }
            }
        });
        let _ = tx.send(MediaEvent::Tier(Tier::Full));
        loop {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            // Block while the helper is healthy (zero wake-ups); a timeout is needed only to
            // cross-check a "none" against presence. Shutdown kills the helper, which ends recv.
            let next = match check_at {
                Some(t) => lrx.recv_timeout(t.saturating_duration_since(Instant::now())),
                None => lrx
                    .recv()
                    .map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(line) => match serde_json::from_str::<Line>(&line) {
                    Ok(Line::State(s)) => {
                        check_at = None;
                        delivered = true;
                        emit(Some(tr.state(*s)), &tx);
                    }
                    Ok(Line::None) => {
                        check_at.get_or_insert_with(|| Instant::now() + cfg.denial_after);
                        emit(None, &tx);
                    }
                    Ok(Line::Hello {}) => {}
                    Ok(Line::Error { error }) => eprintln!("media helper: {error}"), // m80d: tracing::warn!
                    Err(_) => {} // unknown line type from a newer helper: ignored
                },
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break, // helper exited
            }
            // Cross-check "none" against presence: an app owns now-playing but the helper sees
            // nothing -> the helper's route is being denied.
            // Checked once soon after "none", then once a minute while nothing plays.
            if check_at.is_some_and(|t| Instant::now() >= t) {
                if let Some(app) = sys::now_playing_bundle_id() {
                    let _ = tx.send(MediaEvent::Tier(Tier::PresenceAndTransport));
                    emit(Some(presence_session(app)), &tx);
                    denied_until = Some(Instant::now() + cfg.retry_denied_every);
                    break;
                }
                check_at = Some(Instant::now() + cfg.idle_recheck);
            }
        }
        if let Some(mut c) = slot.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if denied_until.is_none() {
            // Crash or exit: presence meanwhile, then restart with backoff (reset after a good run).
            if delivered || started.elapsed() > Duration::from_secs(60) {
                backoff = Duration::from_secs(1);
            }
            let _ = tx.send(MediaEvent::Tier(Tier::PresenceAndTransport));
            emit(sys::now_playing_bundle_id().map(presence_session), &tx);
            thread::sleep(backoff);
            backoff = (backoff * 2).min(cfg.backoff_max);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_helper_lines_and_keeps_artwork_across_lines() {
        let mut tr = Translator::default();
        let a = r#"{"v":1,"type":"state","app":{"bundle_id":"testplayer","pid":5},"playing":true,"title":"T","duration_ms":180000,"elapsed_ms":1000,"rate":1,"at_unix_ms":5000,"artwork":{"id":"x","mime":"image/jpeg","len":3},"artwork_b64":"/9j/"}"#;
        let Line::State(s) = serde_json::from_str(a).unwrap() else {
            panic!()
        };
        let np = tr.state(*s);
        assert_eq!(np.artwork.as_ref().unwrap().bytes.len(), 3);
        assert_eq!(np.timeline.unwrap().position_at(6000), 2000);
        assert_eq!(NowPlaying::form(Some(&np)), crate::Form::Full);
        // Same artwork id, no bytes repeated: still has artwork. Paused: rate 0.
        let b = r#"{"v":1,"type":"state","app":{"bundle_id":"testplayer"},"playing":false,"title":"T","duration_ms":180000,"elapsed_ms":2000,"rate":0,"artwork":{"id":"x","len":3}}"#;
        let Line::State(s) = serde_json::from_str(b).unwrap() else {
            panic!()
        };
        let np = tr.state(*s);
        assert!(np.artwork.is_some());
        assert_eq!(np.state, PlaybackState::Paused);
        // New artwork announced, bytes not yet there: placeholder.
        let c = r#"{"v":1,"type":"state","app":{"bundle_id":"com.apple.WebKit.GPU","parent_bundle_id":"com.apple.Safari"},"playing":true,"title":"U","artwork":{"id":"y","mime":"image/tiff"}}"#;
        let Line::State(s) = serde_json::from_str(c).unwrap() else {
            panic!()
        };
        let np = tr.state(*s);
        assert!(np.artwork.is_none());
        assert_eq!(np.app_id.as_deref(), Some("com.apple.Safari"));
        assert_eq!(
            NowPlaying::form(Some(&np)),
            crate::Form::NoArtworkNoPosition
        );
        assert!(matches!(
            serde_json::from_str::<Line>(r#"{"v":1,"type":"none"}"#).unwrap(),
            Line::None
        ));
    }
}
