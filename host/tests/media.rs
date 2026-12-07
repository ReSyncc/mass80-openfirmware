//! media: the m80d feature against m80-sim's channel 8 with a scripted source (paused Tokio time
//! unless noted). The service-lane acceptance tests of `docs/contracts/media/README.md` ("Service"):
//! timing, `can`, uploads, lock and privacy, device handling, commands, IPC (every
//! `fixtures/ipc_media_*.json`), two computers; plus the fake source end to end. The source is always
//! a fake: no test reads or controls what plays on this computer.

mod common;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Harness;
use m80_ipc::api::media::Media;
use m80_link::{BoxTransport, Connector, FnConnector, LinkError};
use m80_proto::chan::files::method as fm;
use m80_proto::chan::media::{Cmd, CommandRsp, Form, State};
use m80_proto::msg::{ErrorCode, Message};
use m80_sim::chan::media::{self as simmedia, Received};
use m80_sim::{Faults, Sim, SimConfig, SimState};
use m80d::config::Config;
use m80d::features::home::HomeLayout;
use m80d::features::media::artwork::{device_path, process, Processed};
use m80d::features::media::source::{
    reason, Artwork, Can, Capability, Command, MediaSource, NowPlaying, SourceError, Timeline,
};
use m80d::features::media::testing::Scripted;
use m80d::features::media::{HomeLayoutWatch, InjectedSourceKind, MediaFeature};
use m80d::features::power::idle::{FakeIdle, IdleSource, SourceCaps};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, Feature, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tokio::sync::watch;
use tokio::time::{sleep, timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;
const MS: fn(u64) -> Duration = Duration::from_millis;
/// Host Unix ms at which the example position is true (the fixtures' `TS`).
const T0: u64 = 1_794_500_000_000;
const STATE: (u8, u16) = (8, 1);
const COMMAND: (u8, u16) = (8, 2);
/// A pushing idle source: lock changes arrive as events.
const PUSH: SourceCaps = SourceCaps {
    suspend_events: true,
    display_events: true,
    lock_events: true,
};

// ---------------------------------------------------------------------------------------------
// harness

struct T {
    t: Harness,
    src: Scripted,
    idle: FakeIdle,
    home: watch::Sender<HomeLayout>,
}

impl std::ops::Deref for T {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.t
    }
}

struct Opts {
    config: String,
    media_on: bool,
    kind: Option<&'static str>,
    host_id: Option<&'static str>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            config: String::new(),
            media_on: true,
            kind: None,
            host_id: None,
        }
    }
}

fn start(o: Opts, sim_cfg: impl FnOnce(&mut SimConfig)) -> T {
    let sd = tempfile::tempdir().unwrap();
    let mut sc = SimConfig::new(sd.path());
    sim_cfg(&mut sc);
    let sim = Sim::new(sc).unwrap();
    let connector: Arc<dyn Connector> = sim.connector();
    start_on(o, sim, connector, sd)
}

fn start_on(o: Opts, sim: Sim, connector: Arc<dyn Connector>, sd: tempfile::TempDir) -> T {
    let store = tempfile::tempdir().unwrap();
    let mut text = o.config.clone();
    if let Some(id) = o.host_id {
        text.push_str(&format!(
            "\n[link]\nhost_id = \"{id}\"\nhost_name = \"test\"\n"
        ));
    }
    let mut config = Config::parse(&text, "media test").unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let (src, source) = Scripted::new();
    let (idle, idle_source) = FakeIdle::new(PUSH);
    let (home, home_rx) = watch::channel(HomeLayout {
        media: o.media_on,
        ..HomeLayout::default()
    });
    let mut e = Extensions::default();
    e.insert::<Box<dyn MediaSource>>(source);
    e.insert::<Box<dyn IdleSource>>(idle_source);
    e.insert(HomeLayoutWatch(home_rx));
    if let Some(k) = o.kind {
        e.insert(InjectedSourceKind(k));
    }
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config,
            config_path: private.config_path(),
            connector,
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: e,
        },
        &private,
    );
    let h = service.handle();
    T {
        t: Harness {
            sim,
            service: Some(service),
            h,
            sd,
            store,
            private,
        },
        src,
        idle,
        home,
    }
}

fn plain() -> T {
    start(Opts::default(), |_| {})
}

fn feature(t: &T) -> &MediaFeature {
    t.h.feature::<MediaFeature>().unwrap()
}

fn states(t: &T) -> Vec<Received> {
    simmedia::states(&t.sim)
}

fn count(t: &T, (c, m): (u8, u16)) -> u64 {
    t.sim.with(|s| s.count(c, m))
}

async fn call(t: &T, method: &str, params: Value) -> Result<Value, m80_ipc::rpc::ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &T) -> Media {
    serde_json::from_value(call(t, "media.get", json!({})).await.unwrap()).unwrap()
}

/// Waits until `media.get` satisfies `pred`.
async fn media_until(t: &T, what: &str, pred: impl Fn(&Media) -> bool) -> Media {
    timeout(S(300), async {
        loop {
            let m = get(t).await;
            if pred(&m) {
                return m;
            }
            sleep(MS(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for: {what}"))
}

/// Waits until the device has received more than `n` STATEs; returns the new ones.
async fn new_states(t: &T, n: usize) -> Vec<Received> {
    t.sim_until("a STATE", move |s| {
        s.ext_ref::<simmedia::MediaState>()
            .is_some_and(|m| m.states.len() > n)
    })
    .await;
    states(t)[n..].to_vec()
}

/// Waits for a STATE matching `pred` (any so far counts).
async fn state_where(t: &T, what: &str, pred: impl Fn(&Received) -> bool) -> Received {
    t.sim_until(what, |s| {
        s.ext_ref::<simmedia::MediaState>()
            .is_some_and(|m| m.states.iter().any(&pred))
    })
    .await;
    states(t).into_iter().find(|r| pred(r)).unwrap()
}

/// Linked, the handshake's STATE received, and past the "at once" window of the handshake.
async fn ready(t: &T) -> usize {
    t.linked(1).await;
    new_states(t, 0).await;
    sleep(S(3)).await;
    states(t).len()
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/media/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// A channel 8 vector's payload.
fn vector(name: &str) -> Vec<u8> {
    let v = fixture("vectors.json");
    let hex = v
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("no vector {name}"))["payload_hex"]
        .as_str()
        .unwrap()
        .to_owned();
    m80_proto::from_hex(&hex).unwrap()
}

// ---- sessions

fn song(title: &str) -> NowPlaying {
    NowPlaying {
        app_id: Some("com.apple.Music".into()),
        playing: Some(true),
        title: Some(title.into()),
        artist: Some("Marconi Union".into()),
        album: Some("Weightless".into()),
        timeline: Some(Timeline {
            duration_ms: 480_000,
            position_ms: 61_000,
            at_unix_ms: T0,
            rate: 1.0,
        }),
        artwork: None,
        metadata: true,
        can: None,
    }
}

/// `n` reported `k` ms later, `extra` ms off the steady position.
fn later(n: &NowPlaying, k: u64, extra: i64) -> NowPlaying {
    let mut n = n.clone();
    let tl = n.timeline.as_mut().unwrap();
    tl.position_ms = (tl.position_ms as i64 + k as i64 + extra) as u64;
    tl.at_unix_ms += k;
    n
}

fn with_art(n: NowPlaying, a: &Artwork) -> NowPlaying {
    NowPlaying {
        artwork: Some(a.clone()),
        ..n
    }
}

fn can(previous: bool, play_pause: bool, next: bool) -> Option<Can> {
    Some(Can {
        previous,
        play_pause,
        next,
    })
}

fn live_stream() -> NowPlaying {
    NowPlaying {
        app_id: Some("Chrome".into()),
        playing: Some(true),
        title: Some("Night radio – live".into()),
        artist: Some("Radio Café".into()),
        album: None,
        timeline: None,
        artwork: None,
        metadata: true,
        can: can(false, true, false),
    }
}

// ---- pictures

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn png_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut c = ty.to_vec();
    c.extend(data);
    out.extend(&c);
    out.extend(crc32(&c).to_be_bytes());
}

/// An RGB PNG (stored deflate blocks).
fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            raw.extend(f(x, y));
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = b.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut s) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65_521;
        s = (s + a) % 65_521;
    }
    z.extend(((s << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &z);
    png_chunk(&mut out, b"IEND", &[]);
    out
}

/// A distinct artwork per `seed`.
fn art(seed: u8) -> Artwork {
    let bytes = png(40, 30, |x, y| {
        [
            (x as u8).wrapping_mul(6).wrapping_add(seed),
            (y as u8) * 8,
            seed,
        ]
    });
    Artwork {
        id: format!("art-{seed}"),
        mime: Some("image/png".into()),
        bytes: bytes.into(),
    }
}

/// The card's host path of a device file.
fn card_path(root: &Path, sha: &[u8; 32]) -> PathBuf {
    root.join(device_path(sha).trim_start_matches('/'))
}

/// Puts `a`'s two processed files on the card, as an earlier session would have.
fn put_on_card(t: &T, a: &Artwork) -> Processed {
    let p = process(&a.bytes).unwrap();
    for (sha, bytes) in p.files() {
        let path = card_path(t.sim.root(), &sha);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    p
}

/// Runs `f` on every change of the simulator's state (until aborted).
fn observe(
    sim: &Sim,
    f: impl Fn(&SimState) + Send + Sync + 'static,
) -> tokio::task::JoinHandle<()> {
    let sim = sim.clone();
    tokio::spawn(async move {
        sim.wait_until(move |s| {
            f(s);
            false
        })
        .await;
    })
}

/// The `media` notifications received so far on `rx`.
fn drain(rx: &mut tokio::sync::broadcast::Receiver<Media>) -> Vec<Media> {
    let mut v = Vec::new();
    while let Ok(m) = rx.try_recv() {
        v.push(m);
    }
    v
}

fn occupy_files_channel(sim: &Sim) {
    sim.update(|s| {
        s.sd.keep_xfers_on_hello = true;
        for i in 0..m80_sim::sd::MAX_XFERS {
            let req = m80_proto::chan::files::WriteBegin {
                path: format!("/busy{i}"),
                size: 4,
                sha256: [0; 32],
            };
            s.sd.write_begin(&req, 4096).unwrap();
        }
    });
}

// ---------------------------------------------------------------------------------------------
// timing (README "Track identity and when STATE is sent")

#[tokio::test(start_paused = true)]
async fn a_new_track_whose_files_are_on_the_card_is_sent_once_full_within_500_ms() {
    let t = plain();
    let a = art(1);
    let p = put_on_card(&t, &a);
    let n = ready(&t).await;
    let t0 = Instant::now();
    t.src.set(Some(with_art(song("One"), &a)));
    let first = new_states(&t, n).await;
    sleep(S(3)).await;
    let all = states(&t)[n..].to_vec();
    assert_eq!(all.len(), 1, "sent once: {all:?}");
    assert_eq!(first[0].state.form, Form::Full);
    assert!(first[0].at - t0 < MS(500), "{:?}", first[0].at - t0);
    assert_eq!(first[0].state.cover, Some(p.cover.sha256));
    assert_eq!(first[0].state.bg, Some(p.bg.sha256));
    // a file a STAT shows present is not uploaded
    assert_eq!(count(&t, (2, fm::WRITE_BEGIN)), 0);
    assert!(count(&t, (2, fm::STAT)) >= 2);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn without_artwork_a_new_track_is_sent_at_500_ms_as_no_artwork() {
    let t = plain();
    let n = ready(&t).await;
    let t0 = Instant::now();
    t.src.set(Some(song("Two")));
    let s = new_states(&t, n).await;
    let dt = s[0].at - t0;
    assert!((MS(500)..MS(520)).contains(&dt), "{dt:?}");
    let st = &s[0].state;
    assert_eq!(st.form, Form::NoArtwork);
    assert_eq!(
        (st.title.as_deref(), st.source.as_deref(), st.app.as_deref()),
        (Some("Two"), Some("MUSIC"), Some("Music"))
    );
    assert_eq!(
        (st.dur_ms, st.pos_ms, st.ts_ms, st.rate),
        (Some(480_000), Some(61_000), Some(T0), Some(1000))
    );
    assert_eq!((st.cover, st.bg, st.can.clone()), (None, None, None));
    sleep(S(3)).await;
    assert_eq!(states(&t).len(), n + 1);
    assert_eq!(get(&t).await.why.as_deref(), Some("no_artwork"));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn late_artwork_gives_one_full_state_after_its_uploads_and_a_second_artwork_none() {
    let t = plain();
    let n = ready(&t).await;
    // every upload's path in the order it began, and the files at the moment a full STATE arrived
    let begun: Arc<Mutex<Vec<String>>> = Arc::default();
    let at_full: Arc<Mutex<Option<bool>>> = Arc::default();
    let (b2, f2, root) = (begun.clone(), at_full.clone(), t.sim.root().to_path_buf());
    let obs = observe(&t.sim, move |s| {
        for (_, path, _) in s.sd.xfer_offsets() {
            let mut b = b2.lock().unwrap();
            if !b.contains(&path) {
                b.push(path);
            }
        }
        let full = s.ext_ref::<simmedia::MediaState>().and_then(|m| {
            m.states
                .iter()
                .find(|r| r.state.form == Form::Full)
                .map(|r| r.state.clone())
        });
        let mut f = f2.lock().unwrap();
        if let (Some(st), None) = (full, f.as_ref()) {
            let on_card = [st.cover.unwrap(), st.bg.unwrap()]
                .iter()
                .all(|h| card_path(&root, h).is_file());
            *f = Some(on_card);
        }
    });
    let t0 = Instant::now();
    let two = song("Two");
    t.src.set(Some(two.clone()));
    let s = new_states(&t, n).await;
    assert_eq!(s[0].state.form, Form::NoArtwork);
    tokio::time::sleep_until(t0 + MS(1200)).await;
    let a = art(2);
    t.src.set(Some(with_art(later(&two, 1200, 0), &a)));
    let s = new_states(&t, n + 1).await;
    assert_eq!(s[0].state.form, Form::Full, "the late artwork");
    assert_eq!(s[0].state.track, states(&t)[n].state.track, "same track");
    assert_eq!(
        *at_full.lock().unwrap(),
        Some(true),
        "both files on the card first"
    );
    let p = process(&a.bytes).unwrap();
    assert_eq!(
        *begun.lock().unwrap(),
        [device_path(&p.cover.sha256), device_path(&p.bg.sha256)],
        "the cover's WRITE_BEGIN precedes the background's"
    );
    assert_eq!(count(&t, (2, fm::MKDIR)), 2, "/cache and /cache/media once");
    // a second artwork for the same track: nothing
    t.src.set(Some(with_art(later(&two, 3000, 0), &art(3))));
    sleep(S(5)).await;
    assert_eq!(states(&t).len(), n + 2);
    let m = get(&t).await;
    assert_eq!(m.form, "full");
    assert_eq!(
        m.now.unwrap().artwork.unwrap().cover,
        p.cover.hex(),
        "the track keeps its first artwork"
    );
    assert_eq!(count(&t, (2, fm::WRITE_BEGIN)), 2);
    obs.abort();
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn steady_playback_sends_nothing_a_seek_sends_one_a_drift_none() {
    let t = plain();
    let n = ready(&t).await;
    let one = song("One");
    t.src.set(Some(one.clone()));
    new_states(&t, n).await;
    let mut notes = feature(&t).subscribe_notes();
    // 60 s of steady playback, reported every second
    for k in 1..=60 {
        sleep(S(1)).await;
        t.src.set(Some(later(&one, k * 1000, 0)));
    }
    sleep(S(1)).await;
    assert_eq!(states(&t).len(), n + 1, "nothing is periodic");
    assert!(drain(&mut notes).is_empty(), "no notification per second");
    // a drift of 1 s: nothing
    t.src.set(Some(later(&one, 61_000, 1000)));
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n + 1);
    // a seek of 3 s: one STATE
    let t0 = Instant::now();
    t.src.set(Some(later(&one, 63_000, 3000)));
    let s = new_states(&t, n + 1).await;
    assert!(s[0].at - t0 >= MS(100), "coalesced 100 ms");
    assert_eq!(s[0].state.pos_ms, Some(61_000 + 63_000 + 3000));
    assert_eq!(s[0].state.ts_ms, Some(T0 + 63_000));
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n + 2);
    assert_eq!(drain(&mut notes).len(), 1, "one notification for the seek");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_session_gap_of_4_s_sends_no_absent_of_6_s_one_absent_at_5_s() {
    let t = plain();
    let n = ready(&t).await;
    let one = song("One");
    t.src.set(Some(one.clone()));
    new_states(&t, n).await;
    t.src.set(None);
    sleep(S(4)).await;
    t.src.set(Some(later(&one, 4000, 0)));
    sleep(S(3)).await;
    assert_eq!(states(&t).len(), n + 1, "a gap of 4 s: no absent");
    let g = Instant::now();
    t.src.set(None);
    sleep(S(6)).await;
    let s = states(&t)[n + 1..].to_vec();
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(s[0].state, State::absent());
    let dt = s[0].at - g;
    assert!((S(5)..S(5) + MS(20)).contains(&dt), "{dt:?}");
    assert_eq!(get(&t).await.why.as_deref(), Some("nothing_playing"));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_change_of_can_alone_sends_one_state_after_100_ms_and_one_notification() {
    let t = plain();
    let n = ready(&t).await;
    let one = NowPlaying {
        can: can(true, true, true),
        ..song("One")
    };
    t.src.set(Some(one.clone()));
    let s = new_states(&t, n).await;
    assert_eq!(
        s[0].state.can.as_deref(),
        Some(&["previous".to_string(), "play_pause".into(), "next".into()][..])
    );
    sleep(S(1)).await;
    let mut notes = feature(&t).subscribe_notes();
    let t0 = Instant::now();
    let limited = NowPlaying {
        can: can(false, true, false),
        ..one.clone()
    };
    t.src.set(Some(limited.clone()));
    let s = new_states(&t, n + 1).await;
    let dt = s[0].at - t0;
    assert!((MS(100)..MS(120)).contains(&dt), "{dt:?}");
    assert_eq!(
        s[0].state.can.as_deref(),
        Some(&["play_pause".to_string()][..])
    );
    assert_eq!(
        s[0].state.track,
        states(&t)[n].state.track,
        "can is not part of the identity"
    );
    sleep(S(1)).await;
    let got = drain(&mut notes);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        got[0].now.as_ref().unwrap().can.as_deref(),
        Some(&["play_pause".to_string()][..])
    );
    // the same can reported again (Windows' 2 s re-read): nothing
    t.src.set(Some(later(&limited, 2000, 0)));
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n + 2);
    assert!(drain(&mut notes).is_empty());
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// can (decision M13)

#[tokio::test(start_paused = true)]
async fn can_is_sent_as_the_contract_vectors_in_every_form_but_absent() {
    let t = plain();
    ready(&t).await;
    // tracks 1 to 7
    for i in 1..=7 {
        t.src.set(Some(song(&format!("filler {i}"))));
    }
    // track 8: the live stream offering play/pause only (`media_state_can_req`)
    t.src.set(Some(live_stream()));
    let s8 = state_where(&t, "track 8", |r| r.state.track == Some(8)).await;
    assert_eq!(s8.state.encode(), vector("media_state_can_req"));
    // track 9: an app offering no button, transport only (`media_state_can_empty_req`)
    t.src.set(Some(NowPlaying {
        can: can(false, false, false),
        ..NowPlaying::presence("com.spotify.client")
    }));
    let s9 = state_where(&t, "track 9", |r| r.state.track == Some(9)).await;
    assert_eq!(s9.state.encode(), vector("media_state_can_empty_req"));
    // no `can` when the source cannot tell
    t.src.set(Some(song("macOS")));
    let s10 = state_where(&t, "track 10", |r| r.state.track == Some(10)).await;
    assert_eq!(s10.state.can, None);
    assert!(!s10.state.encode().windows(3).any(|w| w == b"can"));
    // the full form carries it too
    let a = art(4);
    put_on_card(&t, &a);
    t.src.set(Some(NowPlaying {
        can: can(true, true, true),
        ..with_art(song("full"), &a)
    }));
    let s11 = state_where(&t, "track 11", |r| r.state.track == Some(11)).await;
    assert_eq!(s11.state.form, Form::Full);
    assert_eq!(s11.state.can.as_ref().map(Vec::len), Some(3));
    // never with absent
    let n = states(&t).len();
    t.src
        .set_capability(Capability::unavailable(reason::NOT_SUPPORTED));
    let s = new_states(&t, n).await;
    assert_eq!(s[0].state, State::absent());
    assert_eq!(s[0].state.encode(), vector("media_state_absent_req"));
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// uploads

#[tokio::test(start_paused = true)]
async fn a_new_session_stats_again_and_uploads_nothing_known() {
    let t = plain();
    ready(&t).await;
    let a = art(5);
    t.src.set(Some(with_art(song("One"), &a)));
    state_where(&t, "full", |r| r.state.form == Form::Full).await;
    let (stats, begins) = (count(&t, (2, fm::STAT)), count(&t, (2, fm::WRITE_BEGIN)));
    assert_eq!(begins, 2);
    // a new session (the keyboard restarts): the current state at once, STATs again, no upload
    t.sim.restart();
    t.linked(2).await;
    state_where(&t, "full in the new session", |r| {
        r.hello == 2 && r.state.form == Form::Full
    })
    .await;
    let second: Vec<_> = states(&t).into_iter().filter(|r| r.hello == 2).collect();
    assert_ne!(
        second[0].state.form,
        Form::Absent,
        "the current state at once"
    );
    assert_eq!(count(&t, (2, fm::STAT)), stats + 2, "STAT again");
    assert_eq!(count(&t, (2, fm::WRITE_BEGIN)), begins, "nothing uploaded");
    assert_eq!(count(&t, (2, fm::MKDIR)), 2, "no MKDIR without an upload");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_busy_card_is_retried_every_1_s_and_given_up_after_10_s() {
    let t = plain();
    let n = ready(&t).await;
    occupy_files_channel(&t.sim);
    let t0 = Instant::now();
    t.src.set(Some(with_art(song("Busy"), &art(6))));
    // the texts go out on time
    let s = new_states(&t, n).await;
    assert_eq!(s[0].state.form, Form::NoArtwork);
    assert!(s[0].at - t0 <= MS(510));
    let m = media_until(&t, "artwork_failed", |m| {
        m.why.as_deref() == Some("artwork_failed")
    })
    .await;
    let waited = Instant::now() - t0;
    assert!((S(10)..S(11)).contains(&waited), "{waited:?}");
    assert_eq!(m.form, "no_artwork");
    assert_eq!(count(&t, (2, fm::WRITE_BEGIN)), 11, "every 1 s for 10 s");
    sleep(S(15)).await;
    assert_eq!(
        count(&t, (2, fm::WRITE_BEGIN)),
        11,
        "given up for this track"
    );
    assert!(states(&t)[n..].iter().all(|r| r.state.form != Form::Full));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn no_space_turns_artwork_off_until_the_next_handshake() {
    let t = start(Opts::default(), |c| c.sd_total = 100_000);
    let n = ready(&t).await;
    t.src.set(Some(with_art(song("Full card"), &art(7))));
    new_states(&t, n).await;
    media_until(&t, "artwork_failed", |m| {
        m.why.as_deref() == Some("artwork_failed")
    })
    .await;
    // another track: no upload is even tried
    let begins = count(&t, (2, fm::WRITE_BEGIN));
    t.src.set(Some(with_art(song("Other"), &art(8))));
    sleep(S(5)).await;
    assert_eq!(count(&t, (2, fm::WRITE_BEGIN)), begins);
    assert_eq!(get(&t).await.why.as_deref(), Some("artwork_failed"));
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// lock and privacy

#[tokio::test(start_paused = true)]
async fn locked_is_absent_at_once_and_unlocked_the_state_at_once() {
    let t = plain();
    let n = ready(&t).await;
    t.src.set(Some(song("One")));
    let first = new_states(&t, n).await[0].state.clone();
    let mut power =
        t.h.feature::<m80d::features::power::PowerFeature>()
            .unwrap()
            .subscribe_notes();
    async fn when(
        rx: &mut tokio::sync::broadcast::Receiver<m80_ipc::api::power::PowerNote>,
        state: &str,
    ) -> Instant {
        loop {
            if let Ok(m80_ipc::api::power::PowerNote::User(u)) = rx.recv().await {
                if u.state == state {
                    return Instant::now();
                }
            }
        }
    }
    t.idle.set_locked(true);
    let locked_at = timeout(S(60), when(&mut power, "locked")).await.unwrap();
    let s = new_states(&t, n + 1).await;
    assert_eq!(s[0].state, State::absent());
    assert!(s[0].at - locked_at < MS(20), "at once");
    let m = get(&t).await;
    assert_eq!(m.why.as_deref(), Some("locked"));
    assert!(m.now.is_some(), "the app still sees what plays");
    t.idle.set_locked(false);
    let active_at = timeout(S(60), when(&mut power, "active")).await.unwrap();
    let s = new_states(&t, n + 2).await;
    assert_eq!(s[0].state, first, "the state at once");
    assert!(s[0].at - active_at < MS(20));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn media_off_is_absent_at_once_with_the_source_stopped_and_on_starts_it_again() {
    let t = plain();
    let n = ready(&t).await;
    t.src.set(Some(song("One")));
    new_states(&t, n).await;
    assert_eq!((t.src.starts(), t.src.stops()), (1, 0));
    let t0 = Instant::now();
    t.home.send_modify(|l| l.media = false);
    let s = new_states(&t, n + 1).await;
    assert_eq!(s[0].state, State::absent());
    assert!(s[0].at - t0 < MS(20));
    assert_eq!(t.src.stops(), 1);
    assert!(!t.src.running(), "nothing is read while media is off");
    t.src.set(Some(song("Two"))); // not read
    sleep(S(3)).await;
    let m = get(&t).await;
    assert_eq!(
        (m.enabled, m.form.as_str(), m.why.as_deref()),
        (false, "absent", Some("off"))
    );
    assert!(m.now.is_none());
    assert_eq!(states(&t).len(), n + 2);
    // a command while off
    assert_eq!(
        simmedia::press(&t.sim, Cmd::Next).await.unwrap(),
        CommandRsp::failed("media is off")
    );
    let e = call(&t, "media.command", json!({"cmd": "next"}))
        .await
        .unwrap_err();
    assert_eq!(e.data.unwrap(), json!({"key": "cmd", "reason": "off"}));
    assert!(t.src.sent().is_empty());
    // on again: started, the current state at once
    let t1 = Instant::now();
    t.home.send_modify(|l| l.media = true);
    let s = new_states(&t, n + 2).await;
    assert_eq!(t.src.starts(), 2);
    assert_eq!(s[0].state.title.as_deref(), Some("Two"));
    assert!(s[0].at - t1 < MS(20), "at once, no hold");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_excluded_app_is_absent_and_its_commands_nothing_playing() {
    let t = start(
        Opts {
            config: "[media]\nexclude_apps = [\"com.spotify.client\"]\n".into(),
            ..Opts::default()
        },
        |_| {},
    );
    let n = ready(&t).await;
    t.src.set(Some(NowPlaying {
        title: Some("Secret".into()),
        metadata: true,
        artwork: Some(art(9)),
        ..NowPlaying::presence("com.spotify.client")
    }));
    sleep(S(3)).await;
    assert_eq!(states(&t).len(), n, "still absent: nothing sent");
    let m = get(&t).await;
    assert_eq!(
        (m.form.as_str(), m.why.as_deref()),
        ("absent", Some("excluded"))
    );
    assert!(m.now.is_none(), "never shown");
    assert_eq!(
        simmedia::press(&t.sim, Cmd::PlayPause).await.unwrap(),
        CommandRsp::failed("nothing playing")
    );
    assert!(t.src.sent().is_empty());
    assert_eq!(
        count(&t, (2, fm::WRITE_BEGIN)),
        0,
        "its artwork never leaves"
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn artwork_off_is_never_full_uploads_nothing_and_processes_nothing() {
    let t = start(
        Opts {
            config: "[media]\nartwork = false\n".into(),
            ..Opts::default()
        },
        |_| {},
    );
    let a = art(10);
    put_on_card(&t, &a);
    let n = ready(&t).await;
    let t0 = Instant::now();
    t.src.set(Some(with_art(song("One"), &a)));
    let s = new_states(&t, n).await;
    assert_eq!(s[0].state.form, Form::NoArtwork);
    assert!(s[0].at - t0 < MS(20), "nothing to wait for");
    sleep(S(5)).await;
    assert!(states(&t)[n..].iter().all(|r| r.state.form != Form::Full));
    assert_eq!(count(&t, (2, fm::STAT)), 0);
    assert_eq!(count(&t, (2, fm::WRITE_BEGIN)), 0);
    let m = get(&t).await;
    assert_eq!(m.why.as_deref(), Some("artwork_off"));
    assert!(m.now.unwrap().artwork.is_none(), "not processed");
    let e = call(&t, "media.artwork", json!({"kind": "cover"}))
        .await
        .unwrap_err();
    assert_eq!(e.data.unwrap()["reason"], "no_artwork");
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// device handling

#[tokio::test(start_paused = true)]
async fn a_device_without_media_or_with_max_frame_512_gets_no_state() {
    for small in [false, true] {
        let t = start(Opts::default(), |c| {
            if small {
                c.max_frame = 512;
            } else {
                c.caps.retain(|c| c != "media");
            }
        });
        t.linked(1).await;
        t.src.set(Some(with_art(song("One"), &art(11))));
        sleep(S(10)).await;
        assert_eq!(count(&t, STATE), 0, "small: {small}");
        assert_eq!(count(&t, (2, fm::STAT)), 0, "no upload either");
        assert!(get(&t).await.device.is_none());
        t.t.shutdown().await;
    }
}

#[tokio::test(start_paused = true)]
async fn one_state_in_flight_and_the_newest_after_its_answer() {
    let t = plain();
    let n = ready(&t).await;
    t.sim.set_faults(Faults {
        slow_requests: vec![(STATE.0, STATE.1, MS(1500))],
        ..Faults::default()
    });
    let one = song("One");
    t.src.set(Some(one.clone()));
    let first = new_states(&t, n).await[0].clone();
    // two changes while it is in flight
    sleep(MS(300)).await;
    t.src.set(Some(NowPlaying {
        playing: Some(false),
        ..later(&one, 300, 0)
    }));
    sleep(MS(300)).await;
    t.src.set(Some(NowPlaying {
        playing: Some(true),
        ..later(&one, 600, 5000)
    }));
    let s = new_states(&t, n + 1).await;
    assert!(s[0].at - first.at >= MS(1500), "after the answer");
    assert_eq!(s[0].state.playing, Some(true));
    assert_eq!(s[0].state.pos_ms, Some(61_000 + 600 + 5000), "the newest");
    sleep(S(5)).await;
    assert_eq!(
        states(&t).len(),
        n + 2,
        "the intermediate one is never sent"
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_state_without_answer_is_sent_again_10_s_later_if_nothing_changed() {
    let t = plain();
    let n = ready(&t).await;
    t.sim.set_faults(Faults {
        slow_requests: vec![(STATE.0, STATE.1, S(600))],
        ..Faults::default()
    });
    t.src.set(Some(song("One")));
    let first = new_states(&t, n).await[0].clone();
    // the link's retries (same seq) get no answer: 3 attempts, 2 s each
    sleep(S(7)).await;
    t.sim.set_faults(Faults::default());
    let s = new_states(&t, n + 1).await;
    let dt = s[0].at - first.at;
    assert!((S(16)..S(17)).contains(&dt), "{dt:?}");
    assert_eq!(s[0].state, first.state, "the newest, unchanged");
    media_until(&t, "accepted", |m| {
        m.device.as_ref().is_some_and(|d| d.form == "no_artwork")
    })
    .await;
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn every_handshake_sends_the_current_state() {
    let t = plain();
    let n = ready(&t).await;
    assert_eq!(
        states(&t)[0].state,
        State::absent(),
        "nothing plays at the first"
    );
    t.src.set(Some(song("One")));
    let s = new_states(&t, n).await;
    t.sim.drop_connection();
    t.linked(2).await;
    let again = new_states(&t, n + 1).await;
    assert_eq!(again[0].state, s[0].state);
    assert_eq!(again[0].hello, 2);
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// commands (through the simulated keyboard's buttons)

#[tokio::test(start_paused = true)]
async fn next_reaches_the_source_and_is_answered_ok() {
    let t = plain();
    ready(&t).await;
    t.src.set(Some(song("One")));
    sleep(S(1)).await;
    let r = simmedia::press(&t.sim, Cmd::Next).await.unwrap();
    assert_eq!(r, CommandRsp::ok());
    assert_eq!(r.encode(), vector("media_command_ok_rsp"));
    assert_eq!(t.src.sent(), [Command::Next]);
    // the other answers
    t.src.set_result(Err(SourceError::Refused("x".into())));
    assert_eq!(
        simmedia::press(&t.sim, Cmd::Previous).await.unwrap(),
        CommandRsp::failed("refused")
    );
    t.src.set_result(Err(SourceError::Unsupported));
    let r = simmedia::press(&t.sim, Cmd::Previous).await.unwrap();
    assert_eq!(r.encode(), vector("media_command_not_supported_rsp"));
    t.src.set_result(Err(SourceError::NoSession));
    assert_eq!(
        simmedia::press(&t.sim, Cmd::PlayPause)
            .await
            .unwrap()
            .encode(),
        vector("media_command_refused_rsp")
    );
    // a bad COMMAND: ERR 2 naming `cmd`
    let e = simmedia::press_raw(&t.sim, vec![0xa1, 0x63, b'c', b'm', b'd', 0x01])
        .await
        .unwrap_err();
    assert_eq!(
        e,
        LinkError::Remote {
            code: ErrorCode::BadPayload,
            msg: "cmd".into()
        }
    );
    assert_eq!(count(&t, COMMAND), 0, "COMMAND is never the host's request");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_repeated_seq_runs_once_and_gets_the_same_answer() {
    let t = plain();
    ready(&t).await;
    t.src.set(Some(song("One")));
    sleep(S(1)).await;
    // the host's first answer is lost on its way to the keyboard, which retries the same seq
    t.sim.set_faults(Faults {
        drop_rx_rate: 1.0,
        ..Faults::default()
    });
    let sim = t.sim.clone();
    let press = tokio::spawn(async move { simmedia::press(&sim, Cmd::Next).await });
    timeout(S(60), async {
        while t.src.sent().is_empty() {
            sleep(MS(1)).await;
        }
    })
    .await
    .unwrap();
    sleep(MS(100)).await;
    t.sim.set_faults(Faults::default());
    let r = press.await.unwrap().unwrap();
    assert_eq!(r, CommandRsp::ok(), "the retry gets the same answer");
    assert_eq!(t.src.sent(), [Command::Next], "run once");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn with_nothing_playing_the_source_is_not_called() {
    let t = plain();
    ready(&t).await;
    let r = simmedia::press(&t.sim, Cmd::PlayPause).await.unwrap();
    assert_eq!(r.encode(), vector("media_command_refused_rsp"));
    assert!(t.src.sent().is_empty());
    // the IPC path: the fixture's error
    let fx = fixture("ipc_media_command_error.json");
    let e = call(&t, "media.command", fx["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"]);
    assert!(t.src.sent().is_empty());
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_command_not_in_can_is_not_supported_without_calling_the_source() {
    let t = plain();
    ready(&t).await;
    t.src.set(Some(NowPlaying {
        can: can(false, true, false),
        ..song("Live")
    }));
    sleep(S(1)).await;
    let r = simmedia::press(&t.sim, Cmd::Next).await.unwrap();
    assert_eq!(r.encode(), vector("media_command_not_supported_rsp"));
    assert!(t.src.sent().is_empty());
    let fx = fixture("ipc_media_command_not_supported_error.json");
    let e = call(&t, "media.command", fx["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"]);
    assert!(t.src.sent().is_empty());
    // play_pause is offered
    assert_eq!(
        simmedia::press(&t.sim, Cmd::PlayPause).await.unwrap(),
        CommandRsp::ok()
    );
    assert_eq!(t.src.sent(), [Command::PlayPause]);
    t.t.shutdown().await;
}

/// Real time: the source really takes 3 s.
#[tokio::test]
async fn a_source_taking_3_s_is_no_reply_within_3_s() {
    let t = plain();
    t.linked(1).await;
    t.src.set(Some(song("Slow")));
    media_until(&t, "playing", |m| m.now.is_some()).await;
    t.src.set_delay(S(3));
    let t0 = std::time::Instant::now();
    let r = simmedia::press(&t.sim, Cmd::Next).await.unwrap();
    assert_eq!(r, CommandRsp::failed("no reply"));
    let took = t0.elapsed();
    assert!(took < S(3), "{took:?}");
    assert!(took >= MS(1900), "{took:?}");
    // the IPC path: -32002
    let e = call(&t, "media.command", json!({"cmd": "next"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, m80_ipc::rpc::code::TIMEOUT);
    t.t.shutdown().await;
}

/// Real time: commands run in arrival order, and one waiting behind a slow one is still answered
/// within 3 s of its arrival.
#[tokio::test]
async fn a_queued_command_is_still_answered_within_3_s() {
    let t = plain();
    t.linked(1).await;
    t.src.set(Some(song("Slow")));
    media_until(&t, "playing", |m| m.now.is_some()).await;
    t.src.set_delay(MS(1500));
    let t0 = std::time::Instant::now();
    let (a, b) = tokio::join!(
        simmedia::press(&t.sim, Cmd::Next),
        simmedia::press(&t.sim, Cmd::Previous)
    );
    let took = t0.elapsed();
    assert_eq!(a.unwrap(), CommandRsp::ok());
    assert_eq!(b.unwrap(), CommandRsp::failed("no reply"));
    assert!(took < S(3), "{took:?}");
    assert_eq!(t.src.sent(), [Command::Next, Command::Previous]);
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// IPC: every fixtures/ipc_media_*.json

/// `v` with the artwork hashes checked (64 hex digits) and replaced by the fixture's.
fn with_fixture_hashes(mut v: Value, fx: &Value) -> Value {
    if let Some(a) = v["now"]["artwork"].as_object_mut() {
        for k in ["cover", "background"] {
            let h = a[k].as_str().unwrap();
            assert!(
                h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()),
                "{h}"
            );
            a.insert(k.into(), fx["now"]["artwork"][k].clone());
        }
    }
    v
}

#[tokio::test(start_paused = true)]
async fn media_get_full_and_the_pause_notification_match_the_fixtures() {
    let t = start(
        Opts {
            kind: Some("macos"),
            ..Opts::default()
        },
        |_| {},
    );
    ready(&t).await;
    for i in 1..=6 {
        t.src.set(Some(song(&format!("filler {i}"))));
    }
    let a = art(12);
    let weightless = with_art(song("Weightless"), &a);
    t.src.set(Some(weightless.clone()));
    media_until(&t, "full on the keyboard", |m| {
        m.device.as_ref().is_some_and(|d| d.form == "full")
    })
    .await;
    let fx = fixture("ipc_media_get.json");
    assert_eq!(fx["params"], Value::Null);
    let v = call(&t, "media.get", Value::Null).await.unwrap();
    assert_eq!(with_fixture_hashes(v.clone(), &fx["result"]), fx["result"]);
    let typed: Media = serde_json::from_value(fx["result"].clone()).unwrap();
    assert_eq!(serde_json::to_value(&typed).unwrap(), fx["result"]);
    // paused 40 s later: the notification
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let task = feature(&t).subscribe(&t.h, "media", tx).unwrap();
    let on_subscribe: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
    assert_eq!(on_subscribe["method"], "media");
    assert_eq!(on_subscribe["params"], v, "sent on subscribe");
    t.src.set(Some(NowPlaying {
        playing: Some(false),
        timeline: Some(Timeline {
            duration_ms: 480_000,
            position_ms: 95_500,
            at_unix_ms: T0 + 40_000,
            rate: 0.0,
        }),
        ..weightless
    }));
    let n: Value =
        serde_json::from_str(&timeout(S(10), rx.recv()).await.unwrap().unwrap()).unwrap();
    let fx = fixture("ipc_media_notification.json");
    assert_eq!(with_fixture_hashes(n["params"].clone(), &fx), fx);
    sleep(S(5)).await;
    assert!(rx.try_recv().is_err(), "one notification per change");
    task.abort();
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn media_get_transport_matches_the_fixture() {
    let t = start(
        Opts {
            kind: Some("macos"),
            ..Opts::default()
        },
        |_| {},
    );
    ready(&t).await;
    for i in 1..=8 {
        t.src.set(Some(song(&format!("filler {i}"))));
    }
    t.src
        .set_capability(Capability::transport(reason::HELPER_DENIED));
    t.src.set(Some(NowPlaying::presence("com.spotify.client")));
    media_until(&t, "transport on the keyboard", |m| {
        m.device.as_ref().is_some_and(|d| d.form == "transport")
    })
    .await;
    let fx = fixture("ipc_media_get_transport.json");
    assert_eq!(
        call(&t, "media.get", Value::Null).await.unwrap(),
        fx["result"]
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn media_get_off_matches_the_fixture() {
    let t = start(
        Opts {
            kind: Some("macos"),
            media_on: false,
            ..Opts::default()
        },
        |_| {},
    );
    t.linked(1).await;
    media_until(&t, "absent on the keyboard", |m| m.device.is_some()).await;
    let fx = fixture("ipc_media_get_off.json");
    assert_eq!(
        call(&t, "media.get", Value::Null).await.unwrap(),
        fx["result"]
    );
    assert_eq!(t.src.starts(), 0, "the source never ran");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn media_get_unavailable_matches_the_fixture() {
    let t = start(
        Opts {
            kind: Some("none"),
            ..Opts::default()
        },
        |c| c.caps.retain(|c| c != "media"),
    );
    t.src
        .set_capability(Capability::unavailable(reason::NOT_SUPPORTED));
    t.linked(1).await;
    let fx = fixture("ipc_media_get_unavailable.json");
    let m = media_until(&t, "unavailable", |m| m.capability.level == "unavailable").await;
    assert_eq!(serde_json::to_value(&m).unwrap(), fx["result"]);
    // a command: -32003 with the capability's reason
    let e = call(&t, "media.command", json!({"cmd": "next"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, m80_ipc::rpc::code::UNSUPPORTED);
    assert_eq!(e.data.unwrap(), json!({"reason": "not_supported"}));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn media_get_can_matches_the_fixture() {
    let t = start(
        Opts {
            kind: Some("windows"),
            ..Opts::default()
        },
        |_| {},
    );
    ready(&t).await;
    for i in 1..=7 {
        t.src.set(Some(song(&format!("filler {i}"))));
    }
    t.src.set(Some(live_stream()));
    media_until(&t, "track 8 on the keyboard", |m| {
        m.device.as_ref().is_some_and(|d| d.track == 8)
    })
    .await;
    let fx = fixture("ipc_media_get_can.json");
    assert_eq!(
        call(&t, "media.get", Value::Null).await.unwrap(),
        fx["result"]
    );
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn media_command_matches_the_fixture() {
    let t = plain();
    ready(&t).await;
    t.src.set(Some(song("One")));
    sleep(S(1)).await;
    let fx = fixture("ipc_media_command.json");
    assert_eq!(
        call(&t, "media.command", fx["params"].clone())
            .await
            .unwrap(),
        fx["result"]
    );
    assert_eq!(t.src.sent(), [Command::Next]);
    for bad in [json!({}), json!({"cmd": "rewind"}), json!({"cmd": 3})] {
        let e = call(&t, "media.command", bad).await.unwrap_err();
        assert_eq!(e.code, m80_ipc::rpc::code::INVALID_PARAMS);
        assert_eq!(e.data.unwrap(), json!({"key": "cmd"}));
    }
    t.t.shutdown().await;
}

/// Width and height from a PNG's IHDR.
fn png_size(png: &[u8]) -> (u32, u32) {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[12..16], b"IHDR");
    (
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
    )
}

fn b64(text: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let t = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::new();
    for c in t.chunks(4) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &x)| n | (u32::from(val(x)) << (18 - 6 * i)));
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    out
}

#[tokio::test(start_paused = true)]
async fn media_artwork_matches_the_fixtures_and_takes_sizes_16_to_480() {
    let t = plain();
    let n = ready(&t).await;
    // no artwork: the fixture's error
    t.src.set(Some(song("No art")));
    new_states(&t, n).await;
    let fx = fixture("ipc_media_artwork_error.json");
    let e = call(&t, "media.artwork", fx["params"].clone())
        .await
        .unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"]);
    // with artwork
    t.src.set(Some(with_art(song("Art"), &art(13))));
    media_until(&t, "processed", |m| {
        m.now.as_ref().is_some_and(|n| n.artwork.is_some())
    })
    .await;
    let fx = fixture("ipc_media_artwork.json");
    let r = call(&t, "media.artwork", fx["params"].clone())
        .await
        .unwrap();
    assert_eq!((&r["w"], &r["h"]), (&fx["result"]["w"], &fx["result"]["h"]));
    assert_eq!(png_size(&b64(r["png_base64"].as_str().unwrap())), (84, 84));
    assert_eq!(
        png_size(&b64(fx["result"]["png_base64"].as_str().unwrap())),
        (84, 84)
    );
    for (kind, size, want) in [
        ("cover", None, 84u32),
        ("background", None, 480),
        ("background", Some(16), 16),
        ("cover", Some(480), 480),
    ] {
        let mut p = json!({ "kind": kind });
        if let Some(s) = size {
            p["size"] = json!(s);
        }
        let r = call(&t, "media.artwork", p).await.unwrap();
        assert_eq!(
            (r["w"].as_u64(), r["h"].as_u64()),
            (Some(u64::from(want)), Some(u64::from(want)))
        );
        assert_eq!(
            png_size(&b64(r["png_base64"].as_str().unwrap())),
            (want, want)
        );
    }
    for (p, key) in [
        (json!({"kind": "cover", "size": 15}), "size"),
        (json!({"kind": "cover", "size": 481}), "size"),
        (json!({"kind": "cover", "size": "big"}), "size"),
        (json!({"kind": "poster"}), "kind"),
        (json!({}), "kind"),
    ] {
        let e = call(&t, "media.artwork", p).await.unwrap_err();
        assert_eq!(e.code, m80_ipc::rpc::code::INVALID_PARAMS);
        assert_eq!(e.data.unwrap()["key"], key);
    }
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// two computers (KVM)

const MAC_A: &str = "000102030405060708090a0b0c0d0e0f";
const MAC_B: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";

/// The simulator's connector, refusing while `open` is false (the KVM switched to the other
/// computer).
fn gated(sim: &Sim, open: Arc<AtomicBool>) -> Arc<dyn Connector> {
    let inner = sim.connector();
    Arc::new(FnConnector::new("sim://kvm", move || {
        let (inner, open) = (inner.clone(), open.clone());
        Box::pin(async move {
            if !open.load(Ordering::SeqCst) {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionRefused,
                    "switched away",
                ));
            }
            inner.connect().await
        }) as m80_link::BoxFuture<'static, io::Result<BoxTransport>>
    }))
}

fn host_of(id: &str) -> Vec<u8> {
    m80_proto::from_hex(id).unwrap()
}

fn current_title(s: &SimState) -> Option<String> {
    s.ext_ref::<simmedia::MediaState>()
        .and_then(|m| m.current.as_ref())
        .and_then(|c| c.title.clone())
}

#[tokio::test(start_paused = true)]
async fn two_computers_each_send_their_own_state_and_the_unlinked_one_nothing() {
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let (open_a, open_b) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicBool::new(false)),
    );
    let a = start_on(
        Opts {
            host_id: Some(MAC_A),
            ..Opts::default()
        },
        sim.clone(),
        gated(&sim, open_a.clone()),
        tempfile::tempdir().unwrap(),
    );
    let b = start_on(
        Opts {
            host_id: Some(MAC_B),
            ..Opts::default()
        },
        sim.clone(),
        gated(&sim, open_b.clone()),
        sd,
    );
    a.src.set(Some(song("On A")));
    b.src.set(Some(song("On B")));
    a.linked(1).await;
    a.sim_until("A's track", |s| current_title(s).as_deref() == Some("On A"))
        .await;
    // the KVM switches to B: its HELLO discards A's state, B sends its own
    open_a.store(false, Ordering::SeqCst);
    open_b.store(true, Ordering::SeqCst);
    b.linked(1).await;
    let hello_b = sim.with(|s| s.hellos.len());
    b.sim_until("B's track", |s| current_title(s).as_deref() == Some("On B"))
        .await;
    // A, unlinked, sends nothing
    a.src.set(Some(song("Still on A")));
    sleep(S(10)).await;
    let after_b: Vec<Received> = simmedia::states(&sim)
        .into_iter()
        .filter(|r| r.hello >= hello_b)
        .collect();
    assert!(!after_b.is_empty());
    assert!(
        after_b
            .iter()
            .all(|r| r.host_id == Some(host_of(MAC_B))
                && r.state.title.as_deref() != Some("Still on A")),
        "{after_b:?}"
    );
    // back to A: its own current state after its handshake
    open_b.store(false, Ordering::SeqCst);
    open_a.store(true, Ordering::SeqCst);
    sim.drop_connection();
    a.linked(2).await;
    a.sim_until("A's current track", |s| {
        current_title(s).as_deref() == Some("Still on A")
    })
    .await;
    let last = simmedia::states(&sim).pop().unwrap();
    assert_eq!(last.host_id, Some(host_of(MAC_A)));
    b.t.shutdown().await;
    a.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the fake source end to end (`[media] source = "fake"`, the cross-stack tests' source)

/// Real time: the fake source's own thread polls its file every 200 ms.
#[tokio::test]
async fn the_fake_source_reads_its_file_and_records_commands() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fake.json");
    let art_path = dir.path().join("cover.png");
    std::fs::write(&art_path, &art(14).bytes[..]).unwrap();
    std::fs::write(
        &file,
        json!({"now": {
            "app_id": "com.apple.Music", "playing": true, "title": "Weightless",
            "artist": "Marconi Union",
            "timeline": {"duration_ms": 480000, "position_ms": 61000, "at_unix_ms": T0, "rate": 1.0},
            "artwork_path": art_path, "can": null
        }})
        .to_string(),
    )
    .unwrap();
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let connector: Arc<dyn Connector> = sim.connector();
    let store = tempfile::tempdir().unwrap();
    let mut config = Config::parse(
        &format!(
            "[media]\nsource = \"fake\"\nfake_file = \"{}\"\n",
            file.display()
        ),
        "fake test",
    )
    .unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let private = common::Private::new();
    let service = common::service(
        ServiceOptions {
            config,
            config_path: private.config_path(),
            connector,
            stats: Box::new(SyntheticSource::default()),
            devices: Arc::new(StaticLister(vec![])),
            plugin_host: Box::new(m80_plugin::NullPluginHost::default()),
            ipc_path: "test".into(),
            extensions: Extensions::default(),
        },
        &private,
    );
    let h = service.handle();
    let t = Harness {
        sim,
        service: Some(service),
        h,
        sd,
        store,
        private,
    };
    t.linked(1).await;
    t.sim_until("full from the fake file", |s| {
        s.ext_ref::<simmedia::MediaState>().is_some_and(|m| {
            m.current
                .as_ref()
                .is_some_and(|c| c.form == Form::Full && c.title.as_deref() == Some("Weightless"))
        })
    })
    .await;
    let m: Media =
        serde_json::from_value(m80d::ipc::dispatch(&t.h, "media.get", None).await.unwrap())
            .unwrap();
    assert_eq!(m.capability.source, "fake");
    assert_eq!(m.now.unwrap().can, None);
    assert_eq!(
        simmedia::press(&t.sim, Cmd::Next).await.unwrap(),
        CommandRsp::ok()
    );
    let mut cmds = file.clone().into_os_string();
    cmds.push(".commands");
    let cmds = PathBuf::from(cmds);
    let text = std::fs::read_to_string(&cmds).unwrap();
    let line: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(line["cmd"], "next");
    assert!(line["t_ms"].as_u64().unwrap() > T0 / 2);
    // `can` only play/pause: next is not supported and not recorded
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    v["now"]["can"] = json!(["play_pause"]);
    std::fs::write(&file, v.to_string()).unwrap();
    t.sim_until("can on the keyboard", |s| {
        s.ext_ref::<simmedia::MediaState>()
            .and_then(|m| m.current.as_ref())
            .is_some_and(|c| c.can.is_some())
    })
    .await;
    assert_eq!(
        simmedia::press(&t.sim, Cmd::Next).await.unwrap(),
        CommandRsp::failed("not supported")
    );
    assert_eq!(std::fs::read_to_string(&cmds).unwrap().lines().count(), 1);
    t.shutdown().await;
}
