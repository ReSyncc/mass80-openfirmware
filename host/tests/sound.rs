//! sound: the m80d feature against m80-sim's channel 9 with an injected fake source (paused Tokio time
//! unless noted). The service-lane acceptance tests of `docs/contracts/sound/README.md` ("Service"):
//! timing, requests, switches, the injection rule, IPC (every `fixtures/ipc_sound_*.json`), two
//! computers; plus the file-driven fake source end to end. The source is always a fake: no test
//! reads or changes the sound of this computer (the real source is reached only from `main.rs`).

mod common;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::Harness;
use m80_ipc::api::sound::Sound;
use m80_link::{BoxTransport, Connector, FnConnector, LinkError};
use m80_proto::chan::sound::{method as sm, Answer, State};
use m80_proto::msg::{ErrorCode, Message};
use m80_sim::chan::sound::{self as simsound, Received};
use m80_sim::{Faults, Sim, SimConfig, SimState};
use m80d::config::Config;
use m80d::features::home::HomeLayout;
use m80d::features::sound::source::{
    reason, Capability, Input, NoneSource, Request, Snapshot, SourceError, Transport,
};
use m80d::features::sound::testing::{hdmi, speakers, FakeSound};
use m80d::features::sound::{HomeLayoutWatch, InjectedSource, InjectedSourceKind, SoundFeature};
use m80d::stats::SyntheticSource;
use m80d::{Extensions, Feature, ServiceOptions, StaticLister};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep, timeout, Instant};

const S: fn(u64) -> Duration = Duration::from_secs;
const MS: fn(u64) -> Duration = Duration::from_millis;
const STATE: (u8, u16) = (9, 1);

// ---------------------------------------------------------------------------------------------
// harness

struct T {
    t: Harness,
    src: Arc<FakeSound>,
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
    snapshot: Snapshot,
    sound: bool,
    level_bar: bool,
    kind: Option<&'static str>,
    host_id: Option<&'static str>,
    /// Inject this source instead of a [`FakeSound`].
    source: Option<Arc<dyn m80d::features::sound::source::SoundSource>>,
    hold_first: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            config: String::new(),
            snapshot: speakers(),
            sound: true,
            level_bar: true,
            kind: None,
            host_id: None,
            source: None,
            hold_first: false,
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
    let mut config = Config::parse(&text, "sound test").unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let src = FakeSound::new(o.snapshot.clone());
    if o.hold_first {
        src.hold_next_start();
    }
    let (home, home_rx) = watch::channel(HomeLayout {
        sound: o.sound,
        sound_level: o.level_bar,
        ..HomeLayout::default()
    });
    let mut e = Extensions::default();
    e.insert(InjectedSource(o.source.unwrap_or_else(|| src.clone())));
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
        home,
    }
}

fn plain() -> T {
    start(Opts::default(), |_| {})
}

fn feature(t: &Harness) -> &SoundFeature {
    t.h.feature::<SoundFeature>().unwrap()
}

fn states(t: &Harness) -> Vec<Received> {
    simsound::states(&t.sim)
}

fn count(t: &Harness, (c, m): (u8, u16)) -> u64 {
    t.sim.with(|s| s.count(c, m))
}

async fn call(
    t: &Harness,
    method: &str,
    params: Value,
) -> Result<Value, m80_ipc::rpc::ErrorObject> {
    m80d::ipc::dispatch(&t.h, method, Some(params)).await
}

async fn get(t: &Harness) -> Sound {
    serde_json::from_value(call(t, "sound.get", json!({})).await.unwrap()).unwrap()
}

/// Waits until `sound.get` satisfies `pred`.
async fn sound_until(t: &Harness, what: &str, pred: impl Fn(&Sound) -> bool) -> Sound {
    timeout(S(300), async {
        loop {
            let s = get(t).await;
            if pred(&s) {
                return s;
            }
            sleep(MS(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for: {what}"))
}

/// Waits until the device has received more than `n` STATEs; returns the new ones.
async fn new_states(t: &Harness, n: usize) -> Vec<Received> {
    t.sim_until("a STATE", move |s| {
        s.ext_ref::<simsound::SoundState>()
            .is_some_and(|m| m.states.len() > n)
    })
    .await;
    states(t)[n..].to_vec()
}

/// Waits for the keyboard to show a state matching `pred`.
async fn shown_until(t: &Harness, what: &str, pred: impl Fn(&State) -> bool) -> State {
    t.sim_until(what, |s| {
        s.ext_ref::<simsound::SoundState>()
            .and_then(|m| m.current.as_ref())
            .is_some_and(&pred)
    })
    .await;
    simsound::current(&t.sim).unwrap()
}

/// Linked, the handshake's STATE received, and settled.
async fn ready(t: &Harness) -> usize {
    t.linked(1).await;
    new_states(t, 0).await;
    sleep(S(1)).await;
    states(t).len()
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/contracts/sound/fixtures")
        .join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// A channel 9 vector's payload.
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

/// The STATE a vector carries.
fn vector_state(name: &str) -> State {
    State::decode(&vector(name)).unwrap()
}

fn level(s: &mut Snapshot, v: f32) {
    s.output.as_mut().unwrap().volume = Some(v);
}

/// The fixtures' computer with the level bar's STATE: `sound_state_full_req`.
fn full_state() -> State {
    vector_state("sound_state_full_req")
}

// ---------------------------------------------------------------------------------------------
// timing (paused clock)

#[tokio::test(start_paused = true)]
async fn the_first_state_is_the_contract_vector() {
    let t = plain();
    t.linked(1).await;
    let s = new_states(&t, 0).await;
    assert_eq!(s[0].state, full_state());
    assert_eq!(s[0].state.encode(), vector("sound_state_full_req"));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_change_is_sent_once_after_100_ms() {
    let t = plain();
    let n = ready(&t).await;
    let t0 = Instant::now();
    t.src.update(|s| level(s, 0.6));
    let s = new_states(&t, n).await;
    let dt = s[0].at - t0;
    assert!((MS(100)..MS(120)).contains(&dt), "{dt:?}");
    assert_eq!(s[0].state.vol, Some(60));
    sleep(S(5)).await;
    assert_eq!(states(&t).len(), n + 1, "nothing periodic");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn three_changes_in_50_ms_give_one_state() {
    let t = plain();
    let n = ready(&t).await;
    let t0 = Instant::now();
    t.src.update(|s| level(s, 0.6));
    sleep(MS(25)).await;
    t.src.update(|s| level(s, 0.7));
    sleep(MS(25)).await;
    t.src.update(|s| s.mic_in_use = Some(true));
    let s = new_states(&t, n).await;
    assert!((MS(100)..MS(120)).contains(&(s[0].at - t0)));
    assert_eq!((s[0].state.vol, s[0].state.mic_use), (Some(70), Some(true)));
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n + 1);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_payload_sends_nothing() {
    let t = plain();
    let n = ready(&t).await;
    let mut notes = feature(&t).subscribe_notes();
    // 0.501 is 50 % too; the microphone's name is not part of STATE
    t.src.update(|s| level(s, 0.501));
    t.src
        .update(|s| s.input.as_mut().unwrap().name = "USB Microphone".into());
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n);
    // a change back within the window sends nothing either
    t.src.update(|s| level(s, 0.7));
    sleep(MS(30)).await;
    t.src.update(|s| level(s, 0.5));
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n);
    // but the app hears of the new name
    let mut names = Vec::new();
    while let Ok(s) = notes.try_recv() {
        names.push(s.input.map(|i| i.name));
    }
    assert!(names.contains(&Some("USB Microphone".into())), "{names:?}");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn every_handshake_sends_the_current_state_at_once() {
    let t = plain();
    let n = ready(&t).await;
    t.src
        .update(|s| s.output.as_mut().unwrap().muted = Some(true));
    let changed = new_states(&t, n).await[0].state.clone();
    assert_eq!(changed.muted, Some(true));
    t.sim.drop_connection();
    t.linked(2).await;
    let linked_at = Instant::now();
    let again = new_states(&t, n + 1).await;
    assert_eq!(again[0].state, changed);
    assert_eq!(again[0].hello, 2);
    assert!(again[0].at - linked_at < MS(20), "at once");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_source_that_reports_late_gives_off_at_1_s_then_the_state() {
    let t = start(
        Opts {
            hold_first: true,
            ..Opts::default()
        },
        |_| {},
    );
    t.linked(1).await;
    let linked_at = Instant::now();
    let s = new_states(&t, 0).await;
    let dt = s[0].at - linked_at;
    assert!((MS(990)..MS(1020)).contains(&dt), "{dt:?}");
    assert_eq!(s[0].state, State::off());
    assert_eq!(get(&t).await.capability.level, "unknown");
    sleep(S(3)).await;
    assert_eq!(states(&t).len(), 1);
    let t0 = Instant::now();
    t.src.release();
    let s = new_states(&t, 1).await;
    assert!(s[0].at - t0 < MS(20), "the real state at once");
    assert_eq!(s[0].state, full_state());
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn one_state_in_flight_and_the_newest_after_its_answer() {
    let t = plain();
    let n = ready(&t).await;
    t.sim.set_faults(Faults {
        slow_requests: vec![(STATE.0, STATE.1, MS(500))],
        ..Faults::default()
    });
    t.src.update(|s| level(s, 0.6));
    let first = new_states(&t, n).await[0].clone();
    sleep(MS(100)).await;
    t.src.update(|s| level(s, 0.7));
    sleep(MS(100)).await;
    t.src.update(|s| level(s, 0.8));
    let s = new_states(&t, n + 1).await;
    let dt = s[0].at - first.at;
    assert!((MS(500)..MS(520)).contains(&dt), "after the answer: {dt:?}");
    assert_eq!(s[0].state.vol, Some(80), "the newest");
    sleep(S(3)).await;
    assert_eq!(states(&t).len(), n + 2, "70 is never sent");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_state_without_answer_is_sent_again_10_s_later() {
    let t = plain();
    let n = ready(&t).await;
    t.sim.set_faults(Faults {
        slow_requests: vec![(STATE.0, STATE.1, S(600))],
        ..Faults::default()
    });
    t.src.update(|s| level(s, 0.6));
    let first = new_states(&t, n).await[0].clone();
    // the link's retries (same seq) get no answer: 3 attempts, 2 s each
    sleep(S(7)).await;
    t.sim.set_faults(Faults::default());
    let s = new_states(&t, n + 1).await;
    let dt = s[0].at - first.at;
    assert!((S(16)..S(17)).contains(&dt), "{dt:?}");
    assert_eq!(s[0].state, first.state, "the newest, unchanged");
    sound_until(&t, "accepted", |s| s.device.as_ref().is_some_and(|d| d.on)).await;
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_keyboard_without_sound_gets_no_state() {
    let t = start(Opts::default(), |c| c.caps.retain(|c| c != "sound"));
    t.linked(1).await;
    sleep(S(3)).await;
    t.src.update(|s| level(s, 0.2));
    sleep(S(2)).await;
    assert_eq!(count(&t, STATE), 0);
    let s = get(&t).await;
    assert_eq!(s.device, None);
    assert_eq!(
        s.output.unwrap().volume,
        Some(20),
        "the computer is still read"
    );
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// requests (through the simulated keyboard's panel)

#[tokio::test(start_paused = true)]
async fn each_request_reaches_the_source_and_is_answered_with_its_read_back() {
    let t = plain();
    ready(&t).await;
    let a = simsound::set_volume(&t.sim, 35).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_volume_rsp"));
    let a = simsound::set_mute(&t.sim, true).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_mute_rsp"));
    let a = simsound::set_mic_mute(&t.sim, true).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_mic_mute_rsp"));
    assert_eq!(
        t.src.applied(),
        [
            Request::Volume(35),
            Request::Mute(true),
            Request::MicMute(true)
        ]
    );
    // the volume also unmutes (S6)
    let a = simsound::set_volume(&t.sim, 50).await.unwrap();
    assert_eq!((a.vol, a.muted), (Some(50), Some(false)));
    // a computer that quantises: 37 → 38
    t.src.set_quantum(Some(1.0 / 16.0));
    let a = simsound::set_volume(&t.sim, 37).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_volume_quantised_rsp"));
    let s = shown_until(&t, "38 on the keyboard", |s| s.vol == Some(38)).await;
    assert_eq!(s.mic_muted, Some(true));
    sound_until(&t, "five answered", |s| {
        s.device.as_ref().is_some_and(|d| d.requests == 5)
    })
    .await;
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn controls_the_output_lacks_are_refused_as_the_vectors() {
    let t = start(
        Opts {
            snapshot: Snapshot {
                input: None,
                ..hdmi()
            },
            ..Opts::default()
        },
        |_| {},
    );
    ready(&t).await;
    let a = simsound::set_volume(&t.sim, 60).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_volume_refused_rsp"));
    let a = simsound::set_mute(&t.sim, false).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_mute_refused_rsp"));
    let a = simsound::set_mic_mute(&t.sim, false).await.unwrap();
    assert_eq!(a.encode(), vector("sound_set_mic_mute_refused_rsp"));
    // the keyboard was told: no vol, no muted, no microphone
    let s = simsound::current(&t.sim).unwrap();
    assert_eq!((s.vol, s.muted, s.mic), (None, None, Some(false)));
    assert_eq!(s.name.as_deref(), Some("LG HDR 4K"));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn each_source_error_is_its_reason() {
    let t = plain();
    ready(&t).await;
    for (e, r) in [
        (SourceError::NoOutput, "no output"),
        (SourceError::NoVolumeControl, "no volume control"),
        (SourceError::NoMuteControl, "no mute control"),
        (SourceError::NoMicrophone, "no microphone"),
        (
            SourceError::Refused("kAudioHardwareBadDeviceError".into()),
            "not accepted",
        ),
        (SourceError::Unsupported, "not supported"),
    ] {
        t.src.set_error(Some(e.clone()));
        let a = simsound::set_mute(&t.sim, true).await.unwrap();
        assert_eq!(a, Answer::failed(r), "{e:?}");
    }
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_answer_is_never_older_than_a_state_sent_after_it() {
    let t = plain();
    let n = ready(&t).await;
    for v in [35u32, 64, 12, 99] {
        let a = simsound::set_volume(&t.sim, v).await.unwrap();
        let answered = Instant::now();
        assert_eq!(a.vol, Some(v));
        sleep(MS(300)).await;
        for r in states(&t).iter().filter(|r| r.at >= answered) {
            assert_eq!(r.state.vol, Some(v), "a STATE after the answer of {v}");
        }
    }
    assert!(states(&t).len() > n);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_repeated_seq_applies_once_and_gets_the_same_answer() {
    let t = plain();
    ready(&t).await;
    // the host's first answer is lost on its way to the keyboard, which retries the same seq
    t.sim.set_faults(Faults {
        drop_rx_rate: 1.0,
        ..Faults::default()
    });
    let sim = t.sim.clone();
    let ask = tokio::spawn(async move { simsound::set_volume(&sim, 35).await });
    timeout(S(60), async {
        while t.src.applied().is_empty() {
            sleep(MS(1)).await;
        }
    })
    .await
    .unwrap();
    sleep(MS(100)).await;
    t.sim.set_faults(Faults::default());
    let a = ask.await.unwrap().unwrap();
    assert_eq!(
        a.encode(),
        vector("sound_set_volume_rsp"),
        "the retry's answer"
    );
    assert_eq!(t.src.applied(), [Request::Volume(35)], "applied once");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn bad_requests_are_err_2_naming_the_key() {
    let t = plain();
    ready(&t).await;
    let err = |code: ErrorCode, msg: &str| LinkError::Remote {
        code,
        msg: msg.into(),
    };
    for (m, payload, key) in [
        (
            sm::SET_VOLUME,
            vec![0xa1, 0x63, b'v', b'o', b'l', 0x18, 150],
            "vol",
        ),
        (sm::SET_VOLUME, vec![0xa0], "vol"),
        (
            sm::SET_VOLUME,
            vec![0xa1, 0x63, b'v', b'o', b'l', 0xf5],
            "vol",
        ),
        (
            sm::SET_MUTE,
            vec![0xa1, 0x65, b'm', b'u', b't', b'e', b'd', 0x01],
            "muted",
        ),
        (sm::SET_MIC_MUTE, vec![0xa0], "muted"),
    ] {
        let e = simsound::request_raw(&t.sim, m, payload).await.unwrap_err();
        assert_eq!(e, err(ErrorCode::BadPayload, key));
    }
    // the ERR payloads are the vectors'
    let ev = m80_proto::msg::ErrPayload::decode(&vector("sound_set_volume_err_vol")).unwrap();
    assert_eq!((ev.code, ev.msg.as_str()), (ErrorCode::BadPayload, "vol"));
    // STATE is the host's request, and an unknown method is unknown
    for m in [sm::STATE, 9] {
        let e = simsound::request_raw(&t.sim, m, vec![0xa0])
            .await
            .unwrap_err();
        assert_eq!(e, err(ErrorCode::UnknownMethod, "unknown method"));
    }
    assert!(t.src.applied().is_empty());
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn with_sound_off_requests_are_turned_off_in_app_and_the_source_not_called() {
    let t = start(
        Opts {
            sound: false,
            ..Opts::default()
        },
        |_| {},
    );
    ready(&t).await;
    let a = simsound::set_volume(&t.sim, 50).await.unwrap();
    // the contract's amendment of 2026-11-15: the frame `sound_set_off_rsp` keeps the earlier text
    assert_eq!(a, Answer::failed("turned off in app"));
    let old = Answer::decode(&vector("sound_set_off_rsp")).unwrap();
    assert_eq!(old, Answer::failed("sound is off"));
    assert_eq!(
        simsound::set_mic_mute(&t.sim, true).await.unwrap(),
        Answer::failed("turned off in app")
    );
    assert!(t.src.applied().is_empty());
    assert_eq!(t.src.starts(), 0, "nothing observed");
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_unavailable_capability_is_not_supported_without_calling_the_source() {
    let t = plain();
    ready(&t).await;
    t.src
        .set_capability(Capability::unavailable(reason::COREAUDIO_FAILED));
    shown_until(&t, "off on the keyboard", |s| !s.on).await;
    let a = simsound::set_volume(&t.sim, 50).await.unwrap();
    assert_eq!(a, Answer::failed("not supported"));
    assert!(t.src.applied().is_empty());
    let s = get(&t).await;
    assert_eq!(s.capability.level, "unavailable");
    assert_eq!(s.capability.reason.as_deref(), Some("coreaudio_failed"));
    assert_eq!((s.output, s.input), (None, None));
    // back: the state again
    t.src.set_capability(Capability::full());
    shown_until(&t, "on again", |s| s.on).await;
    t.t.shutdown().await;
}

/// Real time: the source really takes 1.5 s.
#[tokio::test]
async fn a_source_taking_1_5_s_is_no_reply_within_900_ms() {
    let t = plain();
    t.linked(1).await;
    shown_until(&t, "on", |s| s.on).await;
    t.src.set_delay(MS(1500));
    let t0 = std::time::Instant::now();
    let a = simsound::set_volume(&t.sim, 20).await.unwrap();
    let took = t0.elapsed();
    assert_eq!(a, Answer::failed("no reply"));
    assert!(took >= MS(790), "{took:?}");
    assert!(took < MS(900), "{took:?}");
    // the IPC path: -32002 (it waits behind the late apply, then gives up within its own 800 ms)
    let e = call(&t, "sound.set_volume", json!({"volume": 30}))
        .await
        .unwrap_err();
    assert_eq!(e.code, m80_ipc::rpc::code::TIMEOUT);
    t.t.shutdown().await;
}

/// Real time: requests run one at a time in arrival order; one waiting behind a slow one is still
/// answered within 900 ms of its arrival.
#[tokio::test]
async fn a_queued_request_is_still_answered_within_900_ms() {
    let t = plain();
    t.linked(1).await;
    shown_until(&t, "on", |s| s.on).await;
    t.src.set_delay(MS(600));
    let t0 = std::time::Instant::now();
    let (a, b) = tokio::join!(
        simsound::set_mute(&t.sim, true),
        simsound::set_mic_mute(&t.sim, true)
    );
    let took = t0.elapsed();
    assert_eq!(a.unwrap(), vector_answer("sound_set_mute_rsp"));
    assert_eq!(b.unwrap(), Answer::failed("no reply"));
    assert!(took < MS(950), "{took:?}");
    timeout(S(30), async {
        while t.src.applied().len() < 2 {
            sleep(MS(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        t.src.applied(),
        [Request::Mute(true), Request::MicMute(true)]
    );
    t.t.shutdown().await;
}

fn vector_answer(name: &str) -> Answer {
    Answer::decode(&vector(name)).unwrap()
}

// ---------------------------------------------------------------------------------------------
// switches

#[tokio::test(start_paused = true)]
async fn sound_off_is_off_at_once_with_the_source_stopped_and_on_starts_it_again() {
    let t = plain();
    let n = ready(&t).await;
    assert_eq!((t.src.starts(), t.src.running()), (1, true));
    let t0 = Instant::now();
    t.home.send_modify(|l| l.sound = false);
    let s = new_states(&t, n).await;
    assert!(s[0].at - t0 < MS(20), "at once");
    assert_eq!(s[0].state, State::off());
    assert_eq!(s[0].state.encode(), vector("sound_state_off_req"));
    assert_eq!((t.src.stops(), t.src.running()), (1, false));
    // changes on the computer are not observed
    t.src.update(|s| level(s, 0.9));
    sleep(S(2)).await;
    assert_eq!(states(&t).len(), n + 1);
    // on again: started, the state at once
    let t0 = Instant::now();
    t.home.send_modify(|l| l.sound = true);
    let s = new_states(&t, n + 1).await;
    assert!(s[0].at - t0 < MS(20), "at once");
    assert_eq!(s[0].state.vol, Some(90));
    assert_eq!(t.src.starts(), 2);
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_level_bar_switch_toggles_hud_only() {
    let t = plain();
    let n = ready(&t).await;
    t.home.send_modify(|l| l.sound_level = false);
    let s = new_states(&t, n).await;
    assert_eq!(
        s[0].state,
        State {
            hud: None,
            ..full_state()
        }
    );
    assert_eq!(t.src.starts(), 1, "the source keeps running");
    t.home.send_modify(|l| l.sound_level = true);
    let s = new_states(&t, n + 1).await;
    assert_eq!(s[0].state, full_state());
    // another Home change (media) sends nothing
    t.home.send_modify(|l| l.media = false);
    sleep(S(1)).await;
    assert_eq!(states(&t).len(), n + 2);
    t.t.shutdown().await;
}

/// The real seam: `home.set {"sound"}` through the home feature (no injected layout).
#[tokio::test(start_paused = true)]
async fn home_set_drives_the_switches() {
    let src = FakeSound::new(speakers());
    let mut e = Extensions::default();
    e.insert(InjectedSource(src.clone()));
    let t = common::start_ext(|_| {}, |_| {}, e);
    t.linked(1).await;
    shown_until(&t, "on", |s| s.on && s.hud == Some(true)).await;
    call(&t, "home.set", json!({"sound_level": false}))
        .await
        .unwrap();
    shown_until(&t, "no hud", |s| s.on && s.hud.is_none()).await;
    call(&t, "home.set", json!({"sound": false})).await.unwrap();
    shown_until(&t, "off", |s| !s.on).await;
    let s = get(&t).await;
    assert_eq!((s.enabled, s.level_bar), (false, false));
    assert!(!src.running());
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// which source runs

/// `main.rs` is the only caller of the sound feature's `platform_source()` (README "Which source
/// runs"): no other file names it through the `sound` module (a call or a `use`), and the module
/// itself never calls it.
#[test]
fn main_rs_is_the_only_caller_of_platform_source() {
    let qualified = concat!("sound::platform", "_source");
    let call = concat!("platform", "_source(");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let module = Path::new("crates/m80d/src/features/sound");
    let mut files = Vec::new();
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                if !matches!(name.as_str(), "target" | "node_modules" | ".git" | "dist") {
                    walk(&p, out);
                }
            } else if name.ends_with(".rs") {
                out.push(p);
            }
        }
    }
    walk(root, &mut files);
    let mut callers = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(root).unwrap();
        let text = std::fs::read_to_string(f).unwrap_or_default();
        for line in text.lines() {
            let l = line.trim_start();
            if l.starts_with("//") {
                continue;
            }
            let inside = rel.starts_with(module) && l.contains(call) && !l.contains("fn platform_");
            if l.contains(qualified) || inside {
                callers.push(rel.display().to_string());
            }
        }
    }
    assert_eq!(callers, ["crates/m80d/src/main.rs"], "{callers:?}");
}

#[tokio::test(start_paused = true)]
async fn without_an_injected_source_it_is_no_source() {
    let t = common::start(|_| {}, |_| {});
    t.linked(1).await;
    let s = new_states(&t, 0).await;
    assert_eq!(s[0].state, State::off());
    let s = get(&t).await;
    assert_eq!(s.capability.level, "unavailable");
    assert_eq!(s.capability.reason.as_deref(), Some("no_source"));
    assert_eq!(s.capability.source, "none");
    assert!(s.capability.message.is_some());
    assert_eq!(
        simsound::set_volume(&t.sim, 10).await.unwrap(),
        Answer::failed("not supported")
    );
    t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn source_none_wins_over_an_injected_source() {
    let t = start(
        Opts {
            config: "[sound]\nsource = \"none\"\n".into(),
            ..Opts::default()
        },
        |_| {},
    );
    t.linked(1).await;
    let s = new_states(&t, 0).await;
    assert_eq!(s[0].state, State::off());
    let s = get(&t).await;
    assert_eq!(
        (s.capability.reason.as_deref(), s.capability.source.as_str()),
        (Some("source_none"), "none")
    );
    assert_eq!(t.src.starts(), 0, "the injected source is not used");
    t.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// IPC: every fixtures/ipc_sound_*.json

/// The fixture's result, checked once the view has settled.
async fn assert_get_fixture(t: &Harness, name: &str) {
    let fx = fixture(name);
    let want: Sound = serde_json::from_value(fx["result"].clone()).unwrap();
    let s = sound_until(t, name, |s| *s == want).await;
    assert_eq!(serde_json::to_value(&s).unwrap(), fx["result"], "{name}");
}

fn mac(o: Opts) -> Opts {
    Opts {
        kind: Some("macos"),
        ..o
    }
}

#[tokio::test(start_paused = true)]
async fn sound_get_matches_the_fixtures() {
    let t = start(mac(Opts::default()), |_| {});
    t.linked(1).await;
    assert_get_fixture(&t, "ipc_sound_get.json").await;
    t.t.shutdown().await;

    let t = start(
        mac(Opts {
            snapshot: hdmi(),
            level_bar: false,
            ..Opts::default()
        }),
        |_| {},
    );
    t.linked(1).await;
    assert_get_fixture(&t, "ipc_sound_get_hdmi.json").await;
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn sound_get_off_reads_the_flags_once_per_call_and_nothing_else() {
    let t = start(
        mac(Opts {
            sound: false,
            ..Opts::default()
        }),
        |_| {},
    );
    t.linked(1).await;
    assert_get_fixture(&t, "ipc_sound_get_off.json").await;
    let reads = t.src.reads();
    get(&t).await;
    get(&t).await;
    assert_eq!(t.src.reads(), reads + 2, "one read per call");
    assert_eq!(t.src.starts(), 0, "no listener runs");
    // the flags follow the computer while off (an HDMI output now)
    t.src.set(hdmi());
    let s = get(&t).await;
    assert_eq!(
        (
            s.capability.volume,
            s.capability.mute,
            s.capability.microphone
        ),
        (Some(false), Some(false), Some(true))
    );
    assert_eq!((s.output, s.input), (None, None));
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn sound_get_unavailable_matches_the_fixture() {
    let t = start(
        Opts {
            source: Some(Arc::new(NoneSource(reason::NOT_SUPPORTED))),
            kind: Some("none"),
            ..Opts::default()
        },
        |c| c.caps.retain(|c| c != "sound"),
    );
    t.linked(1).await;
    assert_get_fixture(&t, "ipc_sound_get_unavailable.json").await;
    t.t.shutdown().await;
}

/// The fixture's error, as `dispatch` returns it.
async fn assert_error_fixture(t: &Harness, method: &str, name: &str) {
    let fx = fixture(name);
    let e = call(t, method, fx["params"].clone()).await.unwrap_err();
    assert_eq!(serde_json::to_value(&e).unwrap(), fx["error"], "{name}");
}

#[tokio::test(start_paused = true)]
async fn sound_set_matches_the_fixtures() {
    for (method, name) in [
        ("sound.set_volume", "ipc_sound_set_volume.json"),
        ("sound.set_mute", "ipc_sound_set_mute.json"),
        ("sound.set_mic_mute", "ipc_sound_set_mic_mute.json"),
    ] {
        let t = start(mac(Opts::default()), |_| {});
        t.linked(1).await;
        assert_get_fixture(&t, "ipc_sound_get.json").await;
        let fx = fixture(name);
        let r = call(&t, method, fx["params"].clone()).await.unwrap();
        assert_eq!(r, fx["result"], "{name}");
        t.t.shutdown().await;
    }
    // the errors
    let t = start(
        mac(Opts {
            snapshot: hdmi(),
            ..Opts::default()
        }),
        |_| {},
    );
    t.linked(1).await;
    sound_until(&t, "hdmi", |s| s.output.is_some()).await;
    assert_error_fixture(&t, "sound.set_volume", "ipc_sound_set_volume_error.json").await;
    t.src.set(Snapshot {
        input: None,
        ..hdmi()
    });
    sound_until(&t, "no microphone", |s| s.input.is_none()).await;
    assert_error_fixture(
        &t,
        "sound.set_mic_mute",
        "ipc_sound_set_mic_mute_error.json",
    )
    .await;
    t.home.send_modify(|l| l.sound = false);
    sound_until(&t, "off", |s| !s.enabled).await;
    assert_error_fixture(&t, "sound.set_volume", "ipc_sound_set_off_error.json").await;
    t.t.shutdown().await;

    let t = start(
        Opts {
            source: Some(Arc::new(NoneSource(reason::NOT_SUPPORTED))),
            ..Opts::default()
        },
        |_| {},
    );
    t.linked(1).await;
    sound_until(&t, "unavailable", |s| s.capability.level == "unavailable").await;
    assert_error_fixture(
        &t,
        "sound.set_volume",
        "ipc_sound_set_unavailable_error.json",
    )
    .await;
    // ill-typed params
    for (m, p, key) in [
        ("sound.set_volume", json!({"volume": 101}), "volume"),
        ("sound.set_volume", json!({"volume": "50"}), "volume"),
        ("sound.set_volume", json!({}), "volume"),
        ("sound.set_mute", json!({"muted": "yes"}), "muted"),
        ("sound.set_mic_mute", json!({}), "muted"),
    ] {
        let e = call(&t, m, p).await.unwrap_err();
        assert_eq!(e.code, m80_ipc::rpc::code::INVALID_PARAMS);
        assert_eq!(e.data.unwrap(), json!({ "key": key }), "{m}");
    }
    t.t.shutdown().await;
}

/// Subscribes to topic `sound` as the IPC server does for a connection.
fn subscribe(t: &Harness) -> (mpsc::Receiver<String>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel(256);
    let task = Feature::subscribe(feature(t), &t.h, "sound", tx).expect("topic sound");
    (rx, task)
}

async fn next_note(rx: &mut mpsc::Receiver<String>) -> Value {
    let line = timeout(S(60), rx.recv())
        .await
        .expect("a sound notification")
        .expect("open");
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["method"], "sound", "{v}");
    v["params"].clone()
}

#[tokio::test(start_paused = true)]
async fn notifications_on_subscribe_and_on_every_change_match_the_fixture() {
    let t = start(mac(Opts::default()), |_| {});
    t.linked(1).await;
    assert_get_fixture(&t, "ipc_sound_get.json").await;
    let (mut rx, task) = subscribe(&t);
    // on subscribe: the whole state
    assert_eq!(
        next_note(&mut rx).await,
        fixture("ipc_sound_get.json")["result"]
    );
    // three keyboard requests, a call starting: the fixture's notification
    simsound::set_volume(&t.sim, 50).await.unwrap();
    simsound::set_mic_mute(&t.sim, false).await.unwrap();
    simsound::set_mute(&t.sim, true).await.unwrap();
    t.src.update(|s| s.mic_in_use = Some(true));
    let want = fixture("ipc_sound_notification.json");
    timeout(S(60), async {
        loop {
            if next_note(&mut rx).await == want {
                break;
            }
        }
    })
    .await
    .expect("the fixture's notification");
    // nothing periodic
    sleep(S(5)).await;
    assert!(rx.try_recv().is_err());
    // a switch is a change too
    t.home.send_modify(|l| l.sound_level = false);
    assert_eq!(next_note(&mut rx).await["level_bar"], false);
    task.abort();
    t.t.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn notifications_while_off_carry_the_flags_and_no_devices() {
    let t = start(mac(Opts::default()), |_| {});
    t.linked(1).await;
    assert_get_fixture(&t, "ipc_sound_get.json").await;
    let (mut rx, task) = subscribe(&t);
    next_note(&mut rx).await;
    t.home.send_modify(|l| l.sound = false);
    let want = fixture("ipc_sound_get_off.json")["result"].clone();
    timeout(S(60), async {
        loop {
            if next_note(&mut rx).await == want {
                break;
            }
        }
    })
    .await
    .expect("the off notification");
    task.abort();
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

fn current_name(s: &SimState) -> Option<String> {
    s.ext_ref::<simsound::SoundState>()
        .and_then(|m| m.current.as_ref())
        .and_then(|c| c.name.clone())
}

fn headphones_no_mic() -> Snapshot {
    let mut s = speakers();
    let o = s.output.as_mut().unwrap();
    o.name = "External Headphones".into();
    o.transport = Transport::Usb;
    o.volume = Some(0.3);
    s.input = None;
    s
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
            snapshot: headphones_no_mic(),
            ..Opts::default()
        },
        sim.clone(),
        gated(&sim, open_b.clone()),
        sd,
    );
    a.linked(1).await;
    a.sim_until("A's speakers", |s| {
        current_name(s).as_deref() == Some("MacBook Pro Speakers")
    })
    .await;
    // the KVM switches to B: its HELLO discards A's state, B sends its own
    open_a.store(false, Ordering::SeqCst);
    open_b.store(true, Ordering::SeqCst);
    b.linked(1).await;
    let hello_b = sim.with(|s| s.hellos.len());
    b.sim_until("B's headphones", |s| {
        current_name(s).as_deref() == Some("External Headphones")
    })
    .await;
    let shown = simsound::current(&sim).unwrap();
    assert_eq!(shown.encode(), vector("sound_state_no_mic_req"));
    // A, unlinked, sends nothing
    a.src.update(|s| level(s, 0.9));
    sleep(S(10)).await;
    let after_b: Vec<Received> = simsound::states(&sim)
        .into_iter()
        .filter(|r| r.hello >= hello_b)
        .collect();
    assert!(!after_b.is_empty());
    assert!(
        after_b
            .iter()
            .all(|r| r.host_id == Some(host_of(MAC_B)) && r.state.vol == Some(30)),
        "{after_b:?}"
    );
    // back to A: its own current state after its handshake
    open_b.store(false, Ordering::SeqCst);
    open_a.store(true, Ordering::SeqCst);
    sim.drop_connection();
    a.linked(2).await;
    a.sim_until("A's current level", |s| {
        current_name(s).as_deref() == Some("MacBook Pro Speakers")
            && s.ext_ref::<simsound::SoundState>()
                .and_then(|m| m.current.as_ref())
                .is_some_and(|c| c.vol == Some(90))
    })
    .await;
    let last = simsound::states(&sim).pop().unwrap();
    assert_eq!(last.host_id, Some(host_of(MAC_A)));
    assert_eq!(last.state.vol, Some(90));
    b.t.shutdown().await;
    a.t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// the fake source end to end (`[sound] source = "fake"`, the cross-stack tests' source)

/// Real time: the fake source's own thread polls its file every 200 ms.
#[tokio::test]
async fn the_fake_source_reads_its_file_and_records_requests() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fake.json");
    std::fs::write(&file, fixture("fake_source.json").to_string()).unwrap();
    let sd = tempfile::tempdir().unwrap();
    let sim = Sim::new(SimConfig::new(sd.path())).unwrap();
    let connector: Arc<dyn Connector> = sim.connector();
    let store = tempfile::tempdir().unwrap();
    let mut config = Config::parse(
        &format!(
            "[sound]\nsource = \"fake\"\nfake_file = \"{}\"\n",
            file.display()
        ),
        "fake test",
    )
    .unwrap();
    config.plugins.store_dir = store.path().display().to_string();
    let private = common::Private::new();
    // an injected source is not used with source = "fake"
    let unused = FakeSound::new(Snapshot::default());
    let mut e = Extensions::default();
    e.insert(InjectedSource(unused.clone()));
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
    let t = Harness {
        sim,
        service: Some(service),
        h,
        sd,
        store,
        private,
    };
    t.linked(1).await;
    let s = shown_until(&t, "the fake file's state", |s| s.on).await;
    assert_eq!(s, full_state());
    assert_eq!(get(&t).await.capability.source, "fake");
    assert_eq!(unused.starts(), 0);
    // a drag's last value
    let a = simsound::set_volume(&t.sim, 80).await.unwrap();
    assert_eq!((a.vol, a.muted), (Some(80), Some(false)));
    assert_eq!(get(&t).await.output.unwrap().volume, Some(80));
    let mut req = file.clone().into_os_string();
    req.push(".requests");
    let text = std::fs::read_to_string(PathBuf::from(req)).unwrap();
    let line: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(
        (line["req"].as_str(), line["value"].as_u64()),
        (Some("volume"), Some(80))
    );
    assert!(line["t_ms"].as_u64().unwrap() > 1_600_000_000_000);
    // the file changes: muted, a call
    let mut v = fixture("fake_source.json");
    v["output"]["muted"] = json!(true);
    v["mic_in_use"] = json!(true);
    std::fs::write(&file, v.to_string()).unwrap();
    let s = shown_until(&t, "muted and in use", |s| {
        s.muted == Some(true) && s.mic_use == Some(true)
    })
    .await;
    assert_eq!(s.vol, Some(50), "the file wins over the earlier request");
    // the file's refusal
    v["refuse"] = json!("busy");
    std::fs::write(&file, v.to_string()).unwrap();
    sleep(MS(600)).await;
    assert_eq!(
        simsound::set_mute(&t.sim, false).await.unwrap(),
        Answer::failed("not accepted")
    );
    t.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// keeping the microphone's name off the link

#[tokio::test(start_paused = true)]
async fn only_the_outputs_name_crosses_the_link_cut_to_64_bytes() {
    let mut snap = speakers();
    snap.output.as_mut().unwrap().name = "é".repeat(40);
    snap.input = Some(Input {
        name: "A person's microphone".into(),
        muted: Some(false),
        mute_settable: true,
    });
    let t = start(
        Opts {
            snapshot: snap,
            ..Opts::default()
        },
        |_| {},
    );
    t.linked(1).await;
    let s = new_states(&t, 0).await[0].state.clone();
    assert_eq!(s.name.as_ref().unwrap().len(), 64);
    let bytes = s.encode();
    assert!(
        !bytes
            .windows(b"microphone".len())
            .any(|w| w == b"microphone"),
        "the microphone's name stays on the computer"
    );
    t.t.shutdown().await;
}
