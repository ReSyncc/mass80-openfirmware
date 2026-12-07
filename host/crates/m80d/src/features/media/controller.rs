//! The media controller (`docs/contracts/media/README.md` "On the computer"): one Tokio task that
//! takes the source's events, the Home layout's `media` switch, the power feature's user state and
//! the device sessions, and decides the form, when STATE is sent ("Track identity and when STATE is
//! sent"), the artwork's processing and uploads, and what `media.get` and the `media` notification
//! report. It never blocks: OS calls run on the source's own thread, image processing through
//! `spawn_blocking`, link requests in tasks of their own whose outcome comes back as a [`CtlMsg`].

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use m80_ipc::api::media as api;
use m80_ipc::api::power::PowerNote;
use m80_link::{LinkError, LinkInfo, SessionHandle};
use m80_proto::chan::media::{
    self as chan, cut, Form, State, APP_MAX, ARTIST_MAX, RATE_MAX, TITLE_MAX,
};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::artwork::{self, Cache, Processed, UploadEnd};
use super::form::{choose, Art, FormInput};
use super::labels::label;
use super::source::{reason, Capability, NowPlaying, SourceEvent, Timeline};
use super::{Inner, View};
use crate::features::home::HomeLayout;
use crate::service::ServiceHandle;

/// A new track is held this long from the first sight of its identity (rule 2).
pub const TRACK_HOLD: Duration = Duration::from_millis(500);
/// Changes of the same track are coalesced this long (rule 3).
pub const COALESCE: Duration = Duration::from_millis(100);
/// A session that ended is still shown this long (rule 4).
pub const SESSION_HOLD: Duration = Duration::from_secs(5);
/// A STATE that got no answer: the newest is sent this long later if nothing changed meanwhile.
pub const RESEND: Duration = Duration::from_secs(10);
/// After a handshake, an unlock or media turned on, the current state goes out at once for this
/// long (rules 1 and 5: "after the source has reported it").
pub const AT_ONCE: Duration = Duration::from_secs(2);
/// A reported position this far from the extrapolated one is a seek.
pub const SEEK_MS: u64 = 2_000;

/// What the controller's helpers report back.
#[derive(Debug)]
pub(crate) enum CtlMsg {
    /// A new device session.
    Linked(Arc<LinkInfo>),
    /// The session ended.
    Unlinked,
    /// An artwork was processed (None: it could not be decoded).
    ArtDone {
        id: String,
        result: Option<Arc<Processed>>,
    },
    /// A file is known on the card in session `gen`.
    OnCard { gen: u64, sha: [u8; 32] },
    /// An upload of artwork `id` ended.
    UploadDone {
        gen: u64,
        id: String,
        end: UploadEnd,
        mkdir_done: bool,
    },
    /// A STATE was answered (or not).
    StateDone {
        gen: u64,
        state: Box<State>,
        result: Result<(), LinkError>,
    },
}

/// Track identity: (app id, title, artist, album, duration rounded to whole seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Identity {
    app: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    dur_s: Option<u64>,
}

fn identity(n: &NowPlaying) -> Identity {
    Identity {
        app: n.app_id.clone(),
        title: n.title.clone(),
        artist: n.artist.clone(),
        album: n.album.clone(),
        dur_s: n.timeline.map(|t| (t.duration_ms + 500) / 1000),
    }
}

/// `rate` in thousandths, at most 8000.
fn thousandths(rate: f64) -> u32 {
    if !rate.is_finite() || rate <= 0.0 {
        return 0;
    }
    ((rate * 1000.0).round() as u64).min(u64::from(RATE_MAX)) as u32
}

/// Whether `new` changes what was published as `old`: another duration or rate, or a seek (the
/// reported position more than [`SEEK_MS`] from the extrapolated one).
pub fn significant(old: &Timeline, new: &Timeline) -> bool {
    old.duration_ms != new.duration_ms
        || thousandths(old.rate) != thousandths(new.rate)
        || old.position_at(new.at_unix_ms).abs_diff(new.position_ms) > SEEK_MS
}

fn next_track(t: u32) -> u32 {
    if t == u32::MAX {
        1
    } else {
        t + 1
    }
}

/// One device session.
struct Dev {
    gen: u64,
    session: SessionHandle,
    /// The device advertises `media` and the negotiated `max_frame` is at least 1024.
    ok: bool,
    known: HashSet<[u8; 32]>,
    mkdir_done: bool,
    uploading: bool,
    /// Artwork ids whose upload gave up in this session.
    failed: HashSet<String>,
    no_space: bool,
    /// The last STATE sent (attempted) in this session, and its `why`.
    sent: Option<State>,
    sent_why: Option<&'static str>,
    /// The last STATE the device accepted.
    accepted: Option<State>,
    in_flight: bool,
}

/// The controller task's state.
pub(crate) struct Controller {
    h: ServiceHandle,
    inner: Arc<Inner>,
    rx: mpsc::UnboundedReceiver<CtlMsg>,
    source_rx: Option<mpsc::UnboundedReceiver<SourceEvent>>,
    layout: Option<watch::Receiver<HomeLayout>>,
    power: Option<broadcast::Receiver<PowerNote>>,
    enabled: bool,
    locked: bool,
    capability: Option<Capability>,
    /// The source has reported in this service run.
    ran: bool,
    /// The session as the source reports it.
    raw: Option<NowPlaying>,
    /// The session shown (kept [`SESSION_HOLD`] after it ended).
    shown: Option<NowPlaying>,
    gone_at: Option<Instant>,
    track: u32,
    identity: Option<Identity>,
    last_identity: Option<Identity>,
    track_seen_at: Instant,
    first_sent: bool,
    /// The artwork adopted for this track (later ones are ignored).
    art_id: Option<String>,
    /// The position published (STATE and IPC): replaced only by a significant change.
    timeline: Option<Timeline>,
    cache: Cache,
    processing: HashSet<String>,
    dev: Option<Dev>,
    due: Option<Instant>,
    at_once_until: Option<Instant>,
    resend_at: Option<Instant>,
    force: bool,
    last_media: Option<api::Media>,
}

async fn recv_opt<T>(rx: &mut Option<mpsc::UnboundedReceiver<T>>) -> Option<T> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

async fn layout_changed(rx: &mut Option<watch::Receiver<HomeLayout>>) -> bool {
    match rx {
        Some(r) => r.changed().await.is_ok(),
        None => std::future::pending().await,
    }
}

async fn power_note(
    rx: &mut Option<broadcast::Receiver<PowerNote>>,
) -> Result<PowerNote, broadcast::error::RecvError> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

fn is_locked(state: &str) -> bool {
    matches!(state, "locked" | "suspending")
}

impl Controller {
    pub(crate) fn new(
        h: ServiceHandle,
        inner: Arc<Inner>,
        rx: mpsc::UnboundedReceiver<CtlMsg>,
        layout: Option<watch::Receiver<HomeLayout>>,
    ) -> Controller {
        let power = h.feature::<crate::features::power::PowerFeature>();
        let locked = power.is_some_and(|p| is_locked(&p.get().user.state));
        let power = power.map(|p| p.subscribe_notes());
        let enabled = layout.as_ref().is_none_or(|l| l.borrow().media);
        Controller {
            h,
            inner,
            rx,
            source_rx: None,
            layout,
            power,
            enabled,
            locked,
            capability: None,
            ran: false,
            raw: None,
            shown: None,
            gone_at: None,
            track: 0,
            identity: None,
            last_identity: None,
            track_seen_at: Instant::now(),
            first_sent: false,
            art_id: None,
            timeline: None,
            cache: Cache::default(),
            processing: HashSet::new(),
            dev: None,
            due: None,
            at_once_until: None,
            resend_at: None,
            force: false,
            last_media: None,
        }
    }

    /// Runs until `shutdown`; the source is stopped on the way out.
    pub(crate) async fn run(mut self, shutdown: CancellationToken) {
        if let Ok((_, info)) = self.h.linked() {
            self.on_linked(info);
        }
        if self.enabled {
            self.start_source();
        }
        self.update();
        loop {
            let deadline = self.deadline();
            tokio::select! {
                _ = shutdown.cancelled() => break,
                m = self.rx.recv() => match m {
                    Some(m) => self.on_msg(m),
                    None => break,
                },
                ev = recv_opt(&mut self.source_rx) => match ev {
                    Some(ev) => self.on_source(ev),
                    None => self.source_rx = None,
                },
                ok = layout_changed(&mut self.layout) => {
                    if ok {
                        let on = self.layout.as_mut().is_none_or(|l| l.borrow_and_update().media);
                        self.set_enabled(on).await;
                    } else {
                        self.layout = None;
                    }
                }
                n = power_note(&mut self.power) => match n {
                    Ok(PowerNote::User(u)) => self.set_locked(is_locked(&u.state)),
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let st = self
                            .h
                            .feature::<crate::features::power::PowerFeature>()
                            .map(|p| p.get().user.state);
                        if let Some(st) = st {
                            self.set_locked(is_locked(&st));
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => self.power = None,
                },
                _ = sleep_until(deadline) => {}
            }
            self.update();
        }
        self.stop_source().await;
    }

    // ---- inputs ----------------------------------------------------------------------------

    fn start_source(&mut self) {
        let (tx, rx) = mpsc::unbounded_channel();
        self.source_rx = Some(rx);
        if let Err(e) = self.inner.source.start(tx) {
            tracing::warn!(error = %e, "media: the source did not start");
        }
    }

    async fn stop_source(&mut self) {
        // Its channel is dropped first: nothing it still sends is read.
        self.source_rx = None;
        let src = self.inner.source.clone();
        let _ = tokio::task::spawn_blocking(move || src.stop()).await;
    }

    async fn set_enabled(&mut self, on: bool) {
        if on == self.enabled {
            return;
        }
        self.enabled = on;
        tracing::info!(on, "media: media for this computer");
        if on {
            self.at_once_until = Some(Instant::now() + AT_ONCE);
            self.start_source();
        } else {
            self.stop_source().await;
            self.raw = None;
            self.shown = None;
            self.gone_at = None;
        }
    }

    fn set_locked(&mut self, locked: bool) {
        if locked == self.locked {
            return;
        }
        self.locked = locked;
        tracing::debug!(locked, "media: computer lock state");
        if !locked {
            self.at_once_until = Some(Instant::now() + AT_ONCE);
        }
    }

    fn on_source(&mut self, ev: SourceEvent) {
        match ev {
            SourceEvent::Capability(c) => {
                tracing::info!(level = c.level.as_str(), reason = ?c.reason, source = self.inner.kind, "media: capability");
                self.ran = true;
                self.capability = Some(c);
            }
            SourceEvent::Changed(np) => {
                if let Some(n) = &np {
                    tracing::debug!(
                        app = ?n.app_id,
                        title_len = n.title.as_ref().map(String::len),
                        artist_len = n.artist.as_ref().map(String::len),
                        artwork = n.artwork.is_some(),
                        "media: session"
                    );
                }
                self.raw = np.clone();
                match np {
                    Some(n) => {
                        self.shown = Some(n);
                        self.gone_at = None;
                    }
                    None => {
                        if self.shown.is_some() && self.gone_at.is_none() {
                            self.gone_at = Some(Instant::now());
                        }
                    }
                }
            }
        }
    }

    fn on_linked(&mut self, info: Arc<LinkInfo>) {
        let Ok((session, _)) = self.h.linked() else {
            return;
        };
        let ok = info.device.has_cap(chan::CAP) && info.max_frame >= chan::MIN_MAX_FRAME;
        tracing::info!(
            generation = info.generation,
            media = ok,
            "media: device session"
        );
        self.dev = Some(Dev {
            gen: info.generation,
            session,
            ok,
            known: HashSet::new(),
            mkdir_done: false,
            uploading: false,
            failed: HashSet::new(),
            no_space: false,
            sent: None,
            sent_why: None,
            accepted: None,
            in_flight: false,
        });
        self.due = None;
        self.resend_at = None;
        self.force = false;
        self.at_once_until = Some(Instant::now() + AT_ONCE);
    }

    fn on_msg(&mut self, m: CtlMsg) {
        match m {
            CtlMsg::Linked(info) => {
                if self.dev.as_ref().map(|d| d.gen) != Some(info.generation) {
                    self.on_linked(info);
                }
            }
            CtlMsg::Unlinked => {
                self.dev = None;
                self.due = None;
                self.resend_at = None;
            }
            CtlMsg::ArtDone { id, result } => {
                if result.is_none() {
                    tracing::info!("media: the artwork could not be decoded");
                }
                self.processing.remove(&id);
                self.cache.put(id, result);
            }
            CtlMsg::OnCard { gen, sha } => {
                if let Some(d) = self.dev.as_mut().filter(|d| d.gen == gen) {
                    d.known.insert(sha);
                }
            }
            CtlMsg::UploadDone {
                gen,
                id,
                end,
                mkdir_done,
            } => {
                if let Some(d) = self.dev.as_mut().filter(|d| d.gen == gen) {
                    d.uploading = false;
                    d.mkdir_done |= mkdir_done;
                    match end {
                        UploadEnd::Done | UploadEnd::Lost => {}
                        UploadEnd::Busy => {
                            tracing::info!("media: the keyboard stayed busy; no artwork for this track");
                            d.failed.insert(id);
                        }
                        UploadEnd::NoSpace => {
                            tracing::warn!("media: no space on the keyboard's card; artwork off until the next session");
                            d.no_space = true;
                        }
                        UploadEnd::Failed(e) => {
                            tracing::warn!(error = %e, "media: artwork upload failed");
                            d.failed.insert(id);
                        }
                    }
                }
            }
            CtlMsg::StateDone { gen, state, result } => {
                if let Some(d) = self.dev.as_mut().filter(|d| d.gen == gen) {
                    d.in_flight = false;
                    match result {
                        Ok(()) => d.accepted = Some(*state),
                        Err(LinkError::Timeout { .. }) => {
                            tracing::info!("media: STATE got no answer");
                            self.resend_at = Some(Instant::now() + RESEND);
                        }
                        Err(e) => tracing::warn!(error = %e, form = state.form.as_str(), "media: STATE refused"),
                    }
                }
            }
        }
    }

    // ---- the decision ----------------------------------------------------------------------

    fn excluded(&self, n: Option<&NowPlaying>) -> bool {
        n.and_then(|n| n.app_id.as_ref())
            .is_some_and(|a| self.inner.cfg.exclude_apps.contains(a))
    }

    fn deadline(&self) -> Option<Instant> {
        let due = self
            .due
            .filter(|_| !self.dev.as_ref().is_some_and(|d| d.in_flight));
        [due, self.gone_at.map(|g| g + SESSION_HOLD), self.resend_at]
            .into_iter()
            .flatten()
            .min()
    }

    fn update(&mut self) {
        let now = Instant::now();
        if self.gone_at.is_some_and(|g| now >= g + SESSION_HOLD) {
            self.shown = None;
            self.gone_at = None;
        }
        if self.resend_at.is_some_and(|t| now >= t) {
            self.resend_at = None;
            self.force = true;
        }
        let excluded = self.excluded(self.shown.as_ref());
        let shown = self.shown.clone().filter(|_| !excluded && self.enabled);

        // track identity
        let ident = shown.as_ref().map(identity);
        if ident != self.identity {
            if let Some(i) = &ident {
                if self.last_identity.as_ref() != Some(i) {
                    self.track = next_track(self.track);
                    self.track_seen_at = now;
                    self.first_sent = false;
                    self.art_id = None;
                    self.timeline = None;
                    self.last_identity = Some(i.clone());
                    tracing::debug!(track = self.track, "media: new track");
                }
            }
            self.identity = ident;
        }
        // the published position: replaced only by a significant change
        let tl = shown.as_ref().and_then(|s| s.timeline);
        self.timeline = match (self.timeline, tl) {
            (Some(old), Some(new)) if !significant(&old, &new) => Some(old),
            (_, new) => new,
        };

        // artwork: adopt the first of the track, process it once
        let art_on = self.inner.cfg.artwork;
        if art_on {
            if let Some(a) = shown.as_ref().and_then(|s| s.artwork.as_ref()) {
                if self.art_id.is_none() {
                    self.art_id = Some(a.id.clone());
                }
                if self.art_id.as_ref() == Some(&a.id)
                    && self.cache.get(&a.id).is_none()
                    && !self.processing.contains(&a.id)
                {
                    self.processing.insert(a.id.clone());
                    let (tx, id, bytes) = (self.inner.ctl_tx.clone(), a.id.clone(), a.bytes.clone());
                    tracing::debug!(bytes = bytes.len(), "media: processing artwork");
                    tokio::task::spawn_blocking(move || {
                        let result = artwork::process(&bytes).ok().map(Arc::new);
                        let _ = tx.send(CtlMsg::ArtDone { id, result });
                    });
                }
            }
        }
        let processed: Option<Option<Arc<Processed>>> = if art_on {
            self.art_id.as_ref().and_then(|id| self.cache.get(id))
        } else {
            None
        };
        let pending = art_on && self.art_id.is_some() && processed.is_none();

        // uploads (only for a session shown: not while off, not an excluded app's)
        let ready = processed.clone().flatten().filter(|_| shown.is_some());
        if let (Some(p), Some(id), true) = (&ready, &self.art_id, !self.locked) {
            if let Some(d) = self.dev.as_mut() {
                let both = p.files().iter().all(|(s, _)| d.known.contains(s));
                if d.ok && !d.uploading && !d.no_space && !d.failed.contains(id) && !both {
                    d.uploading = true;
                    let (tx, gen, session, p, id) = (
                        self.inner.ctl_tx.clone(),
                        d.gen,
                        d.session.clone(),
                        p.clone(),
                        id.clone(),
                    );
                    let known: Vec<[u8; 32]> = d.known.iter().copied().collect();
                    let mkdir = !d.mkdir_done;
                    tokio::spawn(async move {
                        let tx2 = tx.clone();
                        let (end, mkdir_done) =
                            artwork::ensure_on_card(&session, &p, &known, mkdir, move |sha| {
                                let _ = tx2.send(CtlMsg::OnCard { gen, sha });
                            })
                            .await;
                        let _ = tx.send(CtlMsg::UploadDone {
                            gen,
                            id,
                            end,
                            mkdir_done,
                        });
                    });
                }
            }
        }

        // the form
        let art = match (&ready, &self.art_id) {
            (Some(p), Some(id)) => match self.dev.as_ref().filter(|d| d.ok) {
                Some(d) if p.files().iter().all(|(s, _)| d.known.contains(s)) => Art::OnCard,
                Some(d) if d.no_space || d.failed.contains(id) => Art::Failed,
                _ => Art::Pending,
            },
            _ if pending => Art::Pending,
            _ => Art::None,
        };
        let (form, why) = choose(&FormInput {
            enabled: self.enabled,
            locked: self.locked,
            level: self.capability.as_ref().map(|c| c.level),
            // the session itself (an excluded app's too: row 5 names it)
            now: self.shown.as_ref().filter(|_| self.enabled),
            excluded,
            artwork_config: art_on,
            art,
        });
        let desired = self.state_for(form, shown.as_ref(), ready.as_deref());

        self.publish(form, why, shown.as_ref(), ready.as_ref(), excluded);
        self.schedule(now, desired, why);
    }

    fn state_for(&self, form: Form, s: Option<&NowPlaying>, p: Option<&Processed>) -> State {
        let Some(s) = s.filter(|_| form != Form::Absent) else {
            return State::absent();
        };
        let labels = label(s.app_id.as_deref());
        let mut st = State {
            form,
            track: Some(self.track.max(1)),
            playing: s.playing,
            can: s.can.map(|c| c.names()),
            app: labels.as_ref().map(|(_, a)| cut(a, APP_MAX).to_string()),
            ..State::absent()
        };
        if form != Form::Transport {
            st.title = s.title.as_deref().map(|t| cut(t, TITLE_MAX).to_string());
            st.artist = s.artist.as_deref().map(|t| cut(t, ARTIST_MAX).to_string());
            st.source = labels.map(|(src, _)| src).filter(|x| !x.is_empty());
            if let Some(t) = self.timeline {
                st.dur_ms = Some(t.duration_ms);
                st.pos_ms = Some(t.position_ms.min(t.duration_ms));
                st.ts_ms = Some(t.at_unix_ms);
                st.rate = Some(thousandths(t.rate));
            }
            if form == Form::Full {
                st.cover = p.map(|p| p.cover.sha256);
                st.bg = p.map(|p| p.bg.sha256);
            }
        }
        st
    }

    fn schedule(&mut self, now: Instant, desired: State, why: Option<&'static str>) {
        let at_once_window = self.at_once_until.is_some_and(|t| now < t);
        let Some(d) = self.dev.as_mut().filter(|d| d.ok) else {
            self.due = None;
            return;
        };
        if d.sent.as_ref() == Some(&desired) && !self.force {
            self.due = None;
            return;
        }
        let new_track = desired.track.is_some()
            && d.sent.as_ref().and_then(|s| s.track) != desired.track
            && !self.first_sent;
        let at_once = self.force
            || d.sent.is_none()
            || desired.form == Form::Absent
            || at_once_window
            || matches!(d.sent_why, Some("off" | "locked"));
        let due = if at_once {
            now
        } else if new_track {
            let hold = desired.form == Form::NoArtwork
                && matches!(why, Some("no_artwork" | "artwork_pending"));
            if hold {
                self.track_seen_at + TRACK_HOLD
            } else {
                now
            }
        } else {
            self.due.unwrap_or(now + COALESCE)
        };
        self.due = Some(due);
        if due > now || d.in_flight {
            return;
        }
        // send
        d.in_flight = true;
        d.sent = Some(desired.clone());
        d.sent_why = why;
        self.due = None;
        self.force = false;
        self.resend_at = None;
        if desired.track == Some(self.track) {
            self.first_sent = true;
        }
        if desired.form != Form::Absent {
            self.at_once_until = None;
        }
        tracing::debug!(form = desired.form.as_str(), track = ?desired.track, "media: STATE");
        let (tx, gen, session) = (self.inner.ctl_tx.clone(), d.gen, d.session.clone());
        tokio::spawn(async move {
            let result = session.call(&desired).await.map(|_| ());
            let _ = tx.send(CtlMsg::StateDone {
                gen,
                state: Box::new(desired),
                result,
            });
        });
    }

    fn ipc_capability(&self) -> api::Capability {
        let source = self.inner.kind.to_string();
        match &self.capability {
            Some(c) if self.ran => api::Capability {
                level: c.level.as_str().into(),
                reason: c.reason.map(str::to_owned),
                message: c.message.clone(),
                source,
            },
            _ if !self.enabled => api::Capability {
                level: "unknown".into(),
                reason: Some(reason::OFF.into()),
                message: Some(super::source::message_for(reason::OFF).into()),
                source,
            },
            _ => api::Capability {
                level: "unknown".into(),
                reason: None,
                message: None,
                source,
            },
        }
    }

    fn publish(
        &mut self,
        form: Form,
        why: Option<&'static str>,
        shown: Option<&NowPlaying>,
        p: Option<&Arc<Processed>>,
        excluded: bool,
    ) {
        let now = shown.map(|s| {
            let labels = label(s.app_id.as_deref());
            let t = self.timeline;
            api::NowPlaying {
                app_id: s.app_id.clone(),
                app: labels.as_ref().map(|(_, a)| a.clone()),
                source: labels.map(|(src, _)| src).filter(|x| !x.is_empty()),
                title: s.title.clone(),
                artist: s.artist.clone(),
                album: s.album.clone(),
                playing: s.playing,
                duration_ms: t.map(|t| t.duration_ms),
                position_ms: t.map(|t| t.position_ms.min(t.duration_ms)),
                at_ms: t.map(|t| t.at_unix_ms),
                rate: t.map(|t| t.rate),
                artwork: p.map(|p| api::ArtworkHashes {
                    cover: p.cover.hex(),
                    background: p.bg.hex(),
                }),
                can: s.can.map(|c| c.names()),
            }
        });
        let device = self.dev.as_ref().and_then(|d| {
            d.accepted.as_ref().map(|s| api::Device {
                form: s.form.as_str().into(),
                track: s.track.unwrap_or(0),
            })
        });
        let media = api::Media {
            enabled: self.enabled,
            capability: self.ipc_capability(),
            form: form.as_str().into(),
            why: why.map(str::to_owned),
            now,
            device,
        };
        let raw_excluded = self.excluded(self.raw.as_ref());
        let view = View {
            media: media.clone(),
            enabled: self.enabled,
            level: self.capability.as_ref().map(|c| c.level),
            cap_reason: self.capability.as_ref().and_then(|c| c.reason),
            session: self
                .raw
                .as_ref()
                .filter(|_| self.enabled && !raw_excluded)
                .map(|s| s.can),
            art: p.cloned().filter(|_| !excluded),
        };
        self.inner.set_view(view);
        if self.last_media.as_ref() != Some(&media) {
            self.last_media = Some(media.clone());
            let _ = self.inner.notes.send(media);
        }
    }
}

async fn sleep_until(t: Option<Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(t).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tl(pos: u64, at: u64, rate: f64) -> Timeline {
        Timeline {
            duration_ms: 240_000,
            position_ms: pos,
            at_unix_ms: at,
            rate,
        }
    }

    #[test]
    fn seeks_rates_and_drift() {
        let a = tl(10_000, 1_000_000, 1.0);
        // steady playback: consistent with the extrapolation
        assert!(!significant(&a, &tl(70_000, 1_060_000, 1.0)));
        // a drift of 1 s is not a seek, 3 s is
        assert!(!significant(&a, &tl(71_000, 1_060_000, 1.0)));
        assert!(significant(&a, &tl(73_000, 1_060_000, 1.0)));
        assert!(significant(&a, &tl(10_000, 1_000_000, 0.0)));
        assert!(significant(&a, &Timeline { duration_ms: 1, ..a }));
        assert_eq!(thousandths(1.0), 1000);
        assert_eq!(thousandths(9.5), 8000);
        assert_eq!(thousandths(-1.0), 0);
        assert_eq!(next_track(u32::MAX), 1);
        assert_eq!(next_track(0), 1);
    }
}
