//! Control method 8 CHANGED on the wire (`docs/contracts/settings-device/channel.md`): decoding a report and
//! encoding its answer. There is no m80-proto module for it: the service decodes the payload here, and the tests
//! check these functions against the contract's golden vectors (`fixtures/vectors.json`).

use m80_proto::msg::{ErrPayload, ErrorCode, Message};
use m80_proto::{Kind, Value};

use super::handler::valid_key;

/// Control method 8, CHANGED (device → service REQ).
pub const CHANGED: u16 = 8;

/// The largest `value`, bytes of (canonical) CBOR.
pub const VALUE_MAX: usize = 256;

/// The largest `reason` of a refusal, bytes of UTF-8.
pub const REASON_MAX: usize = 48;

/// The reason sent for a refusal whose handler gave an empty one (the wire needs 1–48 bytes): the words the
/// device itself uses for a refusal without a reason (README "Delivery", ERR 2).
pub const REASON_FALLBACK: &str = "not accepted";

/// A decoded report: `{"key": text, "value": any}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    /// The key, matching `[a-z][a-z0-9_.]{0,22}`.
    pub key: String,
    /// The value, one CBOR item of at most [`VALUE_MAX`] bytes.
    pub value: Value,
}

/// A payload that is not a report (answered ERR 2), with what could be read of it for the report log.
#[derive(Debug, Clone, PartialEq)]
pub struct BadPayload {
    /// The offending field, the ERR 2 `msg`: `"key"` or `"value"`.
    pub field: &'static str,
    /// The `key`, if the payload had a text one (valid or not).
    pub key: Option<String>,
    /// The `value`, if the payload had one.
    pub value: Option<Value>,
}

/// Decodes a CHANGED payload. Unknown map keys are ignored; a key that is absent, not text or not matching the
/// rule is bad `"key"`, a value that is absent or larger than [`VALUE_MAX`] bytes is bad `"value"` (a value of
/// the wrong type for its key is the owning feature's refusal, not decided here).
pub fn decode(payload: &[u8]) -> Result<Changed, BadPayload> {
    let map = match Value::decode(payload) {
        Ok(v) if v.as_map().is_some() => v,
        _ => {
            return Err(BadPayload {
                field: "key",
                key: None,
                value: None,
            })
        }
    };
    let key = map.get("key").and_then(Value::as_text).map(str::to_owned);
    let value = map.get("value").cloned();
    let bad = |field| BadPayload {
        field,
        key: key.clone(),
        value: value.clone(),
    };
    let Some(k) = key.as_deref().filter(|k| valid_key(k)) else {
        return Err(bad("key"));
    };
    let Some(v) = value.as_ref().filter(|v| v.to_canonical().len() <= VALUE_MAX) else {
        return Err(bad("value"));
    };
    Ok(Changed {
        key: k.to_owned(),
        value: v.clone(),
    })
}

/// `r` cut to at most [`REASON_MAX`] bytes at a character boundary; an empty reason becomes
/// [`REASON_FALLBACK`].
pub fn cut_reason(r: &str) -> String {
    let mut end = r.len().min(REASON_MAX);
    while !r.is_char_boundary(end) {
        end -= 1;
    }
    match &r[..end] {
        "" => REASON_FALLBACK.to_owned(),
        s => s.to_owned(),
    }
}

/// The answer to one CHANGED.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// RSP `{"ok": true}`.
    Ok,
    /// RSP `{"ok": false, "reason"}`, the reason as sent (already [`cut_reason`]).
    Rejected(String),
    /// ERR 2, naming the field.
    BadPayload(&'static str),
    /// ERR 4 `"unknown key"`.
    UnknownKey,
    /// ERR 3 `"busy"`.
    Busy,
}

impl Answer {
    /// A refusal with the handler's reason, cut for the wire.
    pub fn rejected(reason: &str) -> Answer {
        Answer::Rejected(cut_reason(reason))
    }

    /// RSP or ERR.
    pub fn kind(&self) -> Kind {
        match self {
            Answer::Ok | Answer::Rejected(_) => Kind::Rsp,
            Answer::BadPayload(_) | Answer::UnknownKey | Answer::Busy => Kind::Err,
        }
    }

    /// The ERR code and message, for an ERR answer.
    pub fn error(&self) -> Option<(ErrorCode, &'static str)> {
        match self {
            Answer::Ok | Answer::Rejected(_) => None,
            Answer::BadPayload(field) => Some((ErrorCode::BadPayload, field)),
            Answer::UnknownKey => Some((ErrorCode::NotFound, "unknown key")),
            Answer::Busy => Some((ErrorCode::Busy, "busy")),
        }
    }

    /// The payload: canonical CBOR, byte for byte the contract's vectors.
    pub fn payload(&self) -> Vec<u8> {
        let map = |entries: Vec<(&str, Value)>| {
            Value::Map(
                entries
                    .into_iter()
                    .map(|(k, v)| (Value::text(k), v))
                    .collect(),
            )
            .to_canonical()
        };
        match self {
            Answer::Ok => map(vec![("ok", Value::Bool(true))]),
            Answer::Rejected(reason) => map(vec![
                ("ok", Value::Bool(false)),
                ("reason", Value::text(reason.as_str())),
            ]),
            other => {
                let (code, msg) = other.error().unwrap_or((ErrorCode::Internal, ""));
                ErrPayload::new(code, msg).encode()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: Vec<(&str, Value)>) -> Vec<u8> {
        Value::Map(
            entries
                .into_iter()
                .map(|(k, v)| (Value::text(k), v))
                .collect(),
        )
        .to_canonical()
    }

    #[test]
    fn decodes_a_report_and_ignores_unknown_keys() {
        let p = map(vec![
            ("key", Value::text("theme")),
            ("value", Value::text("paper")),
            ("later", Value::Integer(1)),
        ]);
        assert_eq!(
            decode(&p),
            Ok(Changed {
                key: "theme".into(),
                value: Value::text("paper"),
            })
        );
        // a null value is a value
        let p = map(vec![("key", Value::text("a.b")), ("value", Value::Null)]);
        assert_eq!(decode(&p).unwrap().value, Value::Null);
    }

    #[test]
    fn bad_keys_name_key() {
        let cases: Vec<Vec<u8>> = vec![
            vec![],
            vec![0xff],
            Value::text("theme").to_canonical(),
            map(vec![("value", Value::Integer(1))]),
            map(vec![("key", Value::Integer(1)), ("value", Value::Integer(1))]),
            map(vec![("key", Value::text("Theme")), ("value", Value::Integer(1))]),
            map(vec![("key", Value::text("")), ("value", Value::Integer(1))]),
            map(vec![
                ("key", Value::text("a23456789012345678901234")),
                ("value", Value::Integer(1)),
            ]),
        ];
        for p in cases {
            assert_eq!(decode(&p).unwrap_err().field, "key", "{p:02x?}");
        }
        let e = decode(&map(vec![("value", Value::Integer(1))])).unwrap_err();
        assert_eq!((e.key, e.value), (None, Some(Value::Integer(1))));
        let e = decode(&map(vec![
            ("key", Value::text("the-me")),
            ("value", Value::Integer(1)),
        ]))
        .unwrap_err();
        assert_eq!(e.key.as_deref(), Some("the-me"));
    }

    #[test]
    fn bad_values_name_value() {
        let e = decode(&map(vec![("key", Value::text("theme"))])).unwrap_err();
        assert_eq!(
            e,
            BadPayload {
                field: "value",
                key: Some("theme".into()),
                value: None,
            }
        );
        // 256 bytes encoded is the limit: a byte string of 254 bytes is 0x58, one length byte and the 254
        let at = Value::Bytes(vec![7; 254]);
        assert_eq!(at.to_canonical().len(), VALUE_MAX);
        let p = map(vec![("key", Value::text("k")), ("value", at.clone())]);
        assert_eq!(decode(&p).unwrap().value, at);
        let over = Value::Bytes(vec![7; 255]);
        assert_eq!(over.to_canonical().len(), VALUE_MAX + 1);
        let p = map(vec![("key", Value::text("k")), ("value", over.clone())]);
        let e = decode(&p).unwrap_err();
        assert_eq!((e.field, e.value), ("value", Some(over)));
    }

    #[test]
    fn reasons_are_cut_at_a_character_boundary() {
        assert_eq!(cut_reason("unknown theme"), "unknown theme");
        assert_eq!(cut_reason(&"x".repeat(48)), "x".repeat(48));
        assert_eq!(cut_reason(&"x".repeat(60)), "x".repeat(48));
        // "a" + 20 × "€" (3 bytes): boundaries at 1 + 3k, the last one ≤ 48 is 46
        let r = format!("a{}", "€".repeat(20));
        assert_eq!(r.len(), 61);
        let c = cut_reason(&r);
        assert_eq!(c.len(), 46);
        assert!(r.starts_with(&c));
        assert_eq!(cut_reason(""), REASON_FALLBACK);
    }

    #[test]
    fn answers_encode_canonically() {
        assert_eq!(Answer::Ok.payload(), [0xa1, 0x62, b'o', b'k', 0xf5]);
        assert_eq!(Answer::Ok.kind(), Kind::Rsp);
        assert_eq!(Answer::rejected("x").kind(), Kind::Rsp);
        assert_eq!(Answer::Busy.kind(), Kind::Err);
        assert_eq!(
            Answer::rejected(&"y".repeat(100)),
            Answer::Rejected("y".repeat(48))
        );
        let e = ErrPayload::decode(&Answer::UnknownKey.payload()).unwrap();
        assert_eq!((e.code, e.msg.as_str()), (ErrorCode::NotFound, "unknown key"));
        let e = ErrPayload::decode(&Answer::BadPayload("value").payload()).unwrap();
        assert_eq!((e.code, e.msg.as_str()), (ErrorCode::BadPayload, "value"));
        let e = ErrPayload::decode(&Answer::Busy.payload()).unwrap();
        assert_eq!((e.code, e.msg.as_str()), (ErrorCode::Busy, "busy"));
    }
}
