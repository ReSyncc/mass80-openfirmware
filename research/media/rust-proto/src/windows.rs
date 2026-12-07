//! Windows source: the public WinRT API `Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager`
//! (GSMTC; Windows 10 1809+), from an unpackaged per-user process. No `unsafe`; no privileges.
//!
//! * Session: the manager's *current* session (the one the media keys control). Its
//!   `SourceAppUserModelId` is the app id.
//! * Metadata: `TryGetMediaPropertiesAsync` (title, artist, album, thumbnail stream).
//! * State + controls: `GetPlaybackInfo` (status, which buttons are enabled, rate).
//! * Position: `GetTimelineProperties` (start/end/position as of `LastUpdatedTime`): apps update it
//!   on state changes and "about every 5 s" at best, so it is extrapolated, never trusted as live.
//! * Events: manager `CurrentSessionChanged` / `SessionsChanged`, session `MediaPropertiesChanged` /
//!   `PlaybackInfoChanged` / `TimelinePropertiesChanged`. Field reports say they can stop firing, so a
//!   slow re-read (2 s) runs as a safety net; changes are deduplicated before they leave the source.
//! * Artwork: the thumbnail stream is read once per track (and once more 500 ms after a track change,
//!   since apps often attach it after the title), and passed on as the bytes the app gave.
//!
//! Compile status: checked against windows 0.62 for x86_64-pc-windows-msvc (see the research report for
//! how); never run on Windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;

use crate::{
    unix_ms, Artwork, Command, Controls, MediaError, MediaEvent, MediaSource, NowPlaying,
    PlaybackState, Tier, Timeline,
};

/// 100 ns ticks between 1601-01-01 (WinRT DateTime epoch) and 1970-01-01.
const EPOCH_DIFF_TICKS: i64 = 116_444_736_000_000_000;
const MAX_ART_BYTES: u64 = 4 << 20;
const SAFETY_POLL: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct WinSource {
    stop: Arc<AtomicBool>,
    mgr: Arc<Mutex<Option<Manager>>>,
}

impl WinSource {
    pub fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            mgr: Arc::new(Mutex::new(None)),
        }
    }
}

impl Default for WinSource {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for WinSource {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn os(e: windows::core::Error) -> MediaError {
    MediaError::Os(e.message().to_string())
}

impl MediaSource for WinSource {
    fn start(&mut self, events: Sender<MediaEvent>) -> Result<(), MediaError> {
        // GSMTC objects are agile: created here, used from the source thread and from `send`.
        let mgr = Manager::RequestAsync()
            .and_then(|op| op.join())
            .map_err(os)?;
        *self.mgr.lock().unwrap() = Some(mgr.clone());
        let stop = self.stop.clone();
        thread::Builder::new()
            .name("media-windows".into())
            .spawn(move || run(mgr, stop, events))
            .map_err(|e| MediaError::Os(e.to_string()))?;
        Ok(())
    }

    fn send(&self, cmd: Command) -> Result<(), MediaError> {
        let guard = self.mgr.lock().unwrap();
        let mgr = guard.as_ref().ok_or(MediaError::NoSession)?;
        let s = mgr.GetCurrentSession().map_err(|_| MediaError::NoSession)?;
        let op = match cmd {
            Command::TogglePlayPause => s.TryTogglePlayPauseAsync(),
            Command::Play => s.TryPlayAsync(),
            Command::Pause => s.TryPauseAsync(),
            Command::Next => s.TrySkipNextAsync(),
            Command::Previous => s.TrySkipPreviousAsync(),
        };
        match op.and_then(|o| o.join()).map_err(os)? {
            true => Ok(()),
            false => Err(MediaError::Unsupported), // the app declined (button disabled)
        }
    }
}

/// Event tokens of the session currently observed, to unregister when it changes.
struct Watched {
    session: Session,
    tokens: [i64; 3],
}

impl Watched {
    fn attach(session: Session, dirty: &Sender<()>) -> windows::core::Result<Self> {
        let (a, b, c) = (dirty.clone(), dirty.clone(), dirty.clone());
        let t0 = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = a.send(());
            Ok(())
        }))?;
        let t1 = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = b.send(());
            Ok(())
        }))?;
        let t2 = session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = c.send(());
            Ok(())
        }))?;
        Ok(Self {
            session,
            tokens: [t0, t1, t2],
        })
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn run(mgr: Manager, stop: Arc<AtomicBool>, tx: Sender<MediaEvent>) {
    let (dirty_tx, dirty) = mpsc::channel::<()>();
    let (d1, d2) = (dirty_tx.clone(), dirty_tx.clone());
    let _t_cur = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = d1.send(());
        Ok(())
    }));
    let _t_all = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = d2.send(());
        Ok(())
    }));
    let _ = tx.send(MediaEvent::Tier(Tier::Full));
    let mut watched: Option<Watched> = None;
    let mut last: Option<Option<NowPlaying>> = None;
    let mut art: Option<(String, Option<Artwork>)> = None; // (track key, artwork read for it)
    let mut reread_art_at: Option<Instant> = None;
    while !stop.load(Ordering::SeqCst) {
        let timeout = reread_art_at
            .map(|t| t.saturating_duration_since(Instant::now()))
            .unwrap_or(SAFETY_POLL)
            .min(SAFETY_POLL);
        let _ = dirty.recv_timeout(timeout);
        while dirty.try_recv().is_ok() {} // coalesce bursts
        let session = mgr.GetCurrentSession().ok();
        let same = match (&watched, &session) {
            (Some(w), Some(s)) => w.session == *s,
            (None, None) => true,
            _ => false,
        };
        if !same {
            watched = session
                .clone()
                .and_then(|s| Watched::attach(s, &dirty_tx).ok());
        }
        let np = session
            .as_ref()
            .and_then(|s| read(s, &mut art, &mut reread_art_at).ok());
        if last.as_ref() != Some(&np) {
            last = Some(np.clone());
            let _ = tx.send(MediaEvent::Changed(np));
        }
    }
}

fn read(
    s: &Session,
    art: &mut Option<(String, Option<Artwork>)>,
    reread_at: &mut Option<Instant>,
) -> windows::core::Result<NowPlaying> {
    let app_id = s.SourceAppUserModelId().ok().map(|h| h.to_string());
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let title = props
        .Title()
        .ok()
        .map(|h| h.to_string())
        .filter(|t| !t.is_empty());
    let artist = props
        .Artist()
        .ok()
        .map(|h| h.to_string())
        .filter(|t| !t.is_empty());
    let album = props
        .AlbumTitle()
        .ok()
        .map(|h| h.to_string())
        .filter(|t| !t.is_empty());

    let info = s.GetPlaybackInfo()?;
    let status = info.PlaybackStatus()?;
    let state = if status == Status::Playing {
        PlaybackState::Playing
    } else if status == Status::Paused || status == Status::Stopped {
        PlaybackState::Paused
    } else {
        PlaybackState::Unknown
    };
    let controls = info
        .Controls()
        .map(|c| Controls {
            play_pause: c.IsPlayPauseToggleEnabled().unwrap_or(true)
                || c.IsPlayEnabled().unwrap_or(false),
            next: c.IsNextEnabled().unwrap_or(false),
            previous: c.IsPreviousEnabled().unwrap_or(false),
        })
        .unwrap_or_default();
    let rate = info.PlaybackRate().and_then(|r| r.Value()).ok();

    let tl = s.GetTimelineProperties()?;
    let (start, end, pos) = (
        tl.StartTime()?.Duration,
        tl.EndTime()?.Duration,
        tl.Position()?.Duration,
    );
    let updated = tl.LastUpdatedTime()?.UniversalTime;
    let timeline = (end > start).then(|| Timeline {
        duration_ms: ((end - start) / 10_000) as u64,
        position_ms: ((pos - start).max(0) / 10_000) as u64,
        at_unix_ms: if updated > EPOCH_DIFF_TICKS {
            ((updated - EPOCH_DIFF_TICKS) / 10_000) as u64
        } else {
            unix_ms(SystemTime::now())
        },
        rate: if state == PlaybackState::Playing {
            rate.unwrap_or(1.0)
        } else {
            0.0
        },
    });

    // Artwork: once per track, plus one late re-read after a track change.
    let key = format!("{:?}|{:?}|{:?}|{:?}", app_id, title, artist, album);
    let due = reread_at.is_some_and(|t| Instant::now() >= t);
    if art.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
        *art = Some((key, thumbnail(&props).ok().flatten()));
        *reread_at = Some(Instant::now() + Duration::from_millis(500));
    } else if due {
        if let Some((_, a)) = art.as_mut() {
            if a.is_none() {
                *a = thumbnail(&props).ok().flatten();
            }
        }
        *reread_at = None;
    }
    Ok(NowPlaying {
        app_id,
        state,
        title,
        artist,
        album,
        timeline,
        artwork: art.as_ref().and_then(|(_, a)| a.clone()),
        controls,
        metadata_available: true,
    })
}

fn thumbnail(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> windows::core::Result<Option<Artwork>> {
    let Ok(r) = props.Thumbnail() else {
        return Ok(None);
    };
    let stream = r.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_ART_BYTES {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    let n = reader.LoadAsync(size as u32)?.join()?;
    let mut buf = vec![0u8; n as usize];
    reader.ReadBytes(&mut buf)?;
    let mime = stream
        .ContentType()
        .ok()
        .map(|h| h.to_string())
        .filter(|m| !m.is_empty());
    // GSMTC has no artwork id: a content hash stands in for one (FNV-1a 64).
    let id = format!(
        "{:016x}",
        buf.iter()
            .fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64)
                .wrapping_mul(0x100000001b3))
    );
    Ok(Some(Artwork {
        id,
        mime,
        bytes: buf.into(),
    }))
}
