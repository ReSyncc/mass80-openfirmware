//! Channel 6 (power): typed messages against the contract's wire fixtures
//! (`docs/contracts/power/fixtures/vectors.json`) and its JSON payload fixtures; and the
//! `gaps1_power_*` vectors and `power_*.json` payloads of `docs/contracts/gaps1/fixtures/`
//! (REFRESH, the policy key `brightness`).

mod common;

use std::path::{Path, PathBuf};

use m80_proto::chan::power::{
    self, method, DisplayEvt, DisplayState, HistoryReq, HistoryRsp, OnLock, Override, OverrideMode,
    Policy, PolicyGet, PolicyPatch, RefreshReq, UserState, UserStateKind,
};
use m80_proto::msg::{Ack, ErrPayload, ErrorCode, Message, Request};
use m80_proto::{to_hex, Frame, Kind, Value};

fn typed(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "power_user_state_active" => UserState {
            state: UserStateKind::Active,
            idle_s: 0,
        }
        .encode(),
        "power_user_state_idle" => UserState {
            state: UserStateKind::Idle,
            idle_s: 180,
        }
        .encode(),
        "power_user_state_display_off" => UserState {
            state: UserStateKind::DisplayOff,
            idle_s: 600,
        }
        .encode(),
        "power_policy_set_req" | "power_policy_get_rsp" => Policy::default().encode(),
        "power_policy_set_rsp" => Ack {}.encode(),
        "power_policy_set_err" => ErrPayload::new(ErrorCode::BadPayload, "dim_after_s").encode(),
        "power_policy_get_req" => PolicyGet.encode(),
        "power_display_evt_dim" => DisplayEvt {
            state: DisplayState::Dim,
            why: "timer".into(),
            t_ms: 123_456,
        }
        .encode(),
        "power_display_evt_off" => DisplayEvt {
            state: DisplayState::Off,
            why: "host_display_off".into(),
            t_ms: 130_000,
        }
        .encode(),
        "power_override_req" => Override {
            mode: OverrideMode::Awake,
            for_s: Some(3600),
        }
        .encode(),
        "power_history_rsp" => HistoryRsp {
            events: vec![
                DisplayEvt {
                    state: DisplayState::On,
                    why: "touch".into(),
                    t_ms: 5000,
                },
                DisplayEvt {
                    state: DisplayState::Off,
                    why: "timer".into(),
                    t_ms: 1000,
                },
            ],
        }
        .encode(),
        _ => return None,
    })
}

fn round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "power_user_state_active" | "power_user_state_idle" | "power_user_state_display_off" => {
            UserState::decode(p).unwrap().encode()
        }
        "power_policy_set_req" | "power_policy_get_rsp" => {
            let pol = Policy::decode(p).unwrap();
            pol.validate().unwrap();
            // A device decodes POLICY_SET as a patch: a full patch is the same bytes.
            assert_eq!(PolicyPatch::decode(p).unwrap().encode(), p);
            pol.encode()
        }
        "power_policy_set_rsp" => Ack::decode(p).unwrap().encode(),
        "power_policy_set_err" => ErrPayload::decode(p).unwrap().encode(),
        "power_policy_get_req" => PolicyGet::decode(p).unwrap().encode(),
        "power_display_evt_dim" | "power_display_evt_off" => {
            DisplayEvt::decode(p).unwrap().encode()
        }
        "power_override_req" => Override::decode(p).unwrap().encode(),
        "power_history_rsp" => HistoryRsp::decode(p).unwrap().encode(),
        _ => return None,
    })
}

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed("power", typed, round_trip);
}

#[test]
fn vectors_use_the_documented_methods_and_kinds() {
    for v in common::channel("power") {
        assert_eq!(v.chan, power::ID, "{}", v.name);
        let (kind, m) = match v.name.as_str() {
            "power_user_state_active"
            | "power_user_state_idle"
            | "power_user_state_display_off" => (Kind::Evt, method::USER_STATE),
            "power_policy_set_req" => (Kind::Req, Policy::METHOD),
            "power_policy_set_rsp" => (Kind::Rsp, method::POLICY_SET),
            "power_policy_set_err" => (Kind::Err, method::POLICY_SET),
            "power_policy_get_req" => (Kind::Req, PolicyGet::METHOD),
            "power_policy_get_rsp" => (Kind::Rsp, method::POLICY_GET),
            "power_display_evt_dim" | "power_display_evt_off" => (Kind::Evt, method::DISPLAY),
            "power_override_req" => (Kind::Req, Override::METHOD),
            "power_history_rsp" => (Kind::Rsp, HistoryReq::METHOD),
            other => panic!("unexpected vector {other}"),
        };
        assert_eq!((v.kind, v.method), (kind, m), "{}", v.name);
    }
    assert_eq!(<Policy as Request>::CHAN, power::ID);
    assert_eq!(<HistoryReq as Request>::CHAN, power::ID);
}

#[test]
fn decoded_vectors_have_the_expected_values() {
    let all = common::channel("power");
    let get = |n: &str| all.iter().find(|v| v.name == n).unwrap().payload.clone();
    let e = ErrPayload::decode(&get("power_policy_set_err")).unwrap();
    assert_eq!(
        (e.code, e.msg.as_str()),
        (ErrorCode::BadPayload, "dim_after_s")
    );
    let h = HistoryRsp::decode(&get("power_history_rsp")).unwrap();
    assert_eq!(h.events[0].state, DisplayState::On);
    assert_eq!(h.events[0].why, "touch");
    assert_eq!(h.events[1].t_ms, 1000);
    let p = Policy::decode(&get("power_policy_get_rsp")).unwrap();
    assert_eq!(p, Policy::default());
    assert_eq!(p.on_lock, OnLock::Off);
    let o = Override::decode(&get("power_override_req")).unwrap();
    assert_eq!((o.mode, o.for_s), (OverrideMode::Awake, Some(3600)));
}

// ---- gaps1 (`docs/contracts/gaps1/README.md` "Row 6", "Row 9"): only this channel's prefix, since
// `common::check_typed` takes a whole file and the gaps1 file carries the other lanes' vectors too.

fn with_brightness(b: u32) -> Policy {
    Policy {
        brightness: Some(b),
        ..Policy::default()
    }
}

/// The typed payload, the method and the kind of a `gaps1_power_*` vector.
fn gaps1_typed(name: &str) -> Option<(u16, Kind, Vec<u8>)> {
    let refresh_err = |msg: &str| ErrPayload::new(ErrorCode::Busy, msg).encode();
    Some(match name {
        "gaps1_power_refresh_req" => (RefreshReq::METHOD, Kind::Req, RefreshReq.encode()),
        "gaps1_power_refresh_rsp" => (method::REFRESH, Kind::Rsp, Ack {}.encode()),
        "gaps1_power_refresh_not_on_err" => (
            method::REFRESH,
            Kind::Err,
            refresh_err(power::refresh::NOT_ON),
        ),
        "gaps1_power_refresh_busy_err" => (
            method::REFRESH,
            Kind::Err,
            refresh_err(power::refresh::BUSY),
        ),
        "gaps1_power_refresh_old_err" => (
            method::REFRESH,
            Kind::Err,
            ErrPayload::new(ErrorCode::UnknownMethod, "unknown method").encode(),
        ),
        "gaps1_power_policy_set_brightness_req" => {
            (Policy::METHOD, Kind::Req, with_brightness(55).encode())
        }
        "gaps1_power_policy_set_brightness_err" => (
            method::POLICY_SET,
            Kind::Err,
            ErrPayload::new(ErrorCode::BadPayload, "brightness").encode(),
        ),
        "gaps1_power_policy_get_brightness_rsp" => {
            (method::POLICY_GET, Kind::Rsp, with_brightness(80).encode())
        }
        _ => return None,
    })
}

fn gaps1_round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "gaps1_power_refresh_req" => RefreshReq::decode(p).unwrap().encode(),
        "gaps1_power_refresh_rsp" => Ack::decode(p).unwrap().encode(),
        "gaps1_power_refresh_not_on_err"
        | "gaps1_power_refresh_busy_err"
        | "gaps1_power_refresh_old_err"
        | "gaps1_power_policy_set_brightness_err" => ErrPayload::decode(p).unwrap().encode(),
        "gaps1_power_policy_set_brightness_req" | "gaps1_power_policy_get_brightness_rsp" => {
            let pol = Policy::decode(p).unwrap();
            pol.validate().unwrap();
            // A device decodes POLICY_SET as a patch: a full patch is the same bytes.
            assert_eq!(PolicyPatch::decode(p).unwrap().encode(), p);
            pol.encode()
        }
        _ => return None,
    })
}

#[test]
fn gaps1_power_vectors_match_their_typed_messages() {
    let vs: Vec<_> = common::channel("gaps1")
        .into_iter()
        .filter(|v| v.name.starts_with("gaps1_power_"))
        .collect();
    assert_eq!(vs.len(), 8, "every gaps1_power_ vector is checked");
    for v in vs {
        let (m, kind, p) = gaps1_typed(&v.name)
            .unwrap_or_else(|| panic!("vector {} has no typed mapping; add one", v.name));
        assert_eq!(
            (v.chan, v.method, v.kind),
            (power::ID, m, kind),
            "{}",
            v.name
        );
        assert_eq!(to_hex(&p), to_hex(&v.payload), "payload of {}", v.name);
        let f = Frame::new(v.chan, v.kind, v.seq, v.method, p);
        assert_eq!(
            to_hex(&f.to_decoded()),
            to_hex(&v.decoded),
            "decoded {}",
            v.name
        );
        assert_eq!(
            to_hex(&f.encode().unwrap()),
            to_hex(&v.wire),
            "wire {}",
            v.name
        );
        let back = gaps1_round_trip(&v.name, &v.payload)
            .unwrap_or_else(|| panic!("vector {} has no typed decoder; add one", v.name));
        assert_eq!(back, v.payload, "typed round trip of {}", v.name);
    }
    // what the host makes of them
    let get = |n: &str| {
        common::channel("gaps1")
            .into_iter()
            .find(|v| v.name == n)
            .unwrap()
            .payload
    };
    let got = Policy::decode(&get("gaps1_power_policy_get_brightness_rsp")).unwrap();
    assert_eq!(
        got.brightness,
        Some(80),
        "a firmware that knows the key reports it"
    );
    let old = Policy::decode(&get("gaps1_power_policy_set_brightness_req")).unwrap();
    assert_eq!(
        Policy {
            brightness: None,
            ..old
        },
        Policy::default()
    );
    for (n, msg) in [
        ("gaps1_power_refresh_not_on_err", "display not on"),
        ("gaps1_power_refresh_busy_err", "busy"),
    ] {
        let e = ErrPayload::decode(&get(n)).unwrap();
        assert_eq!((e.code, e.msg.as_str()), (ErrorCode::Busy, msg), "{n}");
    }
    let e = ErrPayload::decode(&get("gaps1_power_refresh_old_err")).unwrap();
    assert_eq!(e.code, ErrorCode::UnknownMethod);
    // the device rejects a bad level as it rejects any bad policy value
    let bad = PolicyPatch::decode(&with_brightness(101).encode()).unwrap();
    assert_eq!(bad.apply(&Policy::default()), Err("brightness"));
}

/// The gaps1 contract's JSON payloads of channel 6 (`power_*.json`) decode with the typed messages and
/// re-encode to the same canonical bytes.
#[test]
fn gaps1_power_json_fixtures_decode_and_re_encode_canonically() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/gaps1/fixtures");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("power_") && n.ends_with(".json"))
        })
        .collect();
    files.sort();
    let mut seen = 0;
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["chan"].as_u64(), Some(u64::from(power::ID)), "{name}");
        let method = v["method"].as_u64().unwrap() as u16;
        let kind = Kind::from_u8(v["kind"].as_u64().unwrap() as u8).unwrap();
        let payload = match &v["payload"] {
            serde_json::Value::Null => vec![],
            p => json_to_cbor(p).to_canonical(),
        };
        let again = match (kind, method) {
            (Kind::Req, method::REFRESH) => RefreshReq::decode(&payload).unwrap().encode(),
            (Kind::Rsp, method::REFRESH) => Ack::decode(&payload).unwrap().encode(),
            (Kind::Err, _) => ErrPayload::decode(&payload).unwrap().encode(),
            (Kind::Req, method::POLICY_SET) | (Kind::Rsp, method::POLICY_GET) => {
                let p = Policy::decode(&payload).unwrap();
                assert!(p.brightness.is_some(), "{name}: carries brightness");
                p.validate().unwrap();
                p.encode()
            }
            other => panic!("{name}: no typed mapping for {other:?}"),
        };
        assert_eq!(again, payload, "{name}");
        seen += 1;
    }
    // refresh req/rsp/not_on/busy, policy_set req/err, policy_get rsp
    assert_eq!(seen, 7);
}

// ---- the contract's JSON payload fixtures ({"chan","kind","method","payload"})

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/power/fixtures")
}

fn json_to_cbor(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => Value::Integer(
            n.as_i64()
                .map(i128::from)
                .or(n.as_u64().map(i128::from))
                .expect("integer"),
        ),
        serde_json::Value::String(s) => Value::text(s.clone()),
        serde_json::Value::Array(a) => Value::Array(a.iter().map(json_to_cbor).collect()),
        serde_json::Value::Object(m) => Value::Map(
            m.iter()
                .map(|(k, v)| (Value::text(k.clone()), json_to_cbor(v)))
                .collect(),
        ),
    }
}

#[test]
fn json_fixtures_decode_and_re_encode_canonically() {
    let mut seen = 0;
    let mut files: Vec<PathBuf> = std::fs::read_dir(fixtures_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // Wire-payload fixtures only (vectors.json and the ipc_* files are checked elsewhere).
        let Some(chan) = v.get("chan").and_then(|c| c.as_u64()) else {
            continue;
        };
        assert_eq!(chan, u64::from(power::ID), "{name}");
        let method = v["method"].as_u64().unwrap() as u16;
        let kind = Kind::from_u8(v["kind"].as_u64().unwrap() as u8).unwrap();
        let payload = json_to_cbor(&v["payload"]).to_canonical();
        let again = match (kind, method) {
            (Kind::Evt, method::USER_STATE) => UserState::decode(&payload).unwrap().encode(),
            (Kind::Req, method::POLICY_SET) => {
                let p = Policy::decode(&payload).unwrap();
                assert_eq!(p, Policy::default(), "{name}: the default policy");
                p.encode()
            }
            (Kind::Evt, method::DISPLAY) => {
                let d = DisplayEvt::decode(&payload).unwrap();
                assert!(power::why::ALL.contains(&d.why.as_str()), "{name}: why");
                d.encode()
            }
            other => panic!("{name}: no typed mapping for {other:?}"),
        };
        assert_eq!(again, payload, "{name}");
        seen += 1;
    }
    // user_state_* (5), policy_default, display_evt_* (4)
    assert_eq!(seen, 10);
}
