//! The export archive (`docs/contracts/profiles/README.md` "Export archive"): one UTF-8 JSON file,
//! at most [`MAX_BYTES`]:
//!
//! ```json
//! {"format": 1, "kind": "m80profile", "name": "Work Mac", "exported_ms": 1794500000000,
//!  "parts": {"theme": {"scope": "this_computer", "this_computer": "dusk", "user_themes": []}}}
//! ```
//!
//! `format` 1 and `kind` `"m80profile"` are required; `name` and `exported_ms` are informational;
//! `parts` maps a section name to its provider's part (an absent `parts` is an archive without
//! parts).

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// Largest archive read or written.
pub const MAX_BYTES: u64 = 4 << 20;
/// `format`.
pub const FORMAT: u64 = 1;
/// `kind`.
pub const KIND: &str = "m80profile";

/// The archive's JSON text.
pub fn encode(name: &str, exported_ms: u64, parts: &BTreeMap<String, Value>) -> Vec<u8> {
    let parts: Map<String, Value> = parts.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let v = json!({
        "format": FORMAT,
        "kind": KIND,
        "name": name,
        "exported_ms": exported_ms,
        "parts": parts,
    });
    let mut out = serde_json::to_vec_pretty(&v).unwrap_or_default();
    out.push(b'\n');
    out
}

/// The parts of an archive; `None`: not a profile archive.
pub fn parse(bytes: &[u8]) -> Option<BTreeMap<String, Value>> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let o = v.as_object()?;
    if o.get("format").and_then(Value::as_u64) != Some(FORMAT)
        || o.get("kind").and_then(Value::as_str) != Some(KIND)
    {
        return None;
    }
    match o.get("parts") {
        None | Some(Value::Null) => Some(BTreeMap::new()),
        Some(Value::Object(m)) => Some(m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_refusals() {
        let parts = BTreeMap::from([("theme".to_string(), json!({"scope": "global"}))]);
        let b = encode("Work Mac", 5, &parts);
        assert_eq!(parse(&b), Some(parts));
        for bad in [
            &b"not json"[..],
            br#"[1]"#,
            br#"{"format": 2, "kind": "m80profile"}"#,
            br#"{"format": 1, "kind": "m80theme"}"#,
            br#"{"kind": "m80profile"}"#,
            br#"{"format": 1, "kind": "m80profile", "parts": []}"#,
        ] {
            assert_eq!(parse(bad), None, "{}", String::from_utf8_lossy(bad));
        }
        assert_eq!(
            parse(br#"{"format": 1, "kind": "m80profile"}"#),
            Some(BTreeMap::new())
        );
    }
}
