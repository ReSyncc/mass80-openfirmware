//! The Windows source (`docs/contracts/media/README.md` "Windows"): GSMTC
//! (`Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager`) through the `windows`
//! crate 0.62.
//!
//! **Compile-checked only where a Windows target is available; never run in this wave** (no Windows
//! machine): what must be verified on one is the study's §7 list, copied into
//! `host/docs/ipc/media.md`. The mapping of the session's `Controls` to [`Can`] and to the call a
//! command makes ([`can_from`], [`plan`]) is pure and unit-tested on every OS.

use super::source::{Can, Command, SourceError};

/// The session's `PlaybackInfo.Controls` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Controls {
    /// `IsPreviousEnabled`.
    pub previous: bool,
    /// `IsNextEnabled`.
    pub next: bool,
    /// `IsPlayPauseToggleEnabled`.
    pub toggle: bool,
    /// `IsPlayEnabled`.
    pub play: bool,
    /// `IsPauseEnabled`.
    pub pause: bool,
}

/// `can` from the controls: `previous` = `IsPreviousEnabled`, `next` = `IsNextEnabled`,
/// `play_pause` = `IsPlayPauseToggleEnabled`, or `IsPauseEnabled` while playing, or `IsPlayEnabled`
/// while paused. Windows always reports it.
pub fn can_from(c: Controls, playing: bool) -> Can {
    Can {
        previous: c.previous,
        play_pause: c.toggle || if playing { c.pause } else { c.play },
        next: c.next,
    }
}

/// The GSMTC call a command makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// `TrySkipPreviousAsync`.
    SkipPrevious,
    /// `TryTogglePlayPauseAsync`.
    TogglePlayPause,
    /// `TryPauseAsync` (only pause is enabled, while playing).
    Pause,
    /// `TryPlayAsync` (only play is enabled, while paused).
    Play,
    /// `TrySkipNextAsync`.
    SkipNext,
}

/// Which call `cmd` makes, or `Unsupported` (without calling) for a button the session reports
/// disabled.
pub fn plan(cmd: Command, c: Controls, playing: bool) -> Result<Call, SourceError> {
    match cmd {
        Command::Previous if c.previous => Ok(Call::SkipPrevious),
        Command::Next if c.next => Ok(Call::SkipNext),
        Command::PlayPause if c.toggle => Ok(Call::TogglePlayPause),
        Command::PlayPause if playing && c.pause => Ok(Call::Pause),
        Command::PlayPause if !playing && c.play => Ok(Call::Play),
        _ => Err(SourceError::Unsupported),
    }
}

#[cfg(windows)]
pub use gsmtc::WinSource;

#[cfg(windows)]
mod gsmtc {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use sha2::{Digest, Sha256};
    use windows::Foundation::TypedEventHandler;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::DataReader;

    use super::super::source::{
        reason, wall_ms, Artwork, Capability, Command, MediaSource, NowPlaying, SourceError,
        SourceEvent, Timeline,
    };
    use super::{can_from, plan, Call, Controls};

    /// 100 ns ticks between 1601-01-01 (the WinRT epoch) and 1970-01-01.
    const EPOCH_DIFF_TICKS: i64 = 116_444_736_000_000_000;
    /// Thumbnails larger than this are not read.
    const MAX_ART_BYTES: u64 = 16 << 20;
    /// The safety re-read (events are reported to stop firing).
    const REREAD: Duration = Duration::from_secs(2);
    /// The thumbnail is read again this long after a track change.
    const ART_AGAIN: Duration = Duration::from_millis(500);

    struct Running {
        stop: Arc<AtomicBool>,
        wake: Sender<()>,
        thread: JoinHandle<()>,
    }

    /// The Windows source.
    pub struct WinSource {
        mgr: Arc<Mutex<Option<Manager>>>,
        running: Mutex<Option<Running>>,
    }

    impl std::fmt::Debug for WinSource {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("WinSource")
        }
    }

    impl WinSource {
        /// A source; nothing runs before `start`.
        pub fn new() -> WinSource {
            WinSource {
                mgr: Arc::new(Mutex::new(None)),
                running: Mutex::new(None),
            }
        }
    }

    impl Default for WinSource {
        fn default() -> Self {
            WinSource::new()
        }
    }

    fn controls(s: &Session) -> (Controls, bool) {
        let Ok(info) = s.GetPlaybackInfo() else {
            return (Controls::default(), false);
        };
        let playing = info.PlaybackStatus().is_ok_and(|st| st == Status::Playing);
        let c = info
            .Controls()
            .map(|c| Controls {
                previous: c.IsPreviousEnabled().unwrap_or(false),
                next: c.IsNextEnabled().unwrap_or(false),
                toggle: c.IsPlayPauseToggleEnabled().unwrap_or(false),
                play: c.IsPlayEnabled().unwrap_or(false),
                pause: c.IsPauseEnabled().unwrap_or(false),
            })
            .unwrap_or_default();
        (c, playing)
    }

    impl MediaSource for WinSource {
        fn start(
            &self,
            events: tokio::sync::mpsc::UnboundedSender<SourceEvent>,
        ) -> Result<(), SourceError> {
            self.stop();
            let mgr = match Manager::RequestAsync().and_then(|op| op.join()) {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!(error = %e.message(), "media: GSMTC RequestAsync failed");
                    let _ = events.send(SourceEvent::Capability(Capability::unavailable(
                        reason::GSMTC_FAILED,
                    )));
                    let _ = events.send(SourceEvent::Changed(None));
                    return Ok(());
                }
            };
            *self.mgr.lock().unwrap_or_else(|e| e.into_inner()) = Some(mgr.clone());
            let stop = Arc::new(AtomicBool::new(false));
            let (wake, dirty) = mpsc::channel::<()>();
            let (s2, w2) = (stop.clone(), wake.clone());
            let thread = std::thread::Builder::new()
                .name("media-windows".into())
                .spawn(move || run(mgr, s2, w2, dirty, events))
                .map_err(|e| SourceError::Refused(e.to_string()))?;
            *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running {
                stop,
                wake,
                thread,
            });
            Ok(())
        }

        fn stop(&self) {
            let r = self.running.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(r) = r {
                r.stop.store(true, Ordering::SeqCst);
                let _ = r.wake.send(());
                let _ = r.thread.join();
            }
            *self.mgr.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }

        fn send(&self, cmd: Command) -> Result<(), SourceError> {
            let mgr = self
                .mgr
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or(SourceError::NoSession)?;
            let s = mgr.GetCurrentSession().map_err(|_| SourceError::NoSession)?;
            let (c, playing) = controls(&s);
            let op = match plan(cmd, c, playing)? {
                Call::SkipPrevious => s.TrySkipPreviousAsync(),
                Call::TogglePlayPause => s.TryTogglePlayPauseAsync(),
                Call::Pause => s.TryPauseAsync(),
                Call::Play => s.TryPlayAsync(),
                Call::SkipNext => s.TrySkipNextAsync(),
            };
            match op.and_then(|o| o.join()) {
                Ok(true) => Ok(()),
                Ok(false) => Err(SourceError::Refused("refused".into())),
                Err(e) => Err(SourceError::Refused(e.message().to_string())),
            }
        }
    }

    impl Drop for WinSource {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// The change events of the session watched now (unregistered when it changes).
    struct Watched {
        session: Session,
        tokens: [i64; 3],
    }

    impl Watched {
        fn attach(session: Session, dirty: &Sender<()>) -> windows::core::Result<Watched> {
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
            Ok(Watched {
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

    /// The thumbnail of one track: read at the change and once more 500 ms later.
    struct Thumb {
        key: String,
        art: Option<Artwork>,
        again_at: Option<Instant>,
    }

    fn run(
        mgr: Manager,
        stop: Arc<AtomicBool>,
        dirty_tx: Sender<()>,
        dirty: mpsc::Receiver<()>,
        events: tokio::sync::mpsc::UnboundedSender<SourceEvent>,
    ) {
        let (d1, d2) = (dirty_tx.clone(), dirty_tx.clone());
        let t_cur = mgr
            .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = d1.send(());
                Ok(())
            }))
            .ok();
        let t_all = mgr
            .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = d2.send(());
                Ok(())
            }))
            .ok();
        let _ = events.send(SourceEvent::Capability(Capability::full()));
        let mut watched: Option<Watched> = None;
        let mut last: Option<Option<NowPlaying>> = None;
        let mut thumb: Option<Thumb> = None;
        while !stop.load(Ordering::SeqCst) {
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
            let np = session.as_ref().and_then(|s| read(s, &mut thumb).ok());
            if last.as_ref() != Some(&np) {
                last = Some(np.clone());
                let _ = events.send(SourceEvent::Changed(np));
            }
            let timeout = thumb
                .as_ref()
                .and_then(|t| t.again_at)
                .map_or(REREAD, |t| {
                    t.saturating_duration_since(Instant::now()).min(REREAD)
                });
            let _ = dirty.recv_timeout(timeout);
            while dirty.try_recv().is_ok() {} // coalesce bursts
        }
        drop(watched);
        if let Some(t) = t_cur {
            let _ = mgr.RemoveCurrentSessionChanged(t);
        }
        if let Some(t) = t_all {
            let _ = mgr.RemoveSessionsChanged(t);
        }
    }

    fn hstring(r: windows::core::Result<windows::core::HSTRING>) -> Option<String> {
        r.ok().map(|h| h.to_string()).filter(|s| !s.is_empty())
    }

    fn read(s: &Session, thumb: &mut Option<Thumb>) -> windows::core::Result<NowPlaying> {
        let app_id = hstring(s.SourceAppUserModelId());
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = hstring(props.Title());
        let artist = hstring(props.Artist());
        let album = hstring(props.AlbumTitle());
        let info = s.GetPlaybackInfo()?;
        let status = info.PlaybackStatus()?;
        let playing = if status == Status::Playing {
            Some(true)
        } else if status == Status::Paused || status == Status::Stopped {
            Some(false)
        } else {
            None
        };
        let (c, is_playing) = controls(s);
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
            position_ms: (((pos - start).max(0)) / 10_000) as u64,
            at_unix_ms: if updated > EPOCH_DIFF_TICKS {
                ((updated - EPOCH_DIFF_TICKS) / 10_000) as u64
            } else {
                wall_ms()
            },
            rate: if is_playing { rate.unwrap_or(1.0) } else { 0.0 },
        });
        // the thumbnail: once per track, and once more 500 ms after a track change
        let key = format!("{app_id:?}|{title:?}|{artist:?}|{album:?}");
        match thumb {
            Some(t) if t.key == key => {
                if t.again_at.is_some_and(|at| Instant::now() >= at) {
                    t.again_at = None;
                    if let Some(a) = thumbnail(&props) {
                        t.art = Some(a);
                    }
                }
            }
            _ => {
                *thumb = Some(Thumb {
                    key,
                    art: thumbnail(&props),
                    again_at: Some(Instant::now() + ART_AGAIN),
                });
            }
        }
        Ok(NowPlaying {
            app_id,
            playing,
            title,
            artist,
            album,
            timeline,
            artwork: thumb.as_ref().and_then(|t| t.art.clone()),
            metadata: true,
            can: Some(can_from(c, is_playing)),
        })
    }

    fn thumbnail(props: &Props) -> Option<Artwork> {
        let r = props.Thumbnail().ok()?;
        let stream = r.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > MAX_ART_BYTES {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let n = reader.LoadAsync(size as u32).ok()?.join().ok()?;
        let mut buf = vec![0u8; n as usize];
        reader.ReadBytes(&mut buf).ok()?;
        let mime = hstring(stream.ContentType());
        // GSMTC gives no id: the bytes' SHA-256 stands in
        let id = Sha256::digest(&buf)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(Artwork {
            id,
            mime,
            bytes: buf.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Controls = Controls {
        previous: true,
        next: true,
        toggle: true,
        play: true,
        pause: true,
    };
    const NONE: Controls = Controls {
        previous: false,
        next: false,
        toggle: false,
        play: false,
        pause: false,
    };

    #[test]
    fn controls_to_can() {
        assert_eq!(can_from(ALL, true).names(), ["previous", "play_pause", "next"]);
        assert!(can_from(NONE, true).names().is_empty());
        // a live stream: play/pause only, through its toggle
        let live = Controls {
            toggle: true,
            ..NONE
        };
        assert_eq!(can_from(live, true).names(), ["play_pause"]);
        // no toggle: pause while playing, play while paused
        let pause_only = Controls { pause: true, ..NONE };
        assert_eq!(can_from(pause_only, true).names(), ["play_pause"]);
        assert!(can_from(pause_only, false).names().is_empty());
        let play_only = Controls { play: true, ..NONE };
        assert_eq!(can_from(play_only, false).names(), ["play_pause"]);
        assert!(can_from(play_only, true).names().is_empty());
        let skip = Controls {
            previous: true,
            next: true,
            ..NONE
        };
        assert_eq!(can_from(skip, false).names(), ["previous", "next"]);
    }

    #[test]
    fn commands_plan_their_call_or_are_unsupported() {
        assert_eq!(plan(Command::Next, ALL, true), Ok(Call::SkipNext));
        assert_eq!(plan(Command::Previous, ALL, true), Ok(Call::SkipPrevious));
        assert_eq!(plan(Command::PlayPause, ALL, true), Ok(Call::TogglePlayPause));
        let pause_only = Controls { pause: true, ..NONE };
        assert_eq!(plan(Command::PlayPause, pause_only, true), Ok(Call::Pause));
        assert_eq!(
            plan(Command::PlayPause, pause_only, false),
            Err(SourceError::Unsupported)
        );
        let play_only = Controls { play: true, ..NONE };
        assert_eq!(plan(Command::PlayPause, play_only, false), Ok(Call::Play));
        for cmd in [Command::Previous, Command::PlayPause, Command::Next] {
            assert_eq!(plan(cmd, NONE, true), Err(SourceError::Unsupported));
        }
    }
}
