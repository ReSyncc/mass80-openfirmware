//! Channel 2 (files): typed messages against `docs/protocol/vectors/files.json`, and the
//! `gaps1_files_*` vectors of `docs/contracts/gaps1/fixtures/vectors.json` (RENAME,
//! `docs/contracts/gaps1/README.md` "Row 24").

mod common;

use std::path::Path;

use m80_proto::chan::files::{method, rename, Rename, WriteChunk, ID};
use m80_proto::msg::{Ack, Bytes, ErrPayload, ErrorCode, Message, Request};
use m80_proto::{to_hex, Frame, Kind, Value};

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed(
        "files",
        |name| match name {
            "zeros_payload" => Some(
                WriteChunk {
                    xfer: 0,
                    off: 0,
                    data: Bytes(vec![0; 40]),
                }
                .encode(),
            ),
            "long_run_no_zero" => Some(
                WriteChunk {
                    xfer: 1,
                    off: 512,
                    data: Bytes(vec![0xAB; 600]),
                }
                .encode(),
            ),
            _ => None,
        },
        |name, p| match name {
            "zeros_payload" | "long_run_no_zero" => Some(WriteChunk::decode(p).unwrap().encode()),
            _ => None,
        },
    );
}

// ---- gaps1: only this channel's prefix, since `common::check_typed` takes a whole file and the gaps1
// file carries the other lanes' vectors too.

fn the_move() -> Rename {
    Rename {
        from: "/pictures/desk.jpg".into(),
        to: "/wallpapers/desk.jpg".into(),
    }
}

/// The typed payload and the kind of a `gaps1_files_*` vector (all are method 9).
fn gaps1_typed(name: &str) -> Option<(Kind, Vec<u8>)> {
    let err = |c: ErrorCode, m: &str| (Kind::Err, ErrPayload::new(c, m).encode());
    Some(match name {
        "gaps1_files_rename_req" => (Kind::Req, the_move().encode()),
        "gaps1_files_rename_rsp" => (Kind::Rsp, Ack {}.encode()),
        "gaps1_files_rename_not_found_err" => err(ErrorCode::NotFound, rename::NOT_FOUND),
        "gaps1_files_rename_exists_err" => err(ErrorCode::BadPayload, rename::EXISTS),
        "gaps1_files_rename_no_parent_err" => err(ErrorCode::NotFound, rename::NO_PARENT),
        "gaps1_files_rename_inside_err" => err(ErrorCode::BadPayload, rename::INSIDE),
        "gaps1_files_rename_root_err" => err(ErrorCode::Denied, rename::ROOT),
        "gaps1_files_rename_reserved_err" => err(ErrorCode::Denied, "reserved path"),
        "gaps1_files_rename_old_err" => err(ErrorCode::UnknownMethod, "unknown method"),
        _ => return None,
    })
}

fn gaps1_round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "gaps1_files_rename_req" => Rename::decode(p).unwrap().encode(),
        "gaps1_files_rename_rsp" => Ack::decode(p).unwrap().encode(),
        n if n.starts_with("gaps1_files_rename_") && n.ends_with("_err") => {
            ErrPayload::decode(p).unwrap().encode()
        }
        _ => return None,
    })
}

#[test]
fn gaps1_files_vectors_match_their_typed_messages() {
    let vs: Vec<_> = common::channel("gaps1")
        .into_iter()
        .filter(|v| v.name.starts_with("gaps1_files_"))
        .collect();
    assert_eq!(vs.len(), 9, "every gaps1_files_ vector is checked");
    for v in vs {
        let (kind, p) = gaps1_typed(&v.name)
            .unwrap_or_else(|| panic!("vector {} has no typed mapping; add one", v.name));
        assert_eq!(
            (v.chan, v.method, v.kind),
            (ID, method::RENAME, kind),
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
    let get = |n: &str| {
        common::channel("gaps1")
            .into_iter()
            .find(|v| v.name == n)
            .unwrap()
            .payload
    };
    assert_eq!(
        Rename::decode(&get("gaps1_files_rename_req")).unwrap(),
        the_move()
    );
    let e = ErrPayload::decode(&get("gaps1_files_rename_exists_err")).unwrap();
    assert_eq!(
        (e.code, e.msg.as_str()),
        (ErrorCode::BadPayload, "to: already exists")
    );
    let e = ErrPayload::decode(&get("gaps1_files_rename_old_err")).unwrap();
    assert_eq!(e.code, ErrorCode::UnknownMethod, "a firmware before RENAME");
    assert_eq!(<Rename as Request>::CHAN, ID);
    assert_eq!(<Rename as Request>::METHOD, 9);
}

fn json_to_cbor(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::String(s) => Value::text(s.clone()),
        serde_json::Value::Object(m) => Value::Map(
            m.iter()
                .map(|(k, v)| (Value::text(k.clone()), json_to_cbor(v)))
                .collect(),
        ),
        other => panic!("unexpected JSON in a RENAME payload: {other}"),
    }
}

/// `fixtures/files_rename_req.json` and `_rsp.json` (the JSON form of the REQ and RSP) are the
/// vectors' payloads.
#[test]
fn gaps1_files_json_fixtures_are_the_vectors() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/gaps1/fixtures");
    for (file, vector, kind) in [
        ("files_rename_req.json", "gaps1_files_rename_req", Kind::Req),
        ("files_rename_rsp.json", "gaps1_files_rename_rsp", Kind::Rsp),
    ] {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(file)).unwrap()).unwrap();
        assert_eq!(v["chan"].as_u64(), Some(u64::from(ID)), "{file}");
        assert_eq!(v["kind"].as_u64(), Some(kind as u64), "{file}");
        assert_eq!(
            v["method"].as_u64(),
            Some(u64::from(method::RENAME)),
            "{file}"
        );
        let payload = json_to_cbor(&v["payload"]).to_canonical();
        let want = common::channel("gaps1")
            .into_iter()
            .find(|x| x.name == vector)
            .unwrap()
            .payload;
        assert_eq!(to_hex(&payload), to_hex(&want), "{file}");
    }
}
