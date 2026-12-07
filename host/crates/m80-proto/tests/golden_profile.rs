//! Channel 7 (profile): typed messages against the contract's wire fixtures
//! (`docs/contracts/profiles/fixtures/vectors.json`) and its JSON payload fixtures (`*_req.json`,
//! `*_rsp.json`, `active_evt_*.json`, `commit_err_missing.json`).

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use m80_proto::chan::profile::{
    self, method, rev_input, ActiveEvt, Begin, Commit, Files, Forget, HostId, ListReq, ListRsp,
    ProfileEntry, Rev, Source, StateReq, StateRsp,
};
use m80_proto::msg::{Ack, ErrPayload, ErrorCode, Message, Request};
use m80_proto::{from_hex, to_hex, Kind};
use serde_json::Value as Json;

const WORK: &str = "000102030405060708090a0b0c0d0e0f";
const STUDIO: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";
const SHA_GRAPHITE: &str = "8dab6f7cf6231e5347611fc7f51516a1fb6a2500ad1ff9532ce1e3e55ada87b1";
const SHA_PAPER: &str = "a12c37c2c7b0b265451b9570445f79382d2497c647b546f8b67a9ec1189bf9dc";
const REV_OLD: &str = "f7d4aa004980f591";
const REV_NEW: &str = "ba334df4ccf02199";
const REV_STUDIO: &str = "afeb709bae33cfc5";

fn host(h: &str) -> HostId {
    HostId::from_hex(h).unwrap()
}

fn rev(r: &str) -> Rev {
    Rev::from_hex(r).unwrap()
}

fn sha(s: &str) -> [u8; 32] {
    from_hex(s).unwrap().try_into().unwrap()
}

fn theme_files(s: &str) -> Files {
    Files(BTreeMap::from([("theme.cbor".to_string(), sha(s))]))
}

fn list() -> ListRsp {
    ListRsp {
        profiles: vec![
            ProfileEntry {
                host_id: host(WORK),
                name: "Work Mac".into(),
                rev: rev(REV_NEW),
                bytes: 131,
                last_used: 1_794_500_000,
            },
            ProfileEntry {
                host_id: host(STUDIO),
                name: "Studio Mac".into(),
                rev: rev(REV_STUDIO),
                bytes: 131,
                last_used: 1_794_413_600,
            },
        ],
        more: false,
    }
}

fn typed(name: &str) -> Option<Vec<u8>> {
    let err = |code, msg: &str| ErrPayload::new(code, msg).encode();
    Some(match name {
        "profile_state_req" => StateReq.encode(),
        "profile_state_rsp" => StateRsp {
            host_id: Some(host(WORK)),
            rev: Some(rev(REV_OLD)),
            name: Some("Work Mac".into()),
            files: Some(theme_files(SHA_GRAPHITE)),
        }
        .encode(),
        "profile_state_rsp_not_cached" => StateRsp {
            host_id: Some(host(WORK)),
            ..StateRsp::default()
        }
        .encode(),
        "profile_state_rsp_no_host" => StateRsp::default().encode(),
        "profile_begin_req" => Begin {
            rev: rev(REV_NEW),
            name: "Work Mac".into(),
        }
        .encode(),
        "profile_begin_rsp" | "profile_commit_rsp" | "profile_forget_rsp" => Ack {}.encode(),
        "profile_begin_err_no_host" => err(ErrorCode::Denied, profile::err::NO_HOST_ID),
        "profile_commit_req" => Commit {
            rev: rev(REV_NEW),
            manifest: theme_files(SHA_PAPER),
        }
        .encode(),
        "profile_commit_err_missing" => err(ErrorCode::NotFound, "missing theme.cbor"),
        "profile_commit_err_hash" => err(ErrorCode::Internal, "hash mismatch theme.cbor"),
        "profile_commit_err_rev" => err(ErrorCode::BadPayload, "rev"),
        "profile_active_cache" => ActiveEvt {
            host_id: Some(host(WORK)),
            rev: Some(rev(REV_OLD)),
            source: Source::Cache,
        }
        .encode(),
        "profile_active_sync" => ActiveEvt {
            host_id: Some(host(WORK)),
            rev: Some(rev(REV_NEW)),
            source: Source::Sync,
        }
        .encode(),
        "profile_active_neutral" => ActiveEvt::NEUTRAL.encode(),
        "profile_forget_req" => Forget {
            host_id: host(STUDIO),
        }
        .encode(),
        "profile_forget_err" => err(ErrorCode::NotFound, profile::err::NOT_CACHED),
        "profile_list_req" => ListReq.encode(),
        "profile_list_rsp" => list().encode(),
        "profile_err_no_sd" => err(ErrorCode::NotFound, profile::err::NO_SD_CARD),
        _ => return None,
    })
}

fn round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "profile_state_req" => StateReq::decode(p).unwrap().encode(),
        "profile_state_rsp" | "profile_state_rsp_not_cached" | "profile_state_rsp_no_host" => {
            StateRsp::decode(p).unwrap().encode()
        }
        "profile_begin_req" => {
            let b = Begin::decode(p).unwrap();
            b.validate().unwrap();
            b.encode()
        }
        "profile_commit_req" => {
            let c = Commit::decode(p).unwrap();
            c.validate().unwrap();
            c.encode()
        }
        "profile_begin_rsp" | "profile_commit_rsp" | "profile_forget_rsp" => {
            Ack::decode(p).unwrap().encode()
        }
        "profile_begin_err_no_host"
        | "profile_commit_err_missing"
        | "profile_commit_err_hash"
        | "profile_commit_err_rev"
        | "profile_forget_err"
        | "profile_err_no_sd" => ErrPayload::decode(p).unwrap().encode(),
        "profile_active_cache" | "profile_active_sync" | "profile_active_neutral" => {
            ActiveEvt::decode(p).unwrap().encode()
        }
        "profile_forget_req" => Forget::decode(p).unwrap().encode(),
        "profile_list_req" => ListReq::decode(p).unwrap().encode(),
        "profile_list_rsp" => ListRsp::decode(p).unwrap().encode(),
        _ => return None,
    })
}

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed("profiles", typed, round_trip);
}

#[test]
fn vectors_use_the_documented_methods_and_kinds() {
    let vs = common::channel("profiles");
    assert_eq!(
        vs.len(),
        21,
        "vector files are append only; add new ones here"
    );
    for v in vs {
        assert_eq!(v.chan, profile::ID, "{}", v.name);
        let (kind, m) = match v.name.as_str() {
            "profile_state_req" => (Kind::Req, StateReq::METHOD),
            "profile_state_rsp" | "profile_state_rsp_not_cached" | "profile_state_rsp_no_host" => {
                (Kind::Rsp, method::STATE)
            }
            "profile_begin_req" => (Kind::Req, Begin::METHOD),
            "profile_begin_rsp" => (Kind::Rsp, method::BEGIN),
            "profile_begin_err_no_host" => (Kind::Err, method::BEGIN),
            "profile_commit_req" => (Kind::Req, Commit::METHOD),
            "profile_commit_rsp" => (Kind::Rsp, method::COMMIT),
            "profile_commit_err_missing" | "profile_commit_err_hash" | "profile_commit_err_rev" => {
                (Kind::Err, method::COMMIT)
            }
            "profile_active_cache" | "profile_active_sync" | "profile_active_neutral" => {
                (Kind::Evt, method::ACTIVE)
            }
            "profile_forget_req" => (Kind::Req, Forget::METHOD),
            "profile_forget_rsp" => (Kind::Rsp, method::FORGET),
            "profile_forget_err" => (Kind::Err, method::FORGET),
            "profile_list_req" => (Kind::Req, ListReq::METHOD),
            "profile_list_rsp" => (Kind::Rsp, method::LIST),
            "profile_err_no_sd" => (Kind::Err, method::STATE),
            other => panic!("unexpected vector {other}"),
        };
        assert_eq!((v.kind, v.method), (kind, m), "{}", v.name);
    }
}

fn fixture(name: &str) -> Json {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/profiles/fixtures")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn j_host(v: &Json) -> Option<HostId> {
    v.as_str().map(host)
}

fn j_rev(v: &Json) -> Option<Rev> {
    v.as_str().map(rev)
}

fn j_files(v: &Json) -> Files {
    Files(
        v.as_object()
            .unwrap()
            .iter()
            .map(|(k, s)| (k.clone(), sha(s.as_str().unwrap())))
            .collect(),
    )
}

/// The JSON fixture's payload, built with the typed messages (hex → bytes per field type).
fn from_fixture(f: &Json) -> Vec<u8> {
    let p = &f["payload"];
    let (kind, m) = (
        f["kind"].as_u64().unwrap(),
        f["method"].as_u64().unwrap() as u16,
    );
    if kind == 3 {
        let code = ErrorCode::from_code(p["code"].as_u64().unwrap() as u32);
        return ErrPayload::new(code, p["msg"].as_str().unwrap()).encode();
    }
    match m {
        method::STATE => StateRsp {
            host_id: j_host(&p["host_id"]),
            rev: j_rev(&p["rev"]),
            name: p["name"].as_str().map(str::to_owned),
            files: p.get("files").map(j_files),
        }
        .encode(),
        method::BEGIN => Begin {
            rev: j_rev(&p["rev"]).unwrap(),
            name: p["name"].as_str().unwrap().into(),
        }
        .encode(),
        method::COMMIT => Commit {
            rev: j_rev(&p["rev"]).unwrap(),
            manifest: j_files(&p["manifest"]),
        }
        .encode(),
        method::ACTIVE => ActiveEvt {
            host_id: j_host(&p["host_id"]),
            rev: j_rev(&p["rev"]),
            source: Source::parse(p["source"].as_str().unwrap()).unwrap(),
        }
        .encode(),
        method::FORGET => Forget {
            host_id: j_host(&p["host_id"]).unwrap(),
        }
        .encode(),
        method::LIST => ListRsp {
            profiles: p["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| ProfileEntry {
                    host_id: j_host(&e["host_id"]).unwrap(),
                    name: e["name"].as_str().unwrap().into(),
                    rev: j_rev(&e["rev"]).unwrap(),
                    bytes: e["bytes"].as_u64().unwrap(),
                    last_used: e["last_used"].as_u64().unwrap(),
                })
                .collect(),
            more: p["more"].as_bool().unwrap(),
        }
        .encode(),
        other => panic!("no typed mapping for method {other}"),
    }
}

#[test]
fn json_fixtures_equal_their_vectors() {
    let vs = common::channel("profiles");
    for (file, vector) in [
        ("state_rsp.json", "profile_state_rsp"),
        ("begin_req.json", "profile_begin_req"),
        ("commit_req.json", "profile_commit_req"),
        ("commit_err_missing.json", "profile_commit_err_missing"),
        ("active_evt_cache.json", "profile_active_cache"),
        ("active_evt_sync.json", "profile_active_sync"),
        ("active_evt_neutral.json", "profile_active_neutral"),
        ("forget_req.json", "profile_forget_req"),
        ("list_rsp.json", "profile_list_rsp"),
    ] {
        let f = fixture(file);
        let v = vs.iter().find(|v| v.name == vector).unwrap();
        assert_eq!(f["chan"].as_u64(), Some(u64::from(v.chan)), "{file}");
        assert_eq!(f["kind"].as_u64(), Some(v.kind as u64), "{file}");
        assert_eq!(f["method"].as_u64(), Some(u64::from(v.method)), "{file}");
        assert_eq!(to_hex(&from_fixture(&f)), to_hex(&v.payload), "{file}");
    }
}

#[test]
fn rev_formula_matches_the_example() {
    let ex = fixture("rev_example.json");
    let files = j_files(&ex["files"]);
    let name = ex["name"].as_str().unwrap();
    let cbor = rev_input(name, &files);
    assert_eq!(to_hex(&cbor), ex["cbor_hex"].as_str().unwrap());
    // The rev itself (SHA-256) is checked by the service, which has the hash; here: the bytes
    // the vectors use for the same story.
    assert_eq!(ex["rev"].as_str(), Some(REV_NEW));
}
