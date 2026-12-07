//! Channel 8 (media): typed messages against the contract's wire fixtures
//! (`docs/contracts/media/fixtures/vectors.json`) and its readable payload fixtures (`state_*.json`,
//! `command_*.json`).

mod common;

use std::path::Path;

use m80_proto::chan::media::{
    self, can_names, method, Cmd, CommandReq, CommandRsp, Form, State, APP_MAX, ARTIST_MAX,
    SOURCE_MAX, TITLE_MAX,
};
use m80_proto::msg::{Ack, ErrPayload, ErrorCode, Message};
use m80_proto::{from_hex, Kind};
use serde_json::Value as Json;

/// SHA-256 of `m80 media example cover` / `background` (vectors.py `COVER`, `BG`).
const COVER: &str = "6ed0b01113e12d70378743fc2717867da1e7e76171f284bc1c57b303b1581ff2";
const BG: &str = "bfd8a2c7df18090648abed0d320f2c595b5f2510a4805e2f416e3ff5591f42a5";
const TS: u64 = 1_794_500_000_000;

fn hash(hex: &str) -> [u8; 32] {
    from_hex(hex).unwrap().try_into().unwrap()
}

fn full() -> State {
    State {
        form: Form::Full,
        track: Some(7),
        playing: Some(true),
        title: Some("Weightless".into()),
        artist: Some("Marconi Union".into()),
        source: Some("MUSIC".into()),
        app: Some("Music".into()),
        dur_ms: Some(480_000),
        pos_ms: Some(61_000),
        ts_ms: Some(TS),
        rate: Some(1000),
        cover: Some(hash(COVER)),
        bg: Some(hash(BG)),
        ..State::absent()
    }
}

fn no_artwork() -> State {
    State {
        form: Form::NoArtwork,
        track: Some(8),
        playing: Some(true),
        title: Some("Night radio – live".into()),
        artist: Some("Radio Café".into()),
        source: Some("CHROME".into()),
        app: Some("Chrome".into()),
        ..State::absent()
    }
}

fn transport() -> State {
    State {
        form: Form::Transport,
        track: Some(9),
        app: Some("Spotify".into()),
        ..State::absent()
    }
}

fn longest() -> State {
    State {
        form: Form::Full,
        track: Some(u32::MAX),
        playing: Some(true),
        title: Some("T".repeat(TITLE_MAX)),
        artist: Some("é".repeat(ARTIST_MAX / 2)),
        source: Some("S".repeat(SOURCE_MAX)),
        app: Some("A".repeat(APP_MAX)),
        dur_ms: Some(359_999_999),
        pos_ms: Some(359_999_999),
        ts_ms: Some(4_102_444_800_000),
        rate: Some(8000),
        cover: Some(hash(COVER)),
        bg: Some(hash(BG)),
        ..State::absent()
    }
}

fn typed(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "media_state_full_req" => full().encode(),
        "media_state_rsp" => Ack {}.encode(),
        "media_state_paused_req" => State {
            playing: Some(false),
            pos_ms: Some(95_500),
            ts_ms: Some(TS + 40_000),
            rate: Some(0),
            ..full()
        }
        .encode(),
        "media_state_no_artwork_req" => no_artwork().encode(),
        "media_state_transport_req" => transport().encode(),
        "media_state_transport_bare_req" => State {
            form: Form::Transport,
            track: Some(10),
            ..State::absent()
        }
        .encode(),
        "media_state_absent_req" => State::absent().encode(),
        "media_state_longest_req" => longest().encode(),
        "media_state_err_form" => ErrPayload::new(ErrorCode::BadPayload, "form").encode(),
        "media_command_next_req" => CommandReq { cmd: Cmd::Next }.encode(),
        "media_command_ok_rsp" => CommandRsp::ok().encode(),
        "media_command_play_pause_req" => CommandReq {
            cmd: Cmd::PlayPause,
        }
        .encode(),
        "media_command_refused_rsp" => CommandRsp::failed(media::reason::NOTHING_PLAYING).encode(),
        "media_command_previous_req" => CommandReq { cmd: Cmd::Previous }.encode(),
        "media_command_err_cmd" => ErrPayload::new(ErrorCode::BadPayload, "cmd").encode(),
        "media_state_can_req" => State {
            can: Some(can_names(|c| c == Cmd::PlayPause)),
            ..no_artwork()
        }
        .encode(),
        "media_state_can_empty_req" => State {
            can: Some(can_names(|_| false)),
            ..transport()
        }
        .encode(),
        "media_state_longest_can_req" => State {
            can: Some(can_names(|_| true)),
            ..longest()
        }
        .encode(),
        "media_command_not_supported_rsp" => {
            CommandRsp::failed(media::reason::NOT_SUPPORTED).encode()
        }
        _ => return None,
    })
}

fn round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "media_state_rsp" => Ack::decode(p).ok()?.encode(),
        n if n.ends_with("_err_form") || n.ends_with("_err_cmd") => {
            ErrPayload::decode(p).ok()?.encode()
        }
        n if n.starts_with("media_state_") => {
            let s = State::decode(p).ok()?;
            s.check().ok()?;
            s.encode()
        }
        n if n.starts_with("media_command_") && n.ends_with("_req") => {
            CommandReq::decode(p).ok()?.encode()
        }
        n if n.starts_with("media_command_") && n.ends_with("_rsp") => {
            CommandRsp::decode(p).ok()?.encode()
        }
        _ => return None,
    })
}

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed("media", typed, round_trip);
}

#[test]
fn vectors_use_the_documented_methods_and_kinds() {
    for v in common::channel("media") {
        assert_eq!(v.chan, media::ID, "{}", v.name);
        let n = v.name.as_str();
        let m = if n.starts_with("media_state_") {
            method::STATE
        } else {
            method::COMMAND
        };
        let kind = if n.ends_with("_req") {
            Kind::Req
        } else if n.ends_with("_rsp") {
            Kind::Rsp
        } else {
            Kind::Err
        };
        assert_eq!((v.kind, v.method), (kind, m), "{n}");
    }
}

#[test]
fn the_largest_state_fits_the_documented_sizes() {
    let by = |n: &str| {
        common::channel("media")
            .into_iter()
            .find(|v| v.name == n)
            .unwrap()
    };
    let longest = by("media_state_longest_req");
    assert_eq!(longest.decoded.len(), 524);
    let largest = by("media_state_longest_can_req");
    assert_eq!(largest.decoded.len(), 554);
    assert_eq!(largest.payload.len(), 545);
    assert_eq!(largest.wire.len(), 557);
    assert!(largest.wire.len() <= media::MIN_MAX_FRAME);
    let s = State::decode(&largest.payload).unwrap();
    assert_eq!(s.can.as_deref().map(<[String]>::len), Some(3));
    assert_eq!(s.title.unwrap().len(), TITLE_MAX);
}

// ------------------------------------------------------------------------------------------
// the readable payload fixtures

fn fixture(name: &str) -> Json {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/media/fixtures")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn text(p: &Json, k: &str) -> Option<String> {
    p.get(k).map(|v| v.as_str().unwrap().to_owned())
}

fn uint(p: &Json, k: &str) -> Option<u64> {
    p.get(k).map(|v| v.as_u64().unwrap())
}

/// The typed payload a readable fixture describes.
fn from_fixture(f: &Json) -> Vec<u8> {
    let p = &f["payload"];
    match (
        f["method"].as_u64().unwrap() as u16,
        f["kind"].as_u64().unwrap(),
    ) {
        (method::STATE, 0) => State {
            form: Form::parse(p["form"].as_str().unwrap()).unwrap(),
            track: uint(p, "track").map(|n| n as u32),
            playing: p.get("playing").map(|v| v.as_bool().unwrap()),
            can: p.get("can").map(|v| {
                v.as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap().to_owned())
                    .collect()
            }),
            title: text(p, "title"),
            artist: text(p, "artist"),
            source: text(p, "source"),
            app: text(p, "app"),
            dur_ms: uint(p, "dur_ms"),
            pos_ms: uint(p, "pos_ms"),
            ts_ms: uint(p, "ts_ms"),
            rate: uint(p, "rate").map(|n| n as u32),
            cover: text(p, "cover").map(|h| hash(&h)),
            bg: text(p, "bg").map(|h| hash(&h)),
        }
        .encode(),
        (method::COMMAND, 0) => CommandReq {
            cmd: Cmd::parse(p["cmd"].as_str().unwrap()).unwrap(),
        }
        .encode(),
        (method::COMMAND, 1) => CommandRsp {
            ok: p["ok"].as_bool().unwrap(),
            reason: text(p, "reason"),
        }
        .encode(),
        other => panic!("unexpected fixture {other:?}"),
    }
}

#[test]
fn readable_fixtures_are_the_vectors_payloads() {
    let vectors = common::channel("media");
    let payload = |name: &str| {
        vectors
            .iter()
            .find(|v| v.name == name)
            .unwrap_or_else(|| panic!("no vector {name}"))
            .payload
            .clone()
    };
    for (file, vector) in [
        ("state_full.json", "media_state_full_req"),
        ("state_paused.json", "media_state_paused_req"),
        ("state_no_artwork.json", "media_state_no_artwork_req"),
        ("state_transport.json", "media_state_transport_req"),
        (
            "state_transport_bare.json",
            "media_state_transport_bare_req",
        ),
        ("state_absent.json", "media_state_absent_req"),
        ("state_longest.json", "media_state_longest_req"),
        ("state_can.json", "media_state_can_req"),
        ("state_can_empty.json", "media_state_can_empty_req"),
        ("command_next.json", "media_command_next_req"),
        ("command_ok.json", "media_command_ok_rsp"),
        ("command_refused.json", "media_command_refused_rsp"),
        (
            "command_not_supported.json",
            "media_command_not_supported_rsp",
        ),
    ] {
        let f = fixture(file);
        assert_eq!(f["chan"].as_u64(), Some(u64::from(media::ID)), "{file}");
        assert_eq!(from_fixture(&f), payload(vector), "{file} vs {vector}");
    }
}
