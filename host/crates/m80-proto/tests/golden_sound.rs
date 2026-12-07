//! Channel 9 (sound): typed messages against the contract's wire fixtures
//! (`docs/contracts/sound/fixtures/vectors.json`) and its readable payload fixtures (`state_*.json`,
//! `set_*.json`).

mod common;

use std::path::Path;

use m80_proto::chan::sound::{
    self, method, reason, Answer, SetMicMute, SetMute, SetVolume, State, NAME_MAX,
};
use m80_proto::msg::{Ack, ErrPayload, ErrorCode, Message};
use m80_proto::Kind;
use serde_json::Value as Json;

fn full() -> State {
    State {
        on: true,
        hud: Some(true),
        name: Some("MacBook Pro Speakers".into()),
        vol: Some(50),
        muted: Some(false),
        mic: Some(true),
        mic_muted: Some(false),
        mic_use: Some(false),
    }
}

fn answer(vol: Option<u32>, muted: Option<bool>, mic_muted: Option<bool>) -> Answer {
    Answer {
        vol,
        muted,
        mic_muted,
        ..Answer::ok()
    }
}

fn typed(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "sound_state_full_req" => full().encode(),
        "sound_state_rsp" => Ack {}.encode(),
        "sound_state_muted_live_req" => State {
            muted: Some(true),
            mic_use: Some(true),
            ..full()
        }
        .encode(),
        "sound_state_mic_muted_req" => State {
            mic_muted: Some(true),
            mic_use: Some(true),
            ..full()
        }
        .encode(),
        "sound_state_no_mic_req" => State {
            name: Some("External Headphones".into()),
            vol: Some(30),
            mic: Some(false),
            mic_muted: None,
            mic_use: None,
            ..full()
        }
        .encode(),
        "sound_state_no_volume_req" => State {
            name: Some("LG HDR 4K".into()),
            vol: None,
            muted: None,
            ..full()
        }
        .encode(),
        "sound_state_use_unknown_req" => State {
            hud: None,
            name: Some("Speakers (Realtek(R) Audio)".into()),
            vol: Some(64),
            mic_use: None,
            ..full()
        }
        .encode(),
        "sound_state_off_req" => State::off().encode(),
        "sound_state_longest_req" => State {
            on: true,
            hud: Some(true),
            name: Some("é".repeat(NAME_MAX / 2)),
            vol: Some(100),
            muted: Some(true),
            mic: Some(true),
            mic_muted: Some(true),
            mic_use: Some(true),
        }
        .encode(),
        "sound_state_err_on" => ErrPayload::new(ErrorCode::BadPayload, "on").encode(),
        "sound_set_volume_req" => SetVolume { vol: 35 }.encode(),
        "sound_set_volume_rsp" => answer(Some(35), Some(false), None).encode(),
        "sound_set_volume_quantised_req" => SetVolume { vol: 37 }.encode(),
        "sound_set_volume_quantised_rsp" => answer(Some(38), Some(false), None).encode(),
        "sound_set_volume_hdmi_req" => SetVolume { vol: 60 }.encode(),
        "sound_set_volume_refused_rsp" => Answer::failed(reason::NO_VOLUME_CONTROL).encode(),
        "sound_set_volume_err_vol" => ErrPayload::new(ErrorCode::BadPayload, "vol").encode(),
        "sound_set_mute_req" => SetMute { muted: true }.encode(),
        "sound_set_mute_rsp" => answer(None, Some(true), None).encode(),
        "sound_set_unmute_hdmi_req" => SetMute { muted: false }.encode(),
        "sound_set_mute_refused_rsp" => Answer::failed(reason::NO_MUTE_CONTROL).encode(),
        "sound_set_mute_err_muted" => ErrPayload::new(ErrorCode::BadPayload, "muted").encode(),
        "sound_set_mic_mute_req" => SetMicMute { muted: true }.encode(),
        "sound_set_mic_mute_rsp" => answer(None, None, Some(true)).encode(),
        "sound_set_mic_unmute_req" => SetMicMute { muted: false }.encode(),
        "sound_set_mic_mute_refused_rsp" => Answer::failed(reason::NO_MICROPHONE).encode(),
        "sound_set_off_rsp" => Answer::failed(reason::OFF_BEFORE_2026_11_15).encode(),
        _ => return None,
    })
}

fn round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "sound_state_rsp" => Ack::decode(p).ok()?.encode(),
        n if n.contains("_err_") => ErrPayload::decode(p).ok()?.encode(),
        n if n.starts_with("sound_state_") => State::decode(p).ok()?.encode(),
        n if n.ends_with("_rsp") => Answer::decode(p).ok()?.encode(),
        n if n.starts_with("sound_set_volume_") => SetVolume::parse(p).ok()?.encode(),
        n if n.starts_with("sound_set_mic_") => SetMicMute::decode(p).ok()?.encode(),
        n if n.starts_with("sound_set_") => SetMute::decode(p).ok()?.encode(),
        _ => return None,
    })
}

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed("sound", typed, round_trip);
}

fn method_of(name: &str) -> u16 {
    if name.starts_with("sound_state_") {
        method::STATE
    } else if name.starts_with("sound_set_volume_") || name == "sound_set_off_rsp" {
        method::SET_VOLUME
    } else if name.starts_with("sound_set_mic_") {
        method::SET_MIC_MUTE
    } else {
        method::SET_MUTE
    }
}

#[test]
fn vectors_use_the_documented_methods_and_kinds() {
    let vs = common::channel("sound");
    assert_eq!(vs.len(), 27);
    for v in vs {
        assert_eq!(v.chan, sound::ID, "{}", v.name);
        let n = v.name.as_str();
        let kind = if n.ends_with("_req") {
            Kind::Req
        } else if n.ends_with("_rsp") {
            Kind::Rsp
        } else {
            Kind::Err
        };
        assert_eq!((v.kind, v.method), (kind, method_of(n)), "{n}");
    }
}

#[test]
fn the_largest_state_is_128_bytes_and_every_message_fits_256() {
    let vs = common::channel("sound");
    let longest = vs
        .iter()
        .find(|v| v.name == "sound_state_longest_req")
        .unwrap();
    assert_eq!(longest.decoded.len(), 128);
    assert!(vs.iter().all(|v| v.decoded.len() <= 256), "v1 floor");
    let s = State::decode(&longest.payload).unwrap();
    assert_eq!(s.name.unwrap().len(), NAME_MAX);
}

#[test]
fn errors_name_their_key() {
    // SET_VOLUME: `vol` absent, not an unsigned integer, above 100
    for p in [
        vec![0xa0],
        SetVolume { vol: 101 }.encode(),
        vec![0xa1, 0x63, b'v', b'o', b'l', 0x20], // -1
        vec![0xa1, 0x63, b'v', b'o', b'l', 0xf5], // true
    ] {
        let e = SetVolume::parse(&p).unwrap_err();
        assert!(e.to_string().contains("\"vol\""), "{e}");
    }
    // SET_MUTE: `muted` absent or not a bool
    for p in [
        vec![0xa0],
        vec![0xa1, 0x65, b'm', b'u', b't', b'e', b'd', 0x01],
    ] {
        let e = SetMute::decode(&p).unwrap_err();
        assert!(e.to_string().contains("\"muted\""), "{e}");
        let e = SetMicMute::decode(&p).unwrap_err();
        assert!(e.to_string().contains("\"muted\""), "{e}");
    }
}

// ------------------------------------------------------------------------------------------
// the readable payload fixtures

fn fixture(name: &str) -> Json {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/sound/fixtures")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn flag(p: &Json, k: &str) -> Option<bool> {
    p.get(k).map(|v| v.as_bool().unwrap())
}

fn uint(p: &Json, k: &str) -> Option<u32> {
    p.get(k).map(|v| v.as_u64().unwrap() as u32)
}

fn text(p: &Json, k: &str) -> Option<String> {
    p.get(k).map(|v| v.as_str().unwrap().to_owned())
}

/// The typed payload a readable fixture describes.
fn from_fixture(f: &Json) -> Vec<u8> {
    let p = &f["payload"];
    match (
        f["method"].as_u64().unwrap() as u16,
        f["kind"].as_u64().unwrap(),
    ) {
        (method::STATE, 0) => State {
            on: p["on"].as_bool().unwrap(),
            hud: flag(p, "hud"),
            name: text(p, "name"),
            vol: uint(p, "vol"),
            muted: flag(p, "muted"),
            mic: flag(p, "mic"),
            mic_muted: flag(p, "mic_muted"),
            mic_use: flag(p, "mic_use"),
        }
        .encode(),
        (method::SET_VOLUME, 0) => SetVolume {
            vol: uint(p, "vol").unwrap(),
        }
        .encode(),
        (method::SET_MUTE, 0) => SetMute {
            muted: flag(p, "muted").unwrap(),
        }
        .encode(),
        (method::SET_MIC_MUTE, 0) => SetMicMute {
            muted: flag(p, "muted").unwrap(),
        }
        .encode(),
        (_, 1) => Answer {
            ok: p["ok"].as_bool().unwrap(),
            reason: text(p, "reason"),
            vol: uint(p, "vol"),
            muted: flag(p, "muted"),
            mic_muted: flag(p, "mic_muted"),
        }
        .encode(),
        other => panic!("unexpected fixture {other:?}"),
    }
}

#[test]
fn readable_fixtures_are_the_vectors_payloads() {
    let vectors = common::channel("sound");
    let payload = |name: &str| {
        vectors
            .iter()
            .find(|v| v.name == name)
            .unwrap_or_else(|| panic!("no vector {name}"))
            .payload
            .clone()
    };
    for (file, vector) in [
        ("state_full.json", "sound_state_full_req"),
        ("state_muted_live.json", "sound_state_muted_live_req"),
        ("state_mic_muted.json", "sound_state_mic_muted_req"),
        ("state_no_mic.json", "sound_state_no_mic_req"),
        ("state_no_volume.json", "sound_state_no_volume_req"),
        ("state_use_unknown.json", "sound_state_use_unknown_req"),
        ("state_off.json", "sound_state_off_req"),
        ("state_longest.json", "sound_state_longest_req"),
        ("set_volume.json", "sound_set_volume_req"),
        ("set_volume_ok.json", "sound_set_volume_rsp"),
        ("set_volume_refused.json", "sound_set_volume_refused_rsp"),
        ("set_mute.json", "sound_set_mute_req"),
        ("set_mute_ok.json", "sound_set_mute_rsp"),
        ("set_mic_mute.json", "sound_set_mic_mute_req"),
        ("set_mic_mute_ok.json", "sound_set_mic_mute_rsp"),
        (
            "set_mic_mute_refused.json",
            "sound_set_mic_mute_refused_rsp",
        ),
    ] {
        let f = fixture(file);
        assert_eq!(f["chan"].as_u64(), Some(u64::from(sound::ID)), "{file}");
        assert_eq!(from_fixture(&f), payload(vector), "{file} vs {vector}");
    }
}
