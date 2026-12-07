//! Conformance against the generated fixtures (`docs/contracts/theme/fixtures/`): sources resolve
//! to `resolved_<id>.json`, encode to `section_<id>.json` and `section_alt_example.json` byte for
//! byte, and every `invalid_<case>.json` gives exactly its findings or its error; plus the
//! contract's further structural cases.

use std::path::PathBuf;

use m80_ipc::api::theme::Problem;
use serde_json::{json, Value};

use super::model::{self, BUILTIN_SOURCES};
use super::resolve::{resolve, Resolved};
use super::section;
use super::source::{self, canonical_text, parse_text, SourceError, COLOR_KEYS};
use super::color;

const IDS: [&str; 5] = ["graphite", "slate", "midnight", "ember", "paper"];

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/theme/fixtures")
}

fn fixture(name: &str) -> Value {
    let p = fixtures_dir().join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap()
}

fn resolved_of(v: &Value) -> Resolved {
    let (_, r, findings) = model::check(v).unwrap_or_else(|p| panic!("{p:?}"));
    assert!(findings.is_empty(), "{findings:?}");
    r
}

fn hex(b: &[u8]) -> String {
    m80_proto::to_hex(b)
}

#[test]
fn embedded_builtin_sources_equal_the_fixtures() {
    assert_eq!(BUILTIN_SOURCES.map(|(id, _)| id), IDS, "graphite first, contract order");
    for (id, text) in BUILTIN_SOURCES {
        let fx = std::fs::read_to_string(fixtures_dir().join(format!("source_{id}.json"))).unwrap();
        assert_eq!(parse_text(text).unwrap(), fixture(&format!("source_{id}.json")), "{id}");
        // the generator copies design/tokens/themes/<id>.json verbatim
        assert_eq!(text, fx, "{id}");
    }
}

#[test]
fn sources_resolve_to_the_resolved_fixtures_and_validate() {
    for id in IDS {
        let r = resolved_of(&fixture(&format!("source_{id}.json")));
        assert_eq!(
            serde_json::to_value(r.to_api()).unwrap(),
            fixture(&format!("resolved_{id}.json")),
            "{id}"
        );
    }
}

#[test]
fn sections_are_byte_exact() {
    for id in IDS {
        let r = resolved_of(&fixture(&format!("source_{id}.json")));
        let want = fixture(&format!("section_{id}.json"))["cbor_hex"]
            .as_str()
            .unwrap()
            .to_owned();
        let got = section::encode(&r, &[]);
        assert_eq!(hex(&got), want, "{id}");
        assert!(got.len() <= section::MAX_BYTES);
    }
}

fn from_decoded(e: &Value, name: Option<&str>) -> Resolved {
    let c = m80_proto::from_hex(e["c"].as_str().unwrap()).unwrap();
    assert_eq!(c.len(), 2 * COLOR_KEYS.len());
    let colors = core::array::from_fn(|i| color::from565(u16::from_le_bytes([c[2 * i], c[2 * i + 1]])));
    let sw: Vec<u8> = e["sw"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    Resolved {
        id: e["id"].as_str().unwrap().into(),
        name: name.unwrap_or("").into(),
        scheme: e["scheme"].as_u64().unwrap() as u8,
        switches: sw.try_into().unwrap(),
        colors,
        default_wallpaper: None,
    }
}

#[test]
fn the_alt_example_is_byte_exact() {
    let fx = fixture("section_alt_example.json");
    let want = fx["cbor_hex"].as_str().unwrap();
    let d = &fx["decoded"];
    // from the decoded value ...
    let top = from_decoded(d, None);
    let alt: Vec<Resolved> = d["alt"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| from_decoded(e, e["name"].as_str()))
        .collect();
    let refs: Vec<&Resolved> = alt.iter().collect();
    assert_eq!(hex(&section::encode(&top, &refs)), want);
    // ... and from the themes it was made of: graphite active; tide and dawn are slate and paper
    // under a new id and name (fixtures/README.md)
    let mut tide = resolved_of(&fixture("source_slate.json"));
    (tide.id, tide.name) = ("tide".into(), "Tide".into());
    let mut dawn = resolved_of(&fixture("source_paper.json"));
    (dawn.id, dawn.name) = ("dawn".into(), "Dawn".into());
    let graphite = resolved_of(&fixture("source_graphite.json"));
    let bytes = section::encode(&graphite, &[&tide, &dawn]);
    assert_eq!(hex(&bytes), want);
    // and it decodes to `decoded` (byte strings as hex)
    fn hexed(v: &m80_proto::Value) -> Value {
        match v {
            m80_proto::Value::Integer(i) => json!(*i as i64),
            m80_proto::Value::Bytes(b) => json!(m80_proto::to_hex(b)),
            m80_proto::Value::Text(t) => json!(t),
            m80_proto::Value::Array(a) => Value::Array(a.iter().map(hexed).collect()),
            m80_proto::Value::Map(m) => Value::Object(
                m.iter()
                    .map(|(k, v)| (k.as_text().unwrap().to_owned(), hexed(v)))
                    .collect(),
            ),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(hexed(&m80_proto::Value::decode_exact(&bytes).unwrap()), *d);
}

#[test]
fn alt_is_cut_at_eight_and_the_worst_case_fits() {
    let base = resolved_of(&fixture("source_graphite.json"));
    let users: Vec<Resolved> = (0..9)
        .map(|i| {
            let mut r = base.clone();
            r.id = format!("a{i}{}", "x".repeat(30)); // 32 characters
            r.name = "é".repeat(24); // 48 bytes
            r
        })
        .collect();
    let refs: Vec<&Resolved> = users.iter().collect();
    let mut top = base.clone();
    top.id = "z".repeat(32);
    let all = section::encode(&top, &refs);
    assert_eq!(all, section::encode(&top, &refs[..8]));
    assert!(all.len() <= section::MAX_BYTES, "{}", all.len());
    let alt = m80_proto::Value::decode_exact(&all).unwrap();
    assert_eq!(alt.get("alt").unwrap().as_array().unwrap().len(), 8);
}

#[test]
fn every_invalid_fixture_gives_exactly_its_findings_or_error() {
    let mut cases = 0;
    for entry in std::fs::read_dir(fixtures_dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if !(name.starts_with("invalid_") && name.ends_with(".json")) {
            continue;
        }
        cases += 1;
        let fx = fixture(&name);
        let src = &fx["source"];
        match (fx.get("findings"), fx.get("error")) {
            (Some(f), None) => {
                let want: Vec<Problem> = serde_json::from_value(f.clone()).unwrap();
                let (_, _, got) = model::check(src).unwrap_or_else(|p| panic!("{name}: {p:?}"));
                assert_eq!(got, want, "{name}");
            }
            (None, Some(e)) => {
                let got = source::check(src).unwrap_err();
                assert_eq!(got.key.as_deref(), e["key"].as_str(), "{name}");
                assert_eq!(got.message, e["message"].as_str().unwrap(), "{name}");
                let p = model::source_problem(&got);
                assert_eq!(p.rule, "source");
                assert_eq!(p.keys, [e["key"].as_str().unwrap()]);
            }
            _ => panic!("{name}: neither findings nor error"),
        }
    }
    assert_eq!(cases, 13, "the contract's 13 invalid cases");
}

fn graphite() -> Value {
    fixture("source_graphite.json")
}

/// The structural error of `v` (panics if it passes).
fn error_of(v: &Value) -> SourceError {
    source::check(v).expect_err("structurally invalid")
}

fn with(f: impl FnOnce(&mut Value)) -> Value {
    let mut v = graphite();
    f(&mut v);
    v
}

#[test]
fn every_required_member_missing_and_unknown_members_at_each_level() {
    for k in [
        "format", "id", "name", "scheme", "switches", "neutrals", "accent", "on-accent", "status",
        "hues",
    ] {
        let e = error_of(&with(|v| {
            v.as_object_mut().unwrap().remove(k);
        }));
        assert_eq!((e.key.as_deref(), e.message.as_str()), (Some(k), "missing"), "{k}");
    }
    for (section, keys) in [
        ("switches", &["tile-style", "radius", "bar-style", "typeface"][..]),
        ("neutrals", &source::NEUTRAL_KEYS[..]),
        ("status", &source::STATUS_KEYS[..]),
        ("hues", &source::HUES[..]),
    ] {
        for k in keys {
            let e = error_of(&with(|v| {
                v[section].as_object_mut().unwrap().remove(*k);
            }));
            assert_eq!(e.key, Some(format!("{section}.{k}")));
            assert_eq!(e.message, "missing");
        }
        let e = error_of(&with(|v| v[section]["extra"] = json!("#ffffff")));
        assert_eq!(e.key, Some(format!("{section}.extra")));
        assert_eq!(e.message, "unknown key");
        let e = error_of(&with(|v| v[section] = json!([])));
        assert_eq!((e.key, e.message), (Some(section.into()), "must be an object".into()));
    }
    let e = error_of(&with(|v| v["colour"] = json!("#ffffff")));
    assert_eq!((e.key.as_deref(), e.message.as_str()), (Some("colour"), "unknown key"));
    let e = error_of(&with(|v| v["overrides"] = json!({"hue-neutral": "#ffffff"})));
    assert_eq!(e.key.as_deref(), Some("overrides.hue-neutral"));
    let e = error_of(&with(|v| v["overrides"] = json!(null)));
    assert_eq!(e.key.as_deref(), Some("overrides"));
    let e = error_of(&json!([1]));
    assert_eq!((e.key, e.message.as_str()), (None, "a theme source is a JSON object"));
}

#[test]
fn malformed_colours_formats_ids_and_names() {
    for bad in [json!("#F1F2F4"), json!("#fff"), json!("#ff5f5"), json!("#ffffff\n"), json!(255), json!(null)] {
        let e = error_of(&with(|v| v["neutrals"]["text"] = bad.clone()));
        assert_eq!(e.key.as_deref(), Some("neutrals.text"), "{bad}");
        assert!(e.message.starts_with("not a lowercase #rrggbb colour: "), "{e}");
        let e = error_of(&with(|v| v["accent"] = bad.clone()));
        assert_eq!(e.key.as_deref(), Some("accent"), "{bad}");
        let e = error_of(&with(|v| v["overrides"] = json!({"bg": bad.clone()})));
        assert_eq!(e.key.as_deref(), Some("overrides.bg"), "{bad}");
    }
    assert_eq!(error_of(&with(|v| v["neutrals"]["text"] = json!(255))).message, "not a lowercase #rrggbb colour: 255");
    assert_eq!(error_of(&with(|v| v["neutrals"]["text"] = json!(null))).message, "not a lowercase #rrggbb colour: None");
    for (bad, msg) in [(json!(2), "must be 1: 2"), (json!("1"), "must be 1: '1'"), (json!(1.0), "must be 1: 1.0"), (json!(true), "must be 1: True")] {
        let e = error_of(&with(|v| v["format"] = bad.clone()));
        assert_eq!((e.key.as_deref(), e.message.as_str()), (Some("format"), msg));
    }
    let a33 = format!("a{}", "b".repeat(32));
    for bad in [json!("Graphite"), json!(""), json!(a33), json!("graphite\n"), json!(7)] {
        let e = error_of(&with(|v| v["id"] = bad.clone()));
        assert_eq!(e.key.as_deref(), Some("id"), "{bad}");
    }
    assert!(source::check(&with(|v| v["id"] = json!(format!("a{}", "b".repeat(31))))).is_ok());
    for bad in [json!(""), json!("   "), json!("\t\n\u{1f}"), json!(5)] {
        let e = error_of(&with(|v| v["name"] = bad.clone()));
        assert_eq!((e.key.as_deref(), e.message.as_str()), (Some("name"), "must be a non-empty string"));
    }
    let n49 = format!("{}x", "é".repeat(24)); // 24 two-byte characters + one ASCII letter
    assert_eq!(n49.len(), 49);
    let e = error_of(&with(|v| v["name"] = json!(n49)));
    assert_eq!((e.key.as_deref(), e.message.as_str()), (Some("name"), "is 49 bytes of UTF-8; at most 48"));
    assert!(source::check(&with(|v| v["name"] = json!("é".repeat(24)))).is_ok());
    let e = error_of(&with(|v| v["scheme"] = json!("dim")));
    assert_eq!(e.message, "must be one of dark, light: 'dim'");
    let e = error_of(&with(|v| v["switches"]["radius"] = json!("pill")));
    assert_eq!((e.key.as_deref(), e.message.as_str()), (Some("switches.radius"), "must be one of sharp, soft, round: 'pill'"));
    for bad in [json!(""), json!(3)] {
        let e = error_of(&with(|v| v["default-wallpaper"] = bad.clone()));
        assert_eq!(e.key.as_deref(), Some("default-wallpaper"));
    }
    assert!(source::check(&with(|v| v["default-wallpaper"] = json!(null))).is_ok());
}

#[test]
fn a_duplicated_member_is_one_source_problem_naming_it() {
    let text = std::fs::read_to_string(fixtures_dir().join("source_graphite.json")).unwrap();
    let dup = text.replacen("\"accent\": ", "\"accent\": \"#000000\",\n  \"accent\": ", 1);
    let e = parse_text(&dup).unwrap_err();
    assert_eq!((e.key.as_deref(), e.message.as_str()), (Some("accent"), "duplicate key"));
    let dup = text.replacen("\"bg\": ", "\"bg\": \"#000000\",\n    \"bg\": ", 1);
    let p = model::source_problem(&parse_text(&dup).unwrap_err());
    assert_eq!((p.rule.as_str(), p.keys.clone()), ("source", vec!["neutrals.bg".to_string()]));
}

#[test]
fn overrides_apply_after_derivation_and_nothing_is_rederived() {
    let plain = resolved_of(&graphite());
    let tk = |k: &str| source::token(k).unwrap();
    let ov = resolve(
        &source::check(&with(|v| {
            v["overrides"] = json!({"surface": "#202020", "bg": "#ffffff", "hue-red-fill": "#123456"})
        }))
        .unwrap(),
    );
    assert_eq!(ov.colors[tk("surface")], color::snap([0x20, 0x20, 0x20]));
    assert_eq!(ov.colors[tk("bg")], color::snap([0xff, 0xff, 0xff]));
    assert_eq!(ov.colors[tk("hue-red-fill")], color::snap([0x12, 0x34, 0x56]));
    // -fill / -edge still from the source surface, -on still from the source bg
    for k in ["hue-blue-fill", "hue-blue-edge", "hue-red-edge", "hue-red-on", "hue-pink-on"] {
        assert_eq!(ov.colors[tk(k)], plain.colors[tk(k)], "{k}");
    }
}

#[test]
fn canonical_text_reproduces_the_design_files_and_round_trips() {
    for (id, text) in BUILTIN_SOURCES {
        let v = parse_text(text).unwrap();
        let p = source::check(&v).unwrap();
        assert_eq!(canonical_text(&v, &p), text, "{id}");
    }
    let v = with(|v| {
        v["overrides"] = json!({"text": "#ffffff", "bg": "#000000"});
        v["default-wallpaper"] = json!("dunes");
        v["name"] = json!("Mine \"quoted\" ñ");
    });
    let p = source::check(&v).unwrap();
    let t = canonical_text(&v, &p);
    assert_eq!(parse_text(&t).unwrap(), v);
    let ov = &t[t.find("\"overrides\"").unwrap()..];
    assert!(ov.find("\"bg\"").unwrap() < ov.find("\"text\"").unwrap(), "COLOR_KEYS order");
    let v = with(|v| v["overrides"] = json!({}));
    let p = source::check(&v).unwrap();
    assert!(canonical_text(&v, &p).contains("\"overrides\": {}"));
}
