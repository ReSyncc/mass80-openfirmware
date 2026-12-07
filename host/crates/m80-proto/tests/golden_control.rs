//! Channel 0 (control): typed messages against `docs/protocol/vectors/control.json`, and the
//! `gaps1_control_*` vectors of `docs/contracts/gaps1/fixtures/vectors.json` (GET `ui.page`, PAGE_SHOWN,
//! and the CHANGED answer refusing a brightness).

mod common;

use m80_proto::chan::control::{
    key, method, Get, GetRsp, Hello, HelloRsp, Info, PageShown, PanelInfo, Ping, TimeSet,
};
use m80_proto::msg::{Bytes, ErrPayload, ErrorCode, Message};
use m80_proto::{to_hex, Frame, Kind, Value};

fn typed(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "ping_req" => Ping(Some(Value::text("hi"))).encode(),
        "ping_empty" => Ping(None).encode(),
        "hello_req" => Hello {
            proto: 1,
            host: "m80d".into(),
            host_ver: "0.1.0".into(),
            max_frame: 4096,
            ..Hello::default()
        }
        .encode(),
        "hello_rsp" => HelloRsp {
            proto: 1,
            fw: "m80fw".into(),
            fw_ver: "0.1.0".into(),
            device_id: Bytes((0..6).collect()),
            max_frame: 4096,
            caps: vec!["stats".into()],
            boot_id: None,
        }
        .encode(),
        "hello_req_session" => Hello {
            proto: 1,
            host: "m80d".into(),
            host_ver: "0.2.0".into(),
            max_frame: 4096,
            host_id: Some(Bytes((0xA0..0xB0).collect())),
            host_name: Some("studio-mac".into()),
            profile_rev: Some(Bytes((1..9).collect())),
        }
        .encode(),
        "hello_rsp_boot_id" => HelloRsp {
            proto: 1,
            fw: "m80fw".into(),
            fw_ver: "0.2.0".into(),
            device_id: Bytes((0..6).collect()),
            max_frame: 4096,
            caps: vec!["stats".into()],
            boot_id: Some(0x8E3A_0001),
        }
        .encode(),
        "info_rsp_boot_id" => Info {
            uptime_ms: 123_456,
            heap_free: 312_000,
            psram_free: 29_360_128,
            sd_total: 536_870_912,
            sd_free: 268_435_456,
            brightness: 80,
            boot_id: Some(0x8E3A_0001),
            ..Info::default()
        }
        .encode(),
        "info_rsp_panel" => m80fw_info().encode(),
        "time_set" => TimeSet {
            unix_ms: 1_794_500_000_000,
            tz_min: -480,
            tz: None,
        }
        .encode(),
        "time_set_posix_tz" => TimeSet {
            unix_ms: 1_794_500_000_000,
            tz_min: -420,
            tz: Some("MST7MDT,M3.2.0,M11.1.0".into()),
        }
        .encode(),
        "err_unknown_method" => {
            ErrPayload::new(ErrorCode::UnknownMethod, "unknown method").encode()
        }
        _ => return None,
    })
}

/// INFO as m80fw sends it (`info_rsp_panel`): `panel` and `pogo` typed, its other extra (`fw_ver`)
/// kept as sent.
fn m80fw_info() -> Info {
    Info {
        uptime_ms: 31_000,
        heap_free: 336_919,
        psram_free: 33_054_836,
        sd_total: 0,
        sd_free: 0,
        brightness: 80,
        boot_id: Some(1),
        boot_count: Some(0),
        reset_reason: Some("poweron".into()),
        panel: Some(PanelInfo {
            early: Some(0xDF),
            late: Some(0xDF),
            seen: Some(0xDF),
            armed: true,
        }),
        pogo: Some(0xDF),
        extra: vec![("fw_ver".into(), Value::text("0.1.0"))],
    }
}

fn round_trip(name: &str, payload: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "ping_req" | "ping_empty" => Ping::decode(payload).unwrap().encode(),
        "hello_req" | "hello_req_session" => {
            let h = Hello::decode(payload).unwrap();
            h.validate().unwrap();
            h.encode()
        }
        "hello_rsp" | "hello_rsp_boot_id" => {
            let r = HelloRsp::decode(payload).unwrap();
            r.validate().unwrap();
            r.encode()
        }
        "info_rsp_boot_id" | "info_rsp_panel" => Info::decode(payload).unwrap().encode(),
        "time_set" | "time_set_posix_tz" => TimeSet::decode(payload).unwrap().encode(),
        "err_unknown_method" => ErrPayload::decode(payload).unwrap().encode(),
        _ => return None,
    })
}

#[test]
fn typed_messages_match_golden_bytes() {
    common::check_typed("control", typed, round_trip);
}

#[test]
fn clarification_vectors_decode_to_expected_values() {
    let all = common::channel("control");
    let get = |n: &str| all.iter().find(|v| v.name == n).unwrap().payload.clone();
    let h = Hello::decode(&get("hello_req_session")).unwrap();
    assert_eq!(h.host_id.unwrap().len(), 16);
    assert_eq!(h.host_name.as_deref(), Some("studio-mac"));
    assert_eq!(h.profile_rev.unwrap().len(), 8);
    let old = Hello::decode(&get("hello_req")).unwrap();
    assert!(old.host_id.is_none() && old.host_name.is_none() && old.profile_rev.is_none());
    assert_eq!(
        HelloRsp::decode(&get("hello_rsp_boot_id")).unwrap().boot_id,
        Some(0x8E3A_0001)
    );
    assert_eq!(HelloRsp::decode(&get("hello_rsp")).unwrap().boot_id, None);
    let old_info = Info::decode(&get("info_rsp_boot_id")).unwrap();
    assert_eq!(old_info.boot_id, Some(0x8E3A_0001));
    assert!(old_info.panel.is_none() && old_info.pogo.is_none() && old_info.extra.is_empty());
    assert_eq!(Info::decode(&get("info_rsp_panel")).unwrap(), m80fw_info());
}

/// INFO keys this version does not know, and known optional keys of another shape, are kept in
/// `extra` as sent (a newer firmware's additions reach the IPC `status`); null optional values are
/// absent; only the base keys are required.
#[test]
fn info_keeps_unknown_keys_and_tolerates_odd_optional_ones() {
    let base = |extra: Vec<(Value, Value)>| {
        let mut m = vec![
            (Value::text("uptime_ms"), Value::Integer(1)),
            (Value::text("heap_free"), Value::Integer(2)),
            (Value::text("psram_free"), Value::Integer(3)),
            (Value::text("sd_total"), Value::Integer(4)),
            (Value::text("sd_free"), Value::Integer(5)),
            (Value::text("brightness"), Value::Integer(6)),
        ];
        m.extend(extra);
        Value::Map(m).to_canonical()
    };
    let i = Info::decode(&base(vec![
        (Value::text("build_id"), Value::text("0123456789abcdef")),
        (Value::text("build"), Value::text("hw")),
        (
            Value::text("panel"),
            Value::Map(vec![
                (Value::text("early"), Value::Integer(0xFF)),
                (Value::text("late"), Value::Null),
                (Value::text("seen"), Value::Null),
                (Value::text("armed"), Value::Bool(false)),
            ]),
        ),
        (Value::Integer(7), Value::Integer(7)),
    ]))
    .unwrap();
    assert_eq!(
        i.panel,
        Some(PanelInfo {
            early: Some(0xFF),
            late: None,
            seen: None,
            armed: false
        })
    );
    let mut extra = i.extra.clone();
    extra.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        extra,
        [
            ("build".to_string(), Value::text("hw")),
            ("build_id".to_string(), Value::text("0123456789abcdef")),
        ]
    );
    assert_eq!(Info::decode(&i.encode()).unwrap(), i, "round trip");
    // a panel or pogo of another shape does not fail INFO (the keepalive): kept in extra
    let odd = Info::decode(&base(vec![
        (Value::text("panel"), Value::text("dark")),
        (Value::text("pogo"), Value::text("0xDF")),
    ]))
    .unwrap();
    assert!(odd.panel.is_none() && odd.pogo.is_none());
    assert_eq!(odd.extra.len(), 2);
    let none = Info::decode(&base(vec![
        (Value::text("panel"), Value::Null),
        (Value::text("pogo"), Value::Null),
    ]))
    .unwrap();
    assert!(none.panel.is_none() && none.pogo.is_none() && none.extra.is_empty());
    // the base keys stay required
    assert!(Info::decode(&Value::Map(vec![]).to_canonical()).is_err());
}

// ---------------------------------------------------------------------------------------------
// gaps1 (`docs/contracts/gaps1/README.md` "Row 3"; the CHANGED answer of "Row 6"): only this
// channel's prefix, since `common::check_typed` takes a whole file and the gaps1 file carries the
// other lanes' vectors too.

/// The typed payload, the method and the kind of a `gaps1_control_*` vector.
fn gaps1_typed(name: &str) -> Option<(u16, Kind, Vec<u8>)> {
    Some(match name {
        "gaps1_control_get_ui_page_req" => (
            method::GET,
            Kind::Req,
            Get {
                key: key::UI_PAGE.into(),
            }
            .encode(),
        ),
        "gaps1_control_get_ui_page_rsp" => (
            method::GET,
            Kind::Rsp,
            GetRsp {
                value: Value::text("home"),
            }
            .encode(),
        ),
        "gaps1_control_get_ui_page_old_err" => (
            method::GET,
            Kind::Err,
            ErrPayload::new(ErrorCode::NotFound, "unknown key").encode(),
        ),
        "gaps1_control_page_shown_evt" => (
            method::PAGE_SHOWN,
            Kind::Evt,
            PageShown {
                page: "stats".into(),
            }
            .encode(),
        ),
        "gaps1_control_page_shown_settings_evt" => (
            method::PAGE_SHOWN,
            Kind::Evt,
            PageShown {
                page: "settings".into(),
            }
            .encode(),
        ),
        // The settings-device answer `{"ok": false, "reason"}` (its typed encoder is m80d's
        // `settings_device::wire::Answer`; channel 0 method 8 has no type in this crate).
        "gaps1_control_changed_brightness_refused_rsp" => (
            8,
            Kind::Rsp,
            Value::Map(vec![
                (Value::text("ok"), Value::Bool(false)),
                (Value::text("reason"), Value::text("not a brightness")),
            ])
            .to_canonical(),
        ),
        _ => return None,
    })
}

fn gaps1_round_trip(name: &str, payload: &[u8]) -> Option<Vec<u8>> {
    Some(match name {
        "gaps1_control_get_ui_page_req" => Get::decode(payload).unwrap().encode(),
        "gaps1_control_get_ui_page_rsp" => GetRsp::decode(payload).unwrap().encode(),
        "gaps1_control_get_ui_page_old_err" => ErrPayload::decode(payload).unwrap().encode(),
        "gaps1_control_page_shown_evt" | "gaps1_control_page_shown_settings_evt" => {
            PageShown::decode(payload).unwrap().encode()
        }
        "gaps1_control_changed_brightness_refused_rsp" => {
            Value::decode_exact(payload).unwrap().to_canonical()
        }
        _ => return None,
    })
}

#[test]
fn gaps1_control_vectors_match_their_typed_messages() {
    let vs: Vec<_> = common::channel("gaps1")
        .into_iter()
        .filter(|v| v.name.starts_with("gaps1_control_"))
        .collect();
    assert_eq!(vs.len(), 6, "every gaps1_control_ vector is checked");
    for v in vs {
        let (m, kind, p) = gaps1_typed(&v.name)
            .unwrap_or_else(|| panic!("vector {} has no typed mapping; add one", v.name));
        assert_eq!((v.chan, v.method, v.kind), (0, m, kind), "{}", v.name);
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
    assert_eq!(
        GetRsp::decode(&get("gaps1_control_get_ui_page_rsp"))
            .unwrap()
            .value
            .as_text(),
        Some("home")
    );
    assert_eq!(
        PageShown::decode(&get("gaps1_control_page_shown_evt"))
            .unwrap()
            .page,
        "stats"
    );
    let old = ErrPayload::decode(&get("gaps1_control_get_ui_page_old_err")).unwrap();
    assert_eq!(
        (old.code, old.msg.as_str()),
        (ErrorCode::NotFound, "unknown key")
    );
}
