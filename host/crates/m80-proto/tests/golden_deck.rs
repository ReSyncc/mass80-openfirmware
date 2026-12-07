//! Channel 5 (deck): typed messages against the contract's wire fixtures
//! (`docs/contracts/deck/fixtures/vectors.json`) and its JSON payload fixtures (`state_set*.json`,
//! `input_*.json`, `page_*.json`, `ack_*.json`).

mod common;

use std::path::Path;

use m80_proto::chan::deck::{self, method, Ack, Input, InputEvent, Page, StateSet};
use m80_proto::msg::{ErrPayload, ErrorCode, Message};
use m80_proto::{from_hex, Kind};
use serde_json::Value as Json;

/// SHA-256 of the play icon of `fixtures/icons.json` (vectors.py `ICON_PLAY`).
const ICON_PLAY: &str = "7a927512428dffa689789123a3e98c3c4ea02e18af8a3610b2e517a8607a5647";

fn icon(hex: &str) -> [u8; 32] {
    from_hex(hex).unwrap().try_into().unwrap()
}

fn input(ev: InputEvent, t_ms: u64, press: u64) -> Input {
    Input {
        page: "main".into(),
        button: "term".into(),
        ev,
        t_ms,
        press,
    }
}

fn ack(button: &str, press: u64, ok: bool, reason: Option<&str>, running: Option<bool>) -> Ack {
    Ack {
        button: button.into(),
        press,
        ok,
        reason: reason.map(str::to_owned),
        running,
    }
}

fn typed(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "deck_state_set_on" | "deck_state_set_off" => StateSet {
            button: "lights".into(),
            on: Some(Some(name.ends_with("_on"))),
            ..StateSet::default()
        }
        .encode(),
        "deck_state_set_full" => StateSet {
            button: "mute".into(),
            on: None,
            label: Some(Some("Muted".into())),
            icon: Some(Some(icon(ICON_PLAY))),
            hue: Some(Some(1)),
            badge: Some(Some("3".into())),
            progress: Some(Some(40)),
        }
        .encode(),
        "deck_state_set_reset" => StateSet {
            button: "mute".into(),
            on: None,
            label: Some(None),
            icon: Some(None),
            hue: Some(None),
            badge: Some(None),
            progress: Some(None),
        }
        .encode(),
        "deck_input_down" => input(InputEvent::Down, 1000, 12).encode(),
        "deck_input_long" => input(InputEvent::Long, 1500, 12).encode(),
        "deck_input_up" => input(InputEvent::Up, 1620, 12).encode(),
        "deck_input_cancel" => input(InputEvent::Cancel, 1300, 13).encode(),
        "deck_page_dev" => Page {
            page: "media".into(),
        }
        .encode(),
        "deck_page_host" => Page {
            page: "main".into(),
        }
        .encode(),
        "deck_ack_ok" => ack("term", 12, true, None, None).encode(),
        "deck_ack_running" => ack("deploy", 14, true, None, Some(true)).encode(),
        "deck_ack_failed" => ack("deploy", 14, false, Some("exit code 1"), None).encode(),
        "deck_ack_refused" => ack("term", 15, false, Some("computer locked"), None).encode(),
        "deck_ack_reason_cut" => {
            let detail = "é".repeat(30);
            ack(
                "term",
                16,
                false,
                Some(deck::cut(&detail, deck::TEXT_MAX)),
                None,
            )
            .encode()
        }
        "deck_layout_set_retired_err" => {
            ErrPayload::new(ErrorCode::UnknownMethod, "unknown method").encode()
        }
        _ => return None,
    })
}

fn round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        n if n.starts_with("deck_state_set_") => StateSet::decode(p).ok()?.encode(),
        n if n.starts_with("deck_input_") => Input::decode(p).ok()?.encode(),
        n if n.starts_with("deck_page_") => Page::decode(p).ok()?.encode(),
        n if n.starts_with("deck_ack_") => Ack::decode(p).ok()?.encode(),
        "deck_layout_set_retired_err" => ErrPayload::decode(p).ok()?.encode(),
        _ => return None,
    })
}

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed("deck", typed, round_trip);
}

#[test]
fn vectors_use_the_documented_methods_and_kinds() {
    for v in common::channel("deck") {
        assert_eq!(v.chan, deck::ID, "{}", v.name);
        let (kind, m) = match v.name.as_str() {
            n if n.starts_with("deck_state_set_") => (Kind::Evt, method::STATE_SET),
            n if n.starts_with("deck_input_") => (Kind::Evt, method::INPUT),
            n if n.starts_with("deck_page_") => (Kind::Evt, method::PAGE),
            n if n.starts_with("deck_ack_") => (Kind::Evt, method::ACK),
            "deck_layout_set_retired_err" => (Kind::Err, method::LAYOUT_SET_RETIRED),
            other => panic!("unexpected vector {other}"),
        };
        assert_eq!((v.kind, v.method), (kind, m), "{}", v.name);
    }
}

#[test]
fn decoded_vectors_hold_the_documented_values() {
    let by = |n: &str| {
        common::channel("deck")
            .into_iter()
            .find(|v| v.name == n)
            .unwrap()
            .payload
    };
    let i = Input::decode(&by("deck_input_long")).unwrap();
    assert_eq!(i, input(InputEvent::Long, 1500, 12));
    assert!(i.valid());
    let reset = StateSet::decode(&by("deck_state_set_reset")).unwrap();
    assert_eq!(reset.label, Some(None));
    assert_eq!(reset.on, None, "absent stays absent");
    let cut = Ack::decode(&by("deck_ack_reason_cut")).unwrap();
    assert_eq!(cut.reason.as_deref(), Some("é".repeat(24).as_str()));
    assert_eq!(cut.reason.unwrap().len(), 48);
}

// ------------------------------------------------------------------------------------------
// the JSON payload fixtures

fn fixture(name: &str) -> Json {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/deck/fixtures")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn patch_str(p: &Json, key: &str) -> Option<Option<String>> {
    p.get(key).map(|v| v.as_str().map(str::to_owned))
}

fn patch_u8(p: &Json, key: &str) -> Option<Option<u8>> {
    p.get(key).map(|v| v.as_u64().map(|n| n as u8))
}

/// The typed payload a wire fixture describes.
fn from_fixture(f: &Json) -> Vec<u8> {
    let p = &f["payload"];
    match f["method"].as_u64().unwrap() as u16 {
        method::STATE_SET => StateSet {
            button: p["button"].as_str().unwrap().into(),
            on: p.get("on").map(Json::as_bool),
            label: patch_str(p, "label"),
            icon: p.get("icon").map(|v| v.as_str().map(icon)),
            hue: patch_u8(p, "hue"),
            badge: patch_str(p, "badge"),
            progress: patch_u8(p, "progress"),
        }
        .encode(),
        method::INPUT => Input {
            page: p["page"].as_str().unwrap().into(),
            button: p["button"].as_str().unwrap().into(),
            ev: InputEvent::parse(p["ev"].as_str().unwrap()).unwrap(),
            t_ms: p["t_ms"].as_u64().unwrap(),
            press: p["press"].as_u64().unwrap(),
        }
        .encode(),
        method::PAGE => Page {
            page: p["page"].as_str().unwrap().into(),
        }
        .encode(),
        method::ACK => Ack {
            button: p["button"].as_str().unwrap().into(),
            press: p["press"].as_u64().unwrap(),
            ok: p["ok"].as_bool().unwrap(),
            reason: p.get("reason").and_then(Json::as_str).map(str::to_owned),
            running: p.get("running").and_then(Json::as_bool),
        }
        .encode(),
        m => panic!("unexpected method {m}"),
    }
}

#[test]
fn json_fixtures_equal_their_vectors() {
    // fixture → the vector with the same payload (seq aside); ack_reason.json is the readable twin of
    // deck_ack_failed with the keyboard's reason of the 2026-11-15 amendment, so it has none.
    let pairs = [
        ("state_set.json", Some("deck_state_set_on")),
        ("state_set_full.json", Some("deck_state_set_full")),
        ("state_set_reset.json", Some("deck_state_set_reset")),
        ("input_down.json", Some("deck_input_down")),
        ("input_long.json", Some("deck_input_long")),
        ("input_up.json", Some("deck_input_up")),
        ("input_cancel.json", Some("deck_input_cancel")),
        ("page_dev.json", Some("deck_page_dev")),
        ("page_host.json", Some("deck_page_host")),
        ("ack_ok.json", Some("deck_ack_ok")),
        ("ack_running.json", Some("deck_ack_running")),
        ("ack_refused.json", Some("deck_ack_refused")),
        ("ack_reason.json", None),
    ];
    let vectors = common::channel("deck");
    for (file, vector) in pairs {
        let f = fixture(file);
        assert_eq!(f["chan"], 5, "{file}");
        assert_eq!(f["kind"], 2, "{file}: every deck message is an EVT");
        let bytes = from_fixture(&f);
        match vector {
            Some(name) => {
                let v = vectors.iter().find(|v| v.name == name).unwrap();
                assert_eq!(bytes, v.payload, "{file} vs {name}");
                assert_eq!(f["method"].as_u64().unwrap() as u16, v.method, "{file}");
            }
            None => {
                let a = Ack::decode(&bytes).unwrap();
                assert_eq!(
                    (a.button.as_str(), a.press, a.ok, a.reason.as_deref()),
                    ("deploy", 14, false, Some("program error")),
                    "{file}"
                );
            }
        }
    }
}
