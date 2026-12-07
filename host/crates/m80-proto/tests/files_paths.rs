//! `validate_path` against the device's path rules: the case table shared with the firmware host
//! tests, `docs/contracts/files/fixtures/paths.json` (every case the device accepts, or refuses with
//! the named rule).

use m80_proto::chan::files::{
    is_staging_name, validate_path, PathError, MAX_PATH_LEN, STAGING_DIR,
};
use serde_json::Value;

fn cases() -> Vec<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/contracts/files/fixtures/paths.json"
    );
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    doc["cases"].as_array().unwrap().clone()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn validate_path_follows_the_device_rules() {
    let cases = cases();
    assert!(cases.len() > 50);
    let mut checked = 0;
    for c in &cases {
        let ok = c["ok"].as_bool().unwrap();
        let rule = c["rule"].as_str();
        if let Some(h) = c["path_hex"].as_str() {
            // not UTF-8: no `&str` (and no CBOR text string) can carry it, so the host never sends it
            assert!(!ok && rule == Some("bad_utf8"), "{c}");
            assert!(String::from_utf8(hex(h)).is_err(), "{c}");
            continue;
        }
        let p = c["path"].as_str().unwrap();
        let got = validate_path(p).err().map(PathError::rule);
        assert_eq!(
            got,
            rule,
            "path {p:?}: fixture {}",
            if ok { "ok" } else { "refused" }
        );
        assert_eq!(got.is_none(), ok, "{c}");
        checked += 1;
    }
    assert!(checked > 50);
}

#[test]
fn every_rule_of_the_fixture_is_exercised() {
    let cases = cases();
    for rule in [
        "not_absolute",
        "too_long",
        "dotdot",
        "bad_component",
        "control",
        "bad_char",
        "bad_utf8",
        "trailing",
        "reserved",
    ] {
        assert!(
            cases.iter().any(|c| c["rule"].as_str() == Some(rule)),
            "no case for {rule}"
        );
    }
}

#[test]
fn staging_dir_and_limits() {
    assert_eq!(STAGING_DIR, "/m80tmp");
    assert!(is_staging_name("m80tmp") && is_staging_name("M80TMP") && !is_staging_name(".m80tmp"));
    assert_eq!(MAX_PATH_LEN, 255);
    // the error texts are the device's (files_path_strerror) and name the path
    for e in [
        PathError::NotAbsolute,
        PathError::TooLong,
        PathError::DotDot,
        PathError::BadComponent,
        PathError::Control,
        PathError::BadChar,
        PathError::Trailing,
    ] {
        assert!(e.to_string().contains("path"), "{e}");
    }
}
