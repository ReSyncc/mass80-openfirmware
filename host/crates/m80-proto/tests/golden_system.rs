//! Channel 1 (system): typed messages against `docs/protocol/vectors/system.json`, and the
//! `gaps1_system_*` vectors of `docs/contracts/gaps1/fixtures/vectors.json` (SUBSCRIBE as the device
//! sends it from its stats layout, `docs/contracts/gaps1/README.md` "Rows 10 and 11").

mod common;

use std::path::Path;

use m80_proto::chan::system::{self, Stats, Subscribe};
use m80_proto::chan::SYSTEM;
use m80_proto::msg::{Ack, Message, Request};
use m80_proto::{to_hex, Frame, Kind, Value};

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed(
        "system",
        |name| match name {
            "stats_evt" => Some(
                Stats {
                    cpu: Some(123),
                    cpu_mhz: Some(3200),
                    cpu_temp: Some(455),
                    gpu: Some(0),
                    mem_used: Some(8123),
                    mem_total: Some(32768),
                    net_up: Some(1024),
                    net_down: Some(1_048_576),
                    ..Default::default()
                }
                .encode(),
            ),
            _ => None,
        },
        |name, p| match name {
            "stats_evt" => Some(Stats::decode(p).unwrap().encode()),
            _ => None,
        },
    );
}

// ---- gaps1: only this channel's prefix, since `common::check_typed` takes a whole file and the gaps1
// file carries the other lanes' vectors too.

fn subscribe(interval_ms: u32) -> Subscribe {
    Subscribe {
        interval_ms,
        keys: None,
    }
}

/// The typed payload, the method and the kind of a `gaps1_system_*` vector.
fn gaps1_typed(name: &str) -> Option<(u16, Kind, Vec<u8>)> {
    Some(match name {
        // a stats section with interval_ms 2000, and the neutral layout (1000); never `keys`
        "gaps1_system_subscribe_req" => (Subscribe::METHOD, Kind::Req, subscribe(2000).encode()),
        "gaps1_system_subscribe_default_req" => {
            (Subscribe::METHOD, Kind::Req, subscribe(1000).encode())
        }
        "gaps1_system_subscribe_rsp" => (system::method::SUBSCRIBE, Kind::Rsp, Ack {}.encode()),
        _ => return None,
    })
}

fn gaps1_round_trip(name: &str, p: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "gaps1_system_subscribe_req" | "gaps1_system_subscribe_default_req" => {
            let s = Subscribe::decode(p).unwrap();
            assert_eq!(s.keys, None, "{name}: the device names no keys");
            s.encode()
        }
        "gaps1_system_subscribe_rsp" => Ack::decode(p).unwrap().encode(),
        _ => return None,
    })
}

#[test]
fn gaps1_system_vectors_match_their_typed_messages() {
    let vs: Vec<_> = common::channel("gaps1")
        .into_iter()
        .filter(|v| v.name.starts_with("gaps1_system_"))
        .collect();
    assert_eq!(vs.len(), 3, "every gaps1_system_ vector is checked");
    for v in vs {
        let (m, kind, p) = gaps1_typed(&v.name)
            .unwrap_or_else(|| panic!("vector {} has no typed mapping; add one", v.name));
        assert_eq!((v.chan, v.method, v.kind), (SYSTEM, m, kind), "{}", v.name);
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
    // what the host makes of them: the cadence of the layout
    let get = |n: &str| {
        common::channel("gaps1")
            .into_iter()
            .find(|v| v.name == n)
            .unwrap()
            .payload
    };
    assert_eq!(
        Subscribe::decode(&get("gaps1_system_subscribe_req")).unwrap(),
        subscribe(2000)
    );
    assert_eq!(
        Subscribe::decode(&get("gaps1_system_subscribe_default_req"))
            .unwrap()
            .interval_ms,
        1000
    );
    assert_eq!(<Subscribe as Request>::CHAN, SYSTEM);
}

/// `fixtures/system_subscribe_req.json` (the JSON form of the same REQ) decodes with the typed
/// message and is the vector's payload.
#[test]
fn gaps1_system_json_fixture_is_the_vector() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts/gaps1/fixtures/system_subscribe_req.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(v["chan"].as_u64(), Some(u64::from(SYSTEM)));
    assert_eq!(v["kind"].as_u64(), Some(Kind::Req as u64));
    assert_eq!(
        v["method"].as_u64(),
        Some(u64::from(system::method::SUBSCRIBE))
    );
    assert_eq!(v["payload"].as_object().unwrap().len(), 1, "no keys");
    let interval = v["payload"]["interval_ms"].as_u64().unwrap();
    let payload = Value::Map(vec![(
        Value::text("interval_ms"),
        Value::Integer(i128::from(interval)),
    )])
    .to_canonical();
    assert_eq!(Subscribe::decode(&payload).unwrap(), subscribe(2000));
    let vector = common::channel("gaps1")
        .into_iter()
        .find(|v| v.name == "gaps1_system_subscribe_req")
        .unwrap();
    assert_eq!(payload, vector.payload);
}
