//! Conversions between protocol types and IPC (JSON) types.
//!
//! CBOR → JSON rules (documented in IPC.md):
//! integers → numbers (outside ±2^53 they lose precision in JavaScript), floats → numbers
//! (NaN/∞ → `null`), text → string, bytes → `{"$bytes": "<hex>"}`, arrays → arrays, maps → objects
//! (non-text keys are rendered with their JSON text), tags → their content, null/undefined →
//! `null`, other simple values → `{"$simple": n}`.
//!
//! JSON → CBOR: null → null, bool → bool, integers → integers, other numbers → floats (shortest
//! exact encoding), strings → text, arrays → arrays, objects → maps with text keys, except an
//! object of exactly `{"$bytes": "<hex>"}` → byte string.

use std::time::UNIX_EPOCH;

use m80_ipc::api;
use m80_link::LinkState;
use m80_proto::chan::system::Stats;
use m80_proto::Value;
use serde_json::{json, Map, Number, Value as Json};

/// CBOR value → JSON.
pub fn cbor_to_json(v: &Value) -> Json {
    match v {
        Value::Integer(i) => {
            if let Ok(u) = u64::try_from(*i) {
                Json::Number(u.into())
            } else if let Ok(s) = i64::try_from(*i) {
                Json::Number(s.into())
            } else {
                Number::from_f64(*i as f64)
                    .map(Json::Number)
                    .unwrap_or(Json::Null)
            }
        }
        Value::Float(f) => Number::from_f64(*f).map(Json::Number).unwrap_or(Json::Null),
        Value::Text(s) => Json::String(s.clone()),
        Value::Bytes(b) => json!({ "$bytes": m80_proto::to_hex(b) }),
        Value::Array(a) => Json::Array(a.iter().map(cbor_to_json).collect()),
        Value::Map(m) => {
            let mut o = Map::new();
            for (k, v) in m {
                let key = match k {
                    Value::Text(s) => s.clone(),
                    other => cbor_to_json(other).to_string(),
                };
                o.insert(key, cbor_to_json(v));
            }
            Json::Object(o)
        }
        Value::Tag(_, inner) => cbor_to_json(inner),
        Value::Bool(b) => Json::Bool(*b),
        Value::Null | Value::Undefined => Json::Null,
        Value::Simple(s) => json!({ "$simple": s }),
    }
}

/// JSON → CBOR value. Fails only for a malformed `{"$bytes": ...}` object.
pub fn json_to_cbor(v: &Json) -> Result<Value, String> {
    Ok(match v {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => {
            if let Some(u) = n.as_u64() {
                Value::Integer(u as i128)
            } else if let Some(i) = n.as_i64() {
                Value::Integer(i as i128)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        Json::String(s) => Value::Text(s.clone()),
        Json::Array(a) => Value::Array(a.iter().map(json_to_cbor).collect::<Result<_, _>>()?),
        Json::Object(o) => {
            if o.len() == 1 {
                if let Some(h) = o.get("$bytes") {
                    let hex = h.as_str().ok_or("$bytes must be a hex string")?;
                    return m80_proto::from_hex(hex)
                        .map(Value::Bytes)
                        .ok_or_else(|| "$bytes must be a hex string".into());
                }
            }
            Value::Map(
                o.iter()
                    .map(|(k, v)| Ok((Value::Text(k.clone()), json_to_cbor(v)?)))
                    .collect::<Result<_, String>>()?,
            )
        }
    })
}

/// Protocol STATS → IPC snapshot.
pub fn stats_to_snapshot(s: &Stats) -> api::StatsSnapshot {
    api::StatsSnapshot {
        cpu: s.cpu,
        cpu_cores: s.cpu_cores.clone(),
        cpu_mhz: s.cpu_mhz,
        cpu_temp: s.cpu_temp,
        gpu: s.gpu,
        gpu_temp: s.gpu_temp,
        gpu_mem_used: s.gpu_mem_used,
        gpu_mem_total: s.gpu_mem_total,
        mem_used: s.mem_used,
        mem_total: s.mem_total,
        net_up: s.net_up,
        net_down: s.net_down,
        ts: s.ts,
    }
}

/// Link state → IPC status. `page`: the pager page the device shows in this session, if known
/// (`DeviceInfo.page`, only while linked).
pub fn link_status(
    state: &LinkState,
    endpoint: &str,
    info: Option<&m80_proto::chan::control::Info>,
    last_generation: u64,
    page: Option<&str>,
) -> api::LinkStatus {
    let mut st = api::LinkStatus {
        state: state.name().into(),
        endpoint: endpoint.into(),
        generation: last_generation,
        attempt: None,
        retry_in_ms: None,
        last_error: None,
        device: None,
    };
    match state {
        LinkState::Connecting { attempt } => st.attempt = Some(*attempt),
        LinkState::Waiting {
            attempt,
            retry_in,
            error,
        } => {
            st.attempt = Some(*attempt);
            st.retry_in_ms = Some(retry_in.as_millis() as u64);
            st.last_error = Some(error.clone());
        }
        LinkState::Linked(li) => {
            st.generation = li.generation;
            let d = &li.device;
            let info = info.or(li.info.as_ref());
            st.device = Some(api::DeviceInfo {
                fw: d.fw.clone(),
                fw_ver: d.fw_ver.clone(),
                device_id: m80_proto::to_hex(&d.device_id),
                proto: d.proto,
                max_frame: li.max_frame as u32,
                caps: d.caps.clone(),
                linked_at_ms: li
                    .linked_at
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                boot_id: li.boot_id,
                status: info.map(|i| api::DeviceStatus {
                    uptime_ms: i.uptime_ms,
                    heap_free: i.heap_free,
                    psram_free: i.psram_free,
                    sd_total: i.sd_total,
                    sd_free: i.sd_free,
                    brightness: i.brightness,
                    boot_count: i.boot_count,
                    reset_reason: i.reset_reason.clone(),
                    panel: i.panel.as_ref().map(|p| api::PanelStatus {
                        early: p.early,
                        late: p.late,
                        seen: p.seen,
                        armed: p.armed,
                    }),
                    pogo: i.pogo,
                    extra: i
                        .extra
                        .iter()
                        .map(|(k, v)| (k.clone(), cbor_to_json(v)))
                        .collect(),
                }),
                page: page.map(str::to_owned),
            });
        }
        LinkState::Handshaking | LinkState::Stopped => {}
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_cbor_round_trip() {
        let j = json!({
            "a": 1, "b": -2, "c": 1.5, "d": "x", "e": [true, null],
            "f": {"$bytes": "00ff"}, "g": {"nested": {"k": 18446744073709551615u64}}
        });
        let c = json_to_cbor(&j).unwrap();
        assert_eq!(c.get("f"), Some(&Value::Bytes(vec![0, 0xff])));
        assert_eq!(cbor_to_json(&c), j);
        assert!(json_to_cbor(&json!({"$bytes": "zz"})).is_err());
        // Objects with "$bytes" plus other keys are plain maps.
        assert!(matches!(
            json_to_cbor(&json!({"$bytes": "00", "x": 1})).unwrap(),
            Value::Map(_)
        ));
    }

    #[test]
    fn cbor_edge_values() {
        assert_eq!(cbor_to_json(&Value::Float(f64::NAN)), Json::Null);
        assert_eq!(cbor_to_json(&Value::Undefined), Json::Null);
        assert_eq!(
            cbor_to_json(&Value::Tag(1, Box::new(Value::from(5u64)))),
            json!(5)
        );
        assert_eq!(cbor_to_json(&Value::Simple(16)), json!({"$simple": 16}));
        let m = Value::Map(vec![(Value::from(1u64), Value::from("a"))]);
        assert_eq!(cbor_to_json(&m), json!({"1": "a"}));
        assert!(cbor_to_json(&Value::Integer(-(1i128 << 64))).is_number());
    }

    #[test]
    fn waiting_state_maps_fields() {
        let st = LinkState::Waiting {
            attempt: 3,
            retry_in: std::time::Duration::from_millis(1000),
            error: "nope".into(),
        };
        let s = link_status(&st, "tcp://x:1", None, 2, Some("stats"));
        assert_eq!(s.state, "waiting");
        assert_eq!(s.attempt, Some(3));
        assert_eq!(s.retry_in_ms, Some(1000));
        assert_eq!(s.generation, 2);
        assert!(s.device.is_none());
    }
}
